//! Against small servers that these tests open on this computer. Nothing here leaves it.
use super::*;
use std::{
    cell::Cell,
    net::TcpListener,
    sync::mpsc::{Receiver, channel},
};

/// Answers every connection with the same text and tells what it heard.
fn server(answer: &str) -> (u16, Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let (port, answer, (tell, heard)) = (listener.local_addr().unwrap().port(), answer.to_string(), channel());
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut from = BufReader::new(stream.try_clone().unwrap());
            let (mut said, mut length) = (String::new(), 0);
            loop {
                let mut line = String::new();
                if from.read_line(&mut line).unwrap() <= 2 {
                    break;
                }
                if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
                said += &line;
            }
            let mut body = vec![0; length];
            from.read_exact(&mut body).unwrap();
            said += &String::from_utf8(body).unwrap();
            let _ = stream.write_all(answer.as_bytes());
            if tell.send(said).is_err() {
                return;
            }
        }
    });
    (port, heard)
}

fn answer(status: &str, body: &str) -> String {
    format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
}

fn wish(address: &str, key: &str, body: Option<&str>) -> Wish {
    Wish { address: Address::parse(address).unwrap(), key: key.into(), token: false, connect: CONNECT, body: body.map(|body| body.into()) }
}

fn usual(name: (&str, u16)) -> io::Result<Vec<SocketAddr>> {
    Ok(name.to_socket_addrs()?.collect())
}

fn text(answer: Result<impl Read, &'static str>) -> Result<String, &'static str> {
    let mut text = String::new();
    answer?.read_to_string(&mut text).unwrap();
    Ok(text)
}

fn numbers(list: &[&str], port: u16) -> Vec<SocketAddr> {
    list.iter().map(|ip| SocketAddr::new(ip.parse().unwrap(), port)).collect()
}

#[test]
fn sends_what_it_was_given_and_nothing_else() {
    let (port, heard) = server(&answer("200 OK", "hello"));
    let address = format!("http://127.0.0.1:{port}/v1/chat/completions?a=b");
    assert_eq!(text(wish(&address, "made-up-key", Some("{\"a\":1}")).send(usual)), Ok("hello".into()));
    let said = heard.recv().unwrap();
    let mut lines: Vec<_> = said.lines().map(str::to_lowercase).collect();
    assert_eq!(lines.remove(0), "post /v1/chat/completions?a=b http/1.1");
    let names: Vec<_> = lines.iter().filter_map(|line| line.split_once(':').filter(|_| !line.starts_with('{'))).map(|(name, _)| name).collect();
    for name in &names {
        assert!(["host", "authorization", "content-type", "content-length", "user-agent", "accept"].contains(name), "nobody asked for {name}");
    }
    assert!(said.contains("Bearer made-up-key") && lines.contains(&"user-agent: helios".into()) && said.ends_with("{\"a\":1}"), "{said}");

    assert_eq!(text(wish(&address, "", None).send(usual)), Ok("hello".into()));
    let said = heard.recv().unwrap();
    assert!(said.starts_with("GET ") && !said.to_lowercase().contains("authorization"), "{said}");

    assert_eq!(text(Wish { token: true, ..wish(&address, "made-up-key", None) }.send(usual)), Ok("hello".into()));
    let said = heard.recv().unwrap().to_lowercase();
    assert!(said.contains("authorization: bearer made-up-key") && said.contains("x-subscription-token: made-up-key"), "{said}");
}

#[test]
fn http_only_at_home() {
    let send = |address: &str, ips: &'static [&'static str]| wish(address, "", None).places(|(_, port)| Ok(numbers(ips, port)));
    // The name does not count, only where it leads.
    assert_eq!(send("http://studio.local", &["192.168.1.5"]), Ok(numbers(&["192.168.1.5"], 80)));
    assert_eq!(send("http://my-server.example.com:8080", &["10.0.0.9"]), Ok(numbers(&["10.0.0.9"], 8080)));
    for name in ["http://studio.local", "http://localhost", "http://192.168.1.5.example.com"] {
        assert_eq!(send(name, &["203.0.113.7"]), Err("blocked"), "{name}");
    }
    // Computers at home often have a number for the whole world as well. That one is not used.
    assert_eq!(send("http://studio.local", &["2001:db8::7", "192.168.1.5"]), Ok(numbers(&["192.168.1.5"], 80)));
    assert_eq!(send("https://api.example.com", &["203.0.113.7"]), Ok(numbers(&["203.0.113.7"], 443)), "encrypted it may go anywhere");
    assert_eq!(send("http://nowhere.local", &[]), Err("offline"));
    // Written as one number, it is still the same place.
    assert_eq!(wish("http://3405803783", "", None).places(usual), Err("blocked"));
}

