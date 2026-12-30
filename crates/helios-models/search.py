# Web search for Helios: SearXNG without a server. Questions come in as lines, answers go out as lines of JSON. No port is opened.
# Besides the hits it reads the first pages itself and picks the lines that fit the question, so the model gets facts and not
# only headings. It runs in a cage: encrypted web pages outwards, its own folder, none of the user's files.
import concurrent.futures, ipaddress, json, os, re, secrets, socket, sys, time, types

package, own = sys.argv[1], sys.argv[2]
settings = os.path.join(own, "settings.yml")
# Those that answer programs. The first two agree most often on the right pages.
ENGINES = {"yahoo": 1.5, "s1search": 1.2, "brave": 1.2, "duckduckgo": 1.2, "bing": 0.7}
HITS, PAGES, REDIRECTS = 6, 3, 3
MOST_BYTES, MOST_TEXT, PAGE_SECONDS = 1_500_000, 1200, 2.5
with open(settings, "w") as file:
    json.dump({
        "use_default_settings": {"engines": {"keep_only": list(ENGINES)}},
        "general": {"debug": False, "enable_metrics": False},
        "search": {"formats": ["json"], "safe_search": 0, "autocomplete": ""},
        "server": {"secret_key": secrets.token_hex(32), "limiter": False, "image_proxy": False},
        "outgoing": {"request_timeout": 3.0},
        "engines": [{"name": name, "weight": weight, "disabled": False, "inactive": False} for name, weight in ENGINES.items()],
    }, file)
os.environ["SEARXNG_SETTINGS_PATH"] = settings
sys.path[:0] = [os.path.join(package, "searxng"), os.path.join(package, "site")]
answers = os.fdopen(os.dup(1), "w")
os.dup2(2, 1)                                   # whatever a library prints must not get between the answers
# Otherwise it starts git to find out its version, and it may not start anything.
sys.modules["searx.version_frozen"] = types.SimpleNamespace(VERSION_STRING="helios", VERSION_TAG="helios", DOCKER_TAG="", GIT_URL="", GIT_BRANCH="")
from searx import webapp
from curl_cffi import CurlOpt, requests
from lxml import html
from urllib.parse import urljoin, urlsplit

if hasattr(webapp, "init"):
    webapp.init()
client = webapp.app.test_client()
readers = concurrent.futures.ThreadPoolExecutor(PAGES)
SKIP = "script style noscript nav footer form aside svg button select template iframe".split()
BLOCKS = "p li td th tr div section article h1 h2 h3 h4 h5 dd dt pre blockquote br main".split()


def public_address(host):
    """The address of a host on the internet. Nothing at home, nothing on this computer, whatever name it goes by."""
    found = {entry[4][0] for entry in socket.getaddrinfo(host, 443, type=socket.SOCK_STREAM)}
    if not found or not all(ipaddress.ip_address(address).is_global for address in found):
        raise PermissionError
    return sorted(found, key=lambda address: ":" in address)[0]


def page(address, end):
    for _ in range(REDIRECTS + 1):
        parts = urlsplit(address)
        if parts.scheme != "https" or parts.port not in (None, 443) or parts.username or not parts.hostname:
            raise PermissionError
        # The connection goes to the address that was looked at, not to what the name means a moment later.
        place = f"{parts.hostname}:443:{public_address(parts.hostname)}"
        left = end - time.monotonic()
        if left <= 0:
            raise TimeoutError
        reply = requests.get(address, impersonate="chrome", timeout=left, allow_redirects=False, stream=True, curl_options={CurlOpt.RESOLVE: [place]})
        try:
            if reply.status_code in (301, 302, 303, 307, 308):
                address = urljoin(address, reply.headers.get("location", ""))
                continue
            if reply.status_code != 200 or "html" not in reply.headers.get("content-type", ""):
                raise ValueError
            body = b""
            for piece in reply.iter_content():
                body += piece
                if len(body) > MOST_BYTES or time.monotonic() > end:
                    break
            return body
        finally:
            reply.close()
    raise ValueError


def words(text):
    return {word for word in re.findall(r"\w+", text.lower()) if len(word) > 2 or word.isdigit()}


def passages(body, question):
    """The lines of a page that fit the question best, in their order."""
    tree = html.fromstring(body)
    for part in tree.xpath("|".join(f"//{name}" for name in SKIP)):
        part.drop_tree()
    for part in tree.iter(*BLOCKS):
        part.tail = "\n" + (part.tail or "")
        part.text = "\n" + (part.text or "")
    lines, wanted = [], words(question)
    for line in tree.text_content().split("\n"):
        line = " ".join(line.split())
        if len(line) > 1 and (not lines or line != lines[-1]):
            lines.append(line[:500])
    # Short pieces belong together: "Lisbon", "14 °C", "Light rain" say something only side by side.
    joined = []
    for line in lines:
        if joined and len(joined[-1]) < 160 and len(line) < 80:
            joined[-1] += " | " + line
        else:
            joined.append(line)
    def worth(number):
        have = words(joined[number])
        return len(have & wanted) + (0.5 if any(sign.isdigit() for sign in joined[number]) else 0) - number / 1000
    chosen, room = set(), MOST_TEXT
    for number in sorted(range(len(joined)), key=worth, reverse=True):
        if worth(number) <= 0.5 or room < 60:
            break
        chosen.add(number)
        room -= len(joined[number])
    return "\n".join(joined[number] for number in sorted(chosen))[:MOST_TEXT]


def read(address, question, end):
    try:
        return passages(page(address, end), question)
    except Exception:
        return ""                               # the hit itself is still worth something


def tell(answer):
    answers.write(json.dumps(answer) + "\n")
    answers.flush()


def search(question):
    here = {"X-Forwarded-For": "127.0.0.1", "X-Real-IP": "127.0.0.1"}
    reply = client.get("/search", query_string={"q": question, "format": "json"}, headers=here)
    found = json.loads(reply.data) if reply.status_code == 200 else {}
    hits = [{key: str(hit.get(key) or "")[:600] for key in ("title", "url", "content")} for hit in found.get("results", [])[:HITS]]
    end = time.monotonic() + PAGE_SECONDS
    reading = [readers.submit(read, hit["url"], question, end) for hit in hits[:PAGES]]
    concurrent.futures.wait(reading, timeout=PAGE_SECONDS)
    for hit, job in zip(hits, reading):
        hit["text"] = job.result() if job.done() else ""
    direct = [str(hit.get("answer") if isinstance(hit, dict) else hit)[:600] for hit in found.get("answers", [])[:3]]
    return {"results": hits, "answers": direct, "silent": [str(name[0]) for name in found.get("unresponsive_engines", [])]}


tell({"ready": True})
for line in sys.stdin:
    try:
        tell(search(json.loads(line)))
    except Exception as problem:
        tell({"problem": type(problem).__name__})
os._exit(0)                                     # nobody asks any more; a page that is still loading is of no use
