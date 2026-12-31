//! Password vaults that open as a web page or as an extension of a browser. While one of them is in front, Helios neither reads
//! its text nor takes a picture of it. The host is compared as a whole: an address that only begins like a vault's, or has one
//! somewhere inside, is somebody else's.
use crate::{Group, words::visible};

/// Vaults that have a host of their own.
const HOSTS: [&str; 7] =
    ["vault.bitwarden.com", "vault.bitwarden.eu", "app.dashlane.com", "passwords.google.com", "app.nordpass.com", "pass.proton.me", "account.proton.me"];
/// Every account of 1Password has a host below one of these.
const BELOW: [&str; 3] = [".1password.com", ".1password.eu", ".1password.ca"];
/// Vaults that are one part of a site.
const PARTS: [(&str, &str); 9] = [
    ("lastpass.com", "vault"),
    ("lastpass.eu", "vault"),
    ("keepersecurity.com", "vault"),
    ("keepersecurity.eu", "vault"),
    ("keepersecurity.com.au", "vault"),
    ("keepersecurity.ca", "vault"),
    ("keepersecurity.jp", "vault"),
    ("govcloud.keepersecurity.us", "vault"),
    ("icloud.com", "passwords"),
];
/// The extensions of 1Password, Bitwarden, LastPass, Dashlane, NordPass (two), Proton Pass and Keeper, and those of 1Password and
/// Bitwarden for Edge. Firefox and Safari give every installation a name of its own, so theirs cannot be known.
const EXTENSIONS: [&str; 10] = [
    "aeblfdkhhhdcdjpifhhbdiojplfjncoa",
    "nngceckbapebfimnlniiiahkandclblb",
    "hdokiejnpimakedhajhdlcegeplioahd",
    "fdjamakpfbbddfjaooikfcpapjohcfmg",
    "eiaeiblijfjekdanodkjadfinkhbfgcd",
    "fooolghllnmhmmndgjiamiiodkpenpbb",
    "ghmbeldphafepmbegfdlkpapadhbakde",
    "bfogiafebfohielmmehodmfbbebbbpei",
    "dppgmdbiimibapkepcbdbmkaabgiofem",
    "jbkfoedolllekgbhcbcoahefnbanhhlh",
];

/// Whether this address, of a page or as it stands in the line of a browser, is that of a vault.
pub fn is_vault(address: &str) -> bool {
    let address = visible(address).trim().to_lowercase().replace('\\', "/");
    let address = address.strip_prefix("view-source:").unwrap_or(&address);
    // Words to search for are no address.
    if address.contains(char::is_whitespace) {
        return false;
    }
    // Firefox keeps its passwords on a page without a host.
    if let Some(page) = address.strip_prefix("about:") {
        return page.split(['?', '#']).next() == Some("logins");
    }
    let (scheme, rest) = address.split_once("://").unwrap_or(("", address));
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (host, path) = rest.split_at(end);
    let host = host.rsplit('@').next().unwrap_or_default();
    let host = host.split_once(':').map_or(host, |(host, _)| host).trim_end_matches('.');
    let path = path.split(['?', '#']).next().unwrap_or_default();
    let mut parts = path.split('/').filter(|part| !part.is_empty());
    let first = parts.next().unwrap_or_default();
    match scheme {
        "chrome" | "brave" | "edge" | "opera" | "vivaldi" => matches!(host, "password-manager" | "wallet") || host == "settings" && first == "passwords",
        "chrome-extension" | "extension" => EXTENSIONS.contains(&host),
        "" | "https" | "http" => {
            let bare = host.strip_prefix("www.").unwrap_or(host);
            HOSTS.contains(&host)
                || BELOW.iter().any(|end| host.len() > end.len() && host.ends_with(end))
                || PARTS.iter().any(|(site, part)| bare == *site && first == *part)
        }
        _ => false,
    }
}

/// Whether this app can have web pages in its windows: a browser, or an app that a browser has made of a site.
pub fn shows_pages(app: &str) -> bool {
    let made_by = app.split_once(".app.").map(|(browser, _)| browser);
    let is_browser = |id| Group::of(id) == Some(Group::Browser);
    is_browser(app) || made_by.is_some_and(is_browser) || app.starts_with("com.apple.Safari.WebApp.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vault_is_known_by_its_whole_host() {
        for address in [
            "https://vault.bitwarden.com/#/vault",
            "https://vault.bitwarden.eu",
            "vault.bitwarden.com/#/login",
            "HTTPS://Vault.Bitwarden.com./",
            "https://vault.bitwarden.com:443/",
            "https://:@vault.bitwarden.com/",
            "view-source:https://vault.bitwarden.com/",
            "https://my.1password.com/home",
            "https://my-team.1password.eu",
            "https://my.1password.ca/signin",
            "https://lastpass.com/vault/",
            "https://www.lastpass.com/vault",
            "lastpass.com/vault",
            "https://app.dashlane.com/#/credentials",
            "https://passwords.google.com/",
            "https://keepersecurity.com/vault/#detail",
            "https://app.nordpass.com/passwords",
            "https://pass.proton.me/u/0",
            "https://account.proton.me/pass",
            "https://www.icloud.com/passwords/",
            "chrome://password-manager/passwords",
            "brave://password-manager",
            "edge://wallet/passwords",
            "chrome://settings/passwords",
            "about:logins",
            "about:logins?filter=bank",
            "About:Logins#%7Bone%7D",
            "https://keepersecurity.eu/vault/",
            "https://keepersecurity.com.au/vault/",
            "https://keepersecurity.ca/vault/#detail",
            "https://keepersecurity.jp/vault",
            "https://govcloud.keepersecurity.us/vault/",
            "chrome-extension://nngceckbapebfimnlniiiahkandclblb/popup/index.html",
            "chrome-extension://aeblfdkhhhdcdjpifhhbdiojplfjncoa/popup.html",
        ] {
            assert!(is_vault(address), "{address}");
        }
        for address in [
            "",
            "https://vault.bitwarden.com.evil.com/",
            "https://vault.bitwarden.com@evil.com/",
            "https://evil.com/vault.bitwarden.com",
            "https://evil.com/?u=https://vault.bitwarden.com",
            "https://evil.com\\@vault.bitwarden.com.evil.com/",
            "https://evilvault.bitwarden.com/",
            "https://evil1password.com/",
            "https://1password.com/pricing",
            "https://lastpass.com/pricing",
            "https://lastpass.com/vaulting",
            "https://support.lastpass.com/vault",
            "https://icloud.com/mail",
            "https://bitwarden.com/help",
            "https://proton.me/pass",
            "chrome://settings/",
            "about:blank",
            "about:loginsandmore",
            "https://example.com/about:logins",
            "https://keepersecurity.us/vault",
            "https://keepersecurity.jp.evil.com/vault",
            "chrome-extension://abcdefghijklmnopabcdefghijklmnop/popup.html",
            "file://vault.bitwarden.com/",
            "lastpass.com/vault is what I search for",
        ] {
            assert!(!is_vault(address), "{address}");
        }
    }

    #[test]
    fn pages_are_shown_by_browsers_and_what_they_make() {
        assert!(shows_pages("com.google.Chrome") && shows_pages("com.google.Chrome.app.abc") && shows_pages("com.apple.Safari.WebApp.1234"));
        assert!(!shows_pages("com.apple.TextEdit") && !shows_pages("com.example.app.thing"));
    }
}
