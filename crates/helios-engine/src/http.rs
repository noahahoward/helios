//! The little of HTTP that the engine speaks, over a socket file. There is no port, so no other program and no web page can
//! talk to a model.
use helios_core::{ErrorCode, Problem, Result};
use std::{
    io::{BufRead, BufReader, Read, Write},
    os::unix::net::UnixStream,
    path::Path,
    time::Duration,
};

/// Longest line of a head or an event. Pictures only go the other way.
const LONGEST_LINE: u64 = 4_000_000;
const MOST_HEAD_LINES: usize = 100;
/// All events of one answer together. A normal answer has a hundredth of it.
const MOST_EVENTS: u64 = 64_000_000;

pub struct Reply {
    pub status: u16,
    body: Body,
}

enum Body {
    /// Sent in pieces, each with its length. The number is what is left of the present piece.
    Pieces {
        from: BufReader<UnixStream>,
        left: u64,
        over: bool,
    },
    Whole(std::io::Take<BufReader<UnixStream>>),
}

fn lost(problem: std::io::Error) -> Problem {
    Problem::new(ErrorCode::EngineCrashed).because(problem.kind())
}

fn line(from: &mut BufReader<UnixStream>) -> Result<String> {
    let mut line = String::new();
    from.take(LONGEST_LINE).read_line(&mut line).map_err(lost)?;
    if line.ends_with('\n') { Ok(line.trim_end().into()) } else { Err(Problem::new(ErrorCode::EngineCrashed).because("ended too early")) }
}

/// `quiet` is how long the engine may say nothing. Whoever wants to be able to break off keeps a copy of the stream.
pub fn connect(socket: &Path, quiet: Duration) -> Result<UnixStream> {
    // The folder belongs to the engine. If it put a link there, Helios would talk to some other program.
    let is_socket = socket.symlink_metadata().is_ok_and(|facts| std::os::unix::fs::FileTypeExt::is_socket(&facts.file_type()));
    if !is_socket {
        return Err(Problem::new(ErrorCode::EngineCrashed).because("no socket"));
    }
    let stream = UnixStream::connect(socket).map_err(lost)?;
    stream.set_read_timeout(Some(quiet)).map_err(lost)?;
    stream.set_write_timeout(Some(quiet)).map_err(lost)?;
    Ok(stream)
}

/// Sends a request and reads the head of the answer.
pub fn send(mut stream: UnixStream, key: &str, path: &str, body: Option<&str>) -> Result<Reply> {
    let method = if body.is_some() { "POST" } else { "GET" };
    let body = body.unwrap_or_default();
    let head = format!(
        "{method} {path} HTTP/1.1\r\nHost: helios\r\nAuthorization: Bearer {key}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(body.as_bytes())).map_err(lost)?;
    let mut from = BufReader::new(stream);
    let first = line(&mut from)?;
    let status = first.split(' ').nth(1).and_then(|word| word.parse().ok()).ok_or_else(|| Problem::new(ErrorCode::EngineRefused))?;
    let (mut length, mut in_pieces) = (u64::MAX, false);
    for count in 0.. {
        let line = line(&mut from)?.to_ascii_lowercase();
        if line.is_empty() {
            break;
        }
        if count >= MOST_HEAD_LINES {
            return Err(Problem::new(ErrorCode::EngineRefused).because("endless head"));
        }
        if let Some(value) = line.strip_prefix("content-length:") {
            length = value.trim().parse().unwrap_or(u64::MAX);
        }
        in_pieces |= line.starts_with("transfer-encoding:") && line.contains("chunked");
    }
    let body = if in_pieces { Body::Pieces { from, left: 0, over: false } } else { Body::Whole(from.take(length)) };
    Ok(Reply { status, body })
}

impl Read for Reply {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let (from, left, over) = match &mut self.body {
            Body::Whole(body) => return body.read(buffer),
            Body::Pieces { from, left, over } => (from, left, over),
        };
        let broken = || std::io::Error::from(std::io::ErrorKind::InvalidData);
        if *left == 0 && !*over {
            let mut size = line(from).map_err(|_| broken())?;
            if size.is_empty() {
                size = line(from).map_err(|_| broken())?; // the end of the piece before
            }
            *left = u64::from_str_radix(size.split(';').next().unwrap_or_default().trim(), 16).map_err(|_| broken())?;
            *over = *left == 0;
        }
        if *over {
            return Ok(0);
        }
        let most = buffer.len().min(usize::try_from(*left).unwrap_or(usize::MAX));
        let read = from.read(&mut buffer[..most])?;
        if read == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        *left -= read as u64;
        Ok(read)
    }
}

impl Reply {
    pub fn text(mut self) -> Result<String> {
        let mut text = String::new();
        self.by_ref().take(LONGEST_LINE).read_to_string(&mut text).map_err(lost)?;
        Ok(text)
    }

