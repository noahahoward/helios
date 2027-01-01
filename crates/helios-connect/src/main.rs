//! Carries one request to the one server the user has entered under Advanced, and its answer back. It goes online only for that,
//! and only while the user has it switched on. It cannot open files and it keeps nothing.
//!
//! Everything comes through the input, because every program on this computer can read what another one was started with:
//! one line of JSON, `{"address": …, "key": …, "bytes": …}`, and then that many bytes to send. Without `bytes` it only asks.
//! With `"token": true` the key also goes in the way some search services want it, and `"connect"` says how many seconds to
//! wait for a connection instead of the usual fifteen.
//!
//! The first line of the output is one word: `ok`, or what went wrong. After `ok` comes the answer as it arrives.
use helios_core::{Address, Json, address::is_home};
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::{SocketAddr, ToSocketAddrs},
    process::{self, ExitCode},
    thread,
    time::Duration,
};
use ureq::{
    Agent, BodyReader,
    config::Config,
    http::Uri,
    tls::{RootCerts, TlsConfig, TlsProvider},
    unversioned::{
        resolver::{ResolvedSocketAddrs, Resolver},
        transport::{DefaultConnector, NextTimeout},
    },
};

const LONGEST_HEAD: u64 = 64_000;
/// A few pictures and a long talk have a tenth of it.
const LARGEST_REQUEST: u64 = 200_000_000;
const CONNECT: Duration = Duration::from_secs(15);

fn main() -> ExitCode {
    let mut input = BufReader::new(io::stdin());
    let wish = Wish::read(&mut input);
    // Helios keeps its end open as long as it wants the answer. When it lets go, by itself or because it has ended, the
    // connection ends in the same moment, whatever it is waiting for.
    thread::spawn(move || {
        let _ = input.read(&mut [0]);
        process::exit(1);
    });
    let mut output = io::stdout().lock();
    let answer = wish.and_then(|wish| wish.send(|name| Ok(name.to_socket_addrs()?.collect())));
    let sent = match answer {
        Ok(mut body) => output.write_all(b"ok\n").and_then(|()| copy(&mut body, &mut output)),
        Err(word) => output.write_all(format!("{word}\n").as_bytes()),
    };
    // Not a success if the answer broke off in the middle.
    ExitCode::from(u8::from(sent.and_then(|()| output.flush()).is_err()))
}

/// Every piece at once: somebody is reading along.
fn copy(from: &mut impl Read, to: &mut impl Write) -> io::Result<()> {
    let mut buffer = vec![0; 1 << 16];
    loop {
        to.flush()?;
        match from.read(&mut buffer)? {
            0 => return Ok(()),
            read => to.write_all(&buffer[..read])?,
        }
    }
}

struct Wish {
    address: Address,
    key: String,
    token: bool,
    connect: Duration,
    body: Option<Vec<u8>>,
}

impl Wish {
    fn read(from: &mut impl BufRead) -> Result<Self, &'static str> {
        let mut line = String::new();
        from.take(LONGEST_HEAD).read_line(&mut line).map_err(|_| "failed")?;
        let head = Json::parse(line.as_bytes()).map_err(|_| "failed")?;
        let address = head.get("address").and_then(Json::as_str).and_then(Address::parse).ok_or("blocked")?;
        let key = head.get("key").and_then(Json::as_str).unwrap_or_default().to_string();
        if !key.bytes().all(|byte| byte.is_ascii_graphic()) {
            return Err("key"); // a line break in it would begin a new line of the request
        }
        let body = match head.get("bytes") {
            None => None,
            Some(bytes) => {
                let length = bytes.as_int().and_then(|bytes| u64::try_from(bytes).ok()).filter(|length| *length <= LARGEST_REQUEST).ok_or("failed")?;
                let mut body = vec![];
                let read = from.take(length).read_to_end(&mut body).map_err(|_| "failed")?;
                if read as u64 != length {
                    return Err("failed"); // cut off
                }
                Some(body)
            }
        };
        let seconds = head.get("connect").and_then(Json::as_int).and_then(|seconds| u64::try_from(seconds.max(1)).ok());
        let connect = seconds.map_or(CONNECT, |seconds| Duration::from_secs(seconds).min(CONNECT));
        Ok(Self { address, key, token: head.get("token").and_then(Json::as_bool) == Some(true), connect, body })
    }

    /// Asks once which numbers the name has, and goes exactly there. A name that means something else a moment later changes
    /// nothing any more.
    fn places(&self, look_up: impl Fn((&str, u16)) -> io::Result<Vec<SocketAddr>>) -> Result<Vec<SocketAddr>, &'static str> {
        let host = self.address.host.trim_matches(['[', ']']);
        let mut found = look_up((host, self.address.port)).map_err(|_| "offline")?;
        if found.is_empty() {
            return Err("offline");
        }
        if !self.address.is_encrypted {
            found.retain(|place| is_home(place.ip()));
        }
        if found.is_empty() { Err("blocked") } else { Ok(found) }
    }

    fn send(&self, look_up: impl Fn((&str, u16)) -> io::Result<Vec<SocketAddr>>) -> Result<BodyReader<'static>, &'static str> {
        let places = Places(self.places(look_up)?);
        let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build();
        let config = Agent::config_builder()
            .tls_config(tls)
            .https_only(self.address.is_encrypted)
            .proxy(None) // it would be another place than the one that was checked
            .user_agent("Helios")
            .max_redirects(0)
            .max_redirects_will_error(false)
            .http_status_as_error(false)
            .timeout_connect(Some(self.connect))
            .build();
        let agent = Agent::with_parts(config, DefaultConnector::default(), places);
        let mut names = vec![];
        if !self.key.is_empty() {
            names.push(("Authorization", format!("Bearer {}", self.key)));
            if self.token {
                names.push(("X-Subscription-Token", self.key.clone()));
            }
        }
        let address = self.address.to_string();
        let answer = match &self.body {
            None => names.iter().fold(agent.get(&address), |ask, (name, value)| ask.header(*name, value)).call(),
            Some(body) => {
                let ask = agent.post(&address).header("Content-Type", "application/json");
                names.iter().fold(ask, |ask, (name, value)| ask.header(*name, value)).send(&body[..])
            }
        };
        let answer = answer.map_err(|_| "offline")?;
        match answer.status().as_u16() {
            200 => Ok(answer.into_body().into_reader()),
            // Nobody but the user says where something is sent, so this is never followed.
            300..=399 => Err("moved"),
            401 | 403 => Err("key"),
            402 | 429 => Err("limit"),
            400..=499 => Err("refused"),
            _ => Err("failed"),
        }
    }
}

/// The numbers that were checked, for whatever name.
#[derive(Debug)]
struct Places(Vec<SocketAddr>);
impl Resolver for Places {
    fn resolve(&self, _: &Uri, _: &Config, _: NextTimeout) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let mut places = self.empty();
        self.0.iter().take(16).for_each(|place| places.push(*place));
        Ok(places)
    }
}

#[cfg(test)]
mod tests;
