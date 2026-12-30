//! Fetches one file and writes it to its output: models from Hugging Face, the parts of the web search from their makers. It
//! goes online only after somebody pressed Download or Install. It cannot open files: Helios itself puts the bytes where they belong.
//!
//!   helios-download ADDRESS FIRST_BYTE
//!
//! The first line of the output is one word: `ok`, or what went wrong. After `ok` come the bytes.
use std::{
    io::{self, Read, Write},
    process::ExitCode,
    time::Duration,
};

/// Also after being sent on to another address. The large files lie on servers of their own.
const HOSTS: [&str; 2] = ["huggingface.co", "hf.co"];
/// For the web search. Only exactly these.
const EXACT_HOSTS: [&str; 4] = ["github.com", "codeload.github.com", "release-assets.githubusercontent.com", "files.pythonhosted.org"];
const MOST_REDIRECTS: usize = 6;

fn main() -> ExitCode {
    let mut arguments = std::env::args().skip(1);
    let (Some(address), Some(Ok(from)), None) = (arguments.next(), arguments.next().map(|n| n.parse::<u64>()), arguments.next()) else {
        eprintln!("helios-download ADDRESS FIRST_BYTE");
        return ExitCode::from(64);
    };
    let mut output = io::stdout().lock();
    let sent = match open(&address, from) {
        Ok(mut body) => output.write_all(b"ok\n").and_then(|()| copy(&mut body, &mut output)),
        Err(word) => output.write_all(format!("{word}\n").as_bytes()),
    };
    // If Helios closes the pipe, nobody wants the rest.
    ExitCode::from(u8::from(sent.is_err()))
}

fn copy(from: &mut impl Read, to: &mut impl Write) -> io::Result<()> {
    let mut buffer = vec![0; 1 << 18];
    loop {
        match from.read(&mut buffer)? {
            0 => return to.flush(),
            read => to.write_all(&buffer[..read])?,
        }
    }
}

/// Only encrypted, only these hosts and what belongs to them, no other door, no name or password in the address.
fn is_allowed(address: &str) -> bool {
    let Some(rest) = address.strip_prefix("https://") else { return false };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let is_plain = !host.is_empty() && host.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'.' || byte == b'-');
    is_plain && EXACT_HOSTS.contains(&host)
        || is_plain && HOSTS.iter().any(|good| host == *good || host.strip_suffix(good).is_some_and(|before| before.ends_with('.') && before.len() > 1))
}

/// Where the server sends us on to. Addresses without a host stay with the present one.
fn next(address: &str, location: &str) -> String {
    if !location.starts_with('/') || location.starts_with("//") {
        return location.into();
    }
    let host = address.strip_prefix("https://").and_then(|rest| rest.split('/').next()).unwrap_or_default();
    format!("https://{host}{location}")
}

fn open(address: &str, from: u64) -> Result<impl Read, &'static str> {
    let tls = ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .user_agent("Helios")
        .max_redirects(0)
        .max_redirects_will_error(false)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .build()
        .into();
    let mut address = address.to_string();
    for _ in 0..=MOST_REDIRECTS {
        if !is_allowed(&address) {
            return Err("blocked");
        }
        let request = agent.get(&address).header("Accept-Encoding", "identity");
        let request = if from > 0 { request.header("Range", format!("bytes={from}-")) } else { request };
        let answer = request.call().map_err(|_| "offline")?;
        match answer.status().as_u16() {
            // With a range only 206 is the rest of the file. 200 would be the whole file again.
            200 if from == 0 => return Ok(answer.into_body().into_reader()),
            206 => return Ok(answer.into_body().into_reader()),
            301 | 302 | 303 | 307 | 308 => {
                let location = answer.headers().get("location").and_then(|value| value.to_str().ok()).ok_or("failed")?;
                address = next(&address, location);
            }
            401 | 403 => return Err("login"),
            404 => return Err("missing"),
            _ => return Err("failed"),
        }
    }
    Err("failed")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goes_only_where_it_may() {
        for good in [
            "https://huggingface.co/a/b",
            "https://cdn-lfs.huggingface.co/x?y=1",
            "https://us.aws.cdn.hf.co/x",
            "https://hf.co",
            "https://github.com/a/b",
            "https://files.pythonhosted.org/x",
        ] {
            assert!(is_allowed(good), "{good}");
        }
        for bad in [
            "http://huggingface.co/a",
            "https://huggingface.co.evil.com/a",
            "https://evilhuggingface.co/a",
            "https://huggingface.co@evil.com/a",
            "https://evil.com/huggingface.co",
            "https://evil.com?.hf.co",
            "https://evil.com#.hf.co",
            "https://evil.com\\.hf.co",
            "https://huggingface.co:8080/a",
            "https://127.0.0.1/a",
            "https://.hf.co/a",
            "https://raw.githubusercontent.com/a",
            "https://evil.github.com/a",
            "https://pythonhosted.org/a",
            "https:///a",
            "file:///etc/passwd",
            "",
        ] {
            assert!(!is_allowed(bad), "{bad}");
        }
    }

    #[test]
    fn follows_short_addresses_on_the_same_host() {
        assert_eq!(next("https://huggingface.co/a/b?c", "/d/e"), "https://huggingface.co/d/e");
        assert_eq!(next("https://huggingface.co/a", "https://cdn.hf.co/x"), "https://cdn.hf.co/x");
        assert!(!is_allowed(&next("https://huggingface.co/a", "//evil.com/x")));
    }
}
