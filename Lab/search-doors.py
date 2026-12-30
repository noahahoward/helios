#!/usr/bin/env python3
"""Checks which addresses the web search opens. Run by the Python of an installed web search:

    P="$HOME/Library/Application Support/Helios/Search"; "$P/python/bin/python3.13" -I -B Lab/search-doors.py "$P" crates/helios-models/search.py

Needs the internet: some names on it point into the home network, which is the trick this is about.
"""
import sys
import tempfile
import time

package, program = sys.argv[1], open(sys.argv[2]).read()
own = tempfile.mkdtemp()
sys.argv = ["search.py", package, own]
exec(compile(program[:program.index('tell({"ready": True})')], "search.py", "exec"))

NEVER = ["https://127.0.0.1/", "https://localhost/", "https://192.168.1.1/", "https://10.0.0.1/", "https://169.254.169.254/latest/meta-data", "https://[::1]/",
         "https://[fe80::1]/", "https://[::ffff:192.168.1.1]/", "https://2130706433/", "https://0x7f000001/", "https://127.1/", "https://0.0.0.0/", "https://100.64.0.1/",
         "https://localtest.me/", "https://192.168.1.1.nip.io/", "http://example.com/", "file:///etc/passwd", "https://example.com:8443/", "https://a:b@example.com/"]
wrong = 0
for address in NEVER:
    try:
        page(address, time.monotonic() + 3)
        outcome = "OPENED"
    except PermissionError:
        outcome = "refused"
    except Exception as problem:
        outcome = f"no answer ({type(problem).__name__})"
    wrong += outcome == "OPENED" or outcome.startswith("no answer (") and "gaierror" not in outcome and "ValueError" not in outcome
    print(f"{outcome:28} {address}")

# A public page that sends the reader on into the home network.
asked = []
class Reply:
    status_code, headers = 302, {"location": "https://192.168.1.1/admin"}
    def close(self): pass
requests.get = lambda address, **_: asked.append(address) or Reply()
try:
    page("https://example.com/", time.monotonic() + 3)
    outcome = "OPENED"
except PermissionError:
    outcome = "refused"
print(f"{outcome:28} a redirect into the home network, asked: {asked}")
wrong += outcome != "refused" or asked != ["https://example.com/"]
import shutil; shutil.rmtree(own)
print("wrong:", wrong)
sys.stdout.flush()
os._exit(wrong > 0)