    /// Hands over what follows each `data:` as soon as it is complete. Stops when `tell` says so.
    pub fn events(self, mut tell: impl FnMut(&str) -> Result<bool>) -> Result<()> {
        let mut lines = BufReader::new(self);
        let mut room = MOST_EVENTS;
        loop {
            let mut line = String::new();
            if lines.by_ref().take(LONGEST_LINE).read_line(&mut line).map_err(lost)? == 0 {
                return Err(Problem::new(ErrorCode::EngineCrashed).because("ended too early"));
            }
            room = room.checked_sub(line.len() as u64).ok_or_else(|| Problem::new(ErrorCode::EngineRefused).because("endless answer"))?;
            let Some(data) = line.strip_prefix("data:").map(str::trim) else { continue };
            if data == "[DONE]" || !tell(data)? {
                return Ok(());
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::{
        os::unix::net::UnixListener,
        path::PathBuf,
        sync::atomic::{AtomicU32, Ordering},
        thread::{self, JoinHandle},
    };

    pub struct Server {
        pub socket: PathBuf,
        pub heard: JoinHandle<String>,
    }
    /// Answers one request with these pieces, each sent for itself. Then it closes.
    pub fn server(pieces: Vec<Vec<u8>>) -> Server {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let socket = std::env::temp_dir().join(format!("he-{}-{}.sock", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_file(&socket);
        let listener = UnixListener::bind(&socket).unwrap();
        let place = socket.clone();
        let heard = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = std::fs::remove_file(place);
            let mut from = BufReader::new(stream.try_clone().unwrap());
            let (mut head, mut length) = (String::new(), 0);
            loop {
                let mut line = String::new();
                from.read_line(&mut line).unwrap();
                if let Some(value) = line.strip_prefix("Content-Length: ") {
                    length = value.trim().parse().unwrap();
                }
                if line == "\r\n" {
                    break;
                }
                head += &line;
            }
            let mut body = vec![0; length];
            from.read_exact(&mut body).unwrap();
            for piece in pieces {
                let _ = stream.write_all(&piece);
                thread::sleep(Duration::from_millis(3));
            }
            head + "\n" + &String::from_utf8(body).unwrap()
        });
        Server { socket, heard }
    }
    pub fn chunked(parts: &[&str]) -> Vec<Vec<u8>> {
        let head = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec();
        let parts = parts.iter().map(|part| format!("{:x}\r\n{part}\r\n", part.len()).into_bytes());
        [head].into_iter().chain(parts).chain([b"0\r\n\r\n".to_vec()]).collect()
    }
    fn ask(server: &Server) -> Result<Reply> {
        send(connect(&server.socket, Duration::from_secs(2))?, "secret", "/x", Some("{}"))
    }

    #[test]
    fn reads_whole_answers_and_answers_in_pieces() {
        let whole = server(vec![b"HTTP/1.1 404 Not Found\r\ncontent-length: 5\r\n\r\nhe".to_vec(), b"llo and more".to_vec()]);
        let reply = ask(&whole).unwrap();
        assert_eq!((reply.status, reply.text().unwrap().as_str()), (404, "hello"));
        let heard = whole.heard.join().unwrap();
        assert!(heard.starts_with("POST /x HTTP/1.1") && heard.contains("Authorization: Bearer secret") && heard.ends_with("{}"));
        assert_eq!(ask(&server(chunked(&["hel", "l", "o"]))).unwrap().text().unwrap(), "hello");
    }

    /// An event may be cut anywhere, also inside a letter, and two may come at once.
    #[test]
    fn puts_events_together_again() {
        let text = "data: {\"a\":\"ä\"}\n\ndata: two\n\n: note\n\ndata: [DONE]\n\ndata: late\n\n";
        for cut in [1, 3, 14, 15, 40] {
            let (a, b) = text.as_bytes().split_at(cut);
            let piece = |part: &[u8]| [format!("{:x}\r\n", part.len()).as_bytes(), part, b"\r\n"].concat();
            let head = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec();
            let mut seen = vec![];
            ask(&server(vec![head, piece(a), piece(b), b"0\r\n\r\n".to_vec()]))
                .unwrap()
                .events(|event| {
                    seen.push(event.to_string());
                    Ok(true)
                })
                .unwrap();
            assert_eq!(seen, ["{\"a\":\"ä\"}", "two"], "cut at {cut}");
        }
    }

    #[test]
    fn a_dead_engine_is_a_problem_and_no_endless_wait() {
        let code = |problem: Problem| problem.code;
        assert_eq!(ask(&server(vec![])).map(|_| ()).map_err(code), Err(ErrorCode::EngineCrashed));
        let half = ask(&server(chunked(&["data: a\n\n"])[..2].to_vec())).unwrap();
        assert_eq!(half.events(|_| Ok(true)).map_err(code), Err(ErrorCode::EngineCrashed));
        assert!(connect(Path::new("/tmp/no-such.sock"), Duration::from_secs(1)).is_err());
        let endless = [b"HTTP/1.1 200 OK\r\n".to_vec()].into_iter().chain((0..200).map(|_| b"x: y\r\n".to_vec())).collect();
        assert_eq!(ask(&server(endless)).map(|_| ()).map_err(code), Err(ErrorCode::EngineRefused));
    }

    /// An engine that was taken over puts a link in place of its socket.
    #[test]
    fn talks_only_to_a_socket_and_not_to_a_link() {
        let other = server(vec![]);
        let link = other.socket.with_extension("link");
        let _ = std::fs::remove_file(&link);
        std::os::unix::fs::symlink(&other.socket, &link).unwrap();
        assert!(connect(&link, Duration::from_secs(1)).is_err());
        std::fs::remove_file(&link).unwrap();
        let _ = ask(&other);
    }
}