/// The name leads home when it is checked and away when somebody asks again.
#[test]
fn a_name_that_changes_its_address_changes_nothing() {
    let (port, heard) = server(&answer("200 OK", "home"));
    let asked = Cell::new(0);
    let look_up = |(name, port): (&str, u16)| {
        assert_eq!(name, "changes.example.com");
        asked.set(asked.get() + 1);
        Ok(numbers(if asked.get() == 1 { &["127.0.0.1"] } else { &["203.0.113.7"] }, port))
    };
    let answer = wish(&format!("http://changes.example.com:{port}/"), "", None).send(look_up);
    assert_eq!((text(answer), asked.get()), (Ok("home".into()), 1));
    assert!(heard.recv().unwrap().to_lowercase().contains(&format!("host: changes.example.com:{port}")));
}

#[test]
fn no_redirect_elsewhere() {
    let (other, reached) = server(&answer("200 OK", "elsewhere"));
    for status in ["301 Moved", "302 Found", "303 See Other", "307 Temporary Redirect", "308 Permanent Redirect"] {
        let (port, _heard) = server(&format!("HTTP/1.1 {status}\r\nLocation: http://127.0.0.1:{other}/\r\nContent-Length: 0\r\n\r\n"));
        assert_eq!(text(wish(&format!("http://127.0.0.1:{port}/"), "made-up-key", Some("{}")).send(usual)), Err("moved"), "{status}");
    }
    assert!(reached.try_recv().is_err());
}

#[test]
fn says_in_one_word_what_went_wrong() {
    for (status, word) in [
        ("401 Unauthorized", "key"),
        ("403 Forbidden", "key"),
        ("402 Payment Required", "limit"),
        ("429 Too Many Requests", "limit"),
        ("400 Bad Request", "refused"),
        ("404 Not Found", "refused"),
        ("500 Broken", "failed"),
    ] {
        let (port, _heard) = server(&answer(status, "secret details"));
        assert_eq!(text(wish(&format!("http://127.0.0.1:{port}/"), "", None).send(usual)), Err(word), "{status}");
    }
    let closed = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    assert_eq!(text(wish(&format!("http://127.0.0.1:{closed}/"), "", None).send(usual)), Err("offline"));
    // Whoever listens there cannot encrypt. The request is not sent openly instead.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let heard = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut first = vec![0; 4000];
        let read = stream.read(&mut first).unwrap();
        String::from_utf8_lossy(&first[..read]).into_owned()
    });
    assert_eq!(text(wish(&format!("https://127.0.0.1:{port}/"), "made-up-key", None).send(usual)), Err("offline"));
    assert!(!heard.join().unwrap().contains("made-up-key"));
}

#[test]
fn reads_only_a_whole_request() {
    let read = |text: &str| Wish::read(&mut text.as_bytes()).map(|wish| (wish.address.to_string(), wish.key, wish.body));
    let head = r#"{"address":"https://example.com/v1","key":"k","bytes":2}"#;
    assert_eq!(read(&format!("{head}\n{{}}")), Ok(("https://example.com/v1".into(), "k".into(), Some(b"{}".to_vec()))));
    assert_eq!(read(&format!("{head}\n{{")), Err("failed"), "cut off");
    assert_eq!(read("{\"address\":\"https://example.com\"}\n"), Ok(("https://example.com".into(), String::new(), None)));
    assert_eq!(read("{\"address\":\"https://a@evil.com\"}\n"), Err("blocked"));
    assert_eq!(read("{\"address\":\"https://example.com\",\"key\":\"a\\r\\nX: y\"}\n"), Err("key"));
    assert_eq!(read(""), Err("failed"));
}

/// A server of the user's own is near. One that cannot be reached is given up on soon.
#[test]
fn the_head_may_say_how_long_to_wait_for_a_connection() {
    let read = |head: &str| Wish::read(&mut format!("{head}\n").as_bytes()).unwrap().connect.as_secs();
    let address = r#""address":"https://a.example.com""#;
    assert_eq!(read(&format!("{{{address}}}")), 15);
    assert_eq!(read(&format!("{{{address},\"connect\":3}}")), 3);
    for (wrong, becomes) in [("0", 1), ("999", 15), ("-4", 1), ("\"3\"", 15)] {
        assert_eq!(read(&format!("{{{address},\"connect\":{wrong}}}")), becomes, "{wrong}");
    }
}
