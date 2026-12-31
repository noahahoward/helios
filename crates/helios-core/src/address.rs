//! The address of a server the user names. Helios, which shows it, and the small program that goes there read it with this one
//! piece of code, so the two can never mean different places.
use std::{fmt, net::IpAddr};

const LONGEST: usize = 500;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    pub is_encrypted: bool,
    /// Small letters. An address in numbers of the new kind keeps its brackets: [::1]
    pub host: String,
    pub port: u16,
    /// With everything after it. Empty, or it begins with a slash.
    pub path: String,
}

impl Address {
    /// None for everything that is not plainly `https://` or `http://`, a host and a path. No name and no password in it.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let (scheme, rest) = text.split_once("://").filter(|_| text.len() <= LONGEST)?;
        let is_encrypted = match scheme.to_ascii_lowercase().as_str() {
            "https" => true,
            "http" => false,
            _ => return None,
        };
        let (place, path) = rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len()));
        let is_plain = |c: char| c.is_ascii_alphanumeric() || "-._~/%!$&'()*+,;=:@?".contains(c);
        if !path.chars().all(is_plain) {
            return None;
        }
        // The colons of [::1] are not the one before the port.
        let end = if place.starts_with('[') { place.find(']')? + 1 } else { place.find(':').unwrap_or(place.len()) };
        let (host, port) = place.split_at(end);
        let port = match port.strip_prefix(':') {
            Some(digits) if digits.bytes().all(|byte| byte.is_ascii_digit()) => digits.parse().ok().filter(|port| *port > 0)?,
            None if port.is_empty() => {
                if is_encrypted {
                    443
                } else {
                    80
                }
            }
            _ => return None,
        };
        let is_name = host.starts_with(|c: char| c.is_ascii_alphanumeric()) && host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
        let is_number = host.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')).is_some_and(|ip| ip.parse::<std::net::Ipv6Addr>().is_ok());
        let path = if path.starts_with('?') { format!("/{path}") } else { path.into() };
        (is_name || is_number).then(|| Self { is_encrypted, host: host.to_ascii_lowercase(), port, path })
    }

    /// Where it leads, without the path: https://example.com
    pub fn origin(&self) -> String {
        let (scheme, usual) = if self.is_encrypted { ("https", 443) } else { ("http", 80) };
        format!("{scheme}://{}{}", self.host, if self.port == usual { String::new() } else { format!(":{}", self.port) })
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.origin(), self.path)
    }
}

/// This computer or one in the same home. Only there may something travel without encryption.
pub fn is_home(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(ip) => ip.is_loopback() || ip.is_private(),
        IpAddr::V6(ip) => ip.is_loopback(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_people_write() {
        for (text, origin, path) in [
            ("https://api.example.com/v1", "https://api.example.com", "/v1"),
            (" HTTPS://API.Example.com ", "https://api.example.com", ""),
            ("https://example.com:8443/a?b=c", "https://example.com:8443", "/a?b=c"),
            ("https://example.com?b=c", "https://example.com", "/?b=c"),
            ("http://192.168.1.5:8080/", "http://192.168.1.5:8080", "/"),
            ("http://[::1]:80/v1", "http://[::1]", "/v1"),
            ("http://studio.local", "http://studio.local", ""),
        ] {
            let address = Address::parse(text).unwrap_or_else(|| panic!("{text}"));
            assert_eq!((address.origin().as_str(), address.path.as_str()), (origin, path));
            assert_eq!(Address::parse(&address.to_string()), Some(address), "what is sent is what was read");
        }
    }

    /// Everything with which one could show one place and mean another.
    #[test]
    fn refuses_what_could_mean_something_else() {
        for bad in [
            "",
            "example.com",
            "ftp://example.com",
            "file:///etc/passwd",
            "https://",
            "https:///a",
            "https://good.example.com@evil.com/",
            "https://good.example.com\\@evil.com/",
            "https://good.example.com\\.evil.com",
            "https://good.example.com#.evil.com",
            "https://exa mple.com",
            "https://example.com/a b",
            "https://example.com/a\r\nHost: evil.com",
            "https://example.com:0",
            "https://example.com:+80",
            "https://example.com:99999",
            "https://example.com:80:81",
            "https://.example.com",
            "https://[::1",
            "https://[x]/",
            "https://[::1]x/",
            "https://exämple.com",
        ] {
            assert_eq!(Address::parse(bad), None, "{bad}");
        }
        assert_eq!(Address::parse(&format!("https://example.com/{}", "a".repeat(LONGEST))), None);
    }

    #[test]
    fn knows_what_is_at_home() {
        for home in ["127.0.0.1", "127.8.8.8", "::1", "10.1.2.3", "172.16.0.1", "172.31.255.255", "192.168.0.9", "::ffff:192.168.0.9"] {
            assert!(is_home(home.parse().unwrap()), "{home}");
        }
        for away in ["172.15.0.1", "172.32.0.1", "192.169.0.1", "11.0.0.1", "8.8.8.8", "0.0.0.0", "169.254.1.1", "2001:db8::1", "::ffff:8.8.8.8", "::"] {
            assert!(!is_home(away.parse().unwrap()), "{away}");
        }
    }
}
