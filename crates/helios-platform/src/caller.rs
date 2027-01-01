//! A program that asks from outside, as far as the system can tell. For showing to the user: none of it is a proof, because a
//! program may have put another one in its own place before anybody looked.
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    /// The name of its file.
    pub name: String,
    /// Its full real path. Empty if it cannot be told.
    pub path: PathBuf,
    /// Team and identifier of a signature that Apple vouches for. None for every other program.
    pub signature: Option<String>,
    /// The hash of its code as it runs. None if that cannot be told, or the code is not what its signature says.
    pub hash: Option<String>,
}

impl Program {
    pub fn unknown() -> Self {
        Self { name: "an unknown program".into(), path: PathBuf::new(), signature: None, hash: None }
    }

    /// What the question to the user says about it. The signature comes first: a program chooses its name and its folders, and
    /// could write anything into them.
    pub fn shown(&self) -> String {
        let signature = self.signature.as_deref().map_or("not signed by a known developer".into(), |signature| format!("signed {signature}"));
        let path = plain(&self.path.to_string_lossy());
        let at = if path.is_empty() { path } else { format!(", at \"{path}\"") };
        format!("{signature}; says it is \"{}\"{at}", plain(&self.name))
    }

    /// What "always" is tied to: the team and identifier that Apple vouches for, or else the hash of its code, so that a changed
    /// program is asked about again. Never its name. None if neither can be told, and for a program whose work is to run whatever
    /// it is given: "always" for a shell or an interpreter would let every script in.
    pub fn lasting(&self) -> Option<String> {
        let file = self.path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        let identifier = self.signature.as_deref().and_then(|signature| signature.rsplit([':', '.']).next());
        if self.path.as_os_str().is_empty() || [Some(file), identifier].into_iter().flatten().any(runs_other_code) {
            return None;
        }
        let signed = self.signature.as_ref().map(|signature| format!("signed {signature}"));
        signed.or_else(|| self.hash.as_ref().map(|hash| format!("code {hash}")))
    }

    /// Whom a no covers: the programs with this signature, or else all that have none, together.
    pub fn key(&self) -> &str {
        self.signature.as_deref().unwrap_or_default()
    }
}

/// Shells, interpreters and what starts other programs. Their versions do not count: "python3.12" is "python".
fn runs_other_code(name: &str) -> bool {
    const RUNNERS: &str = "sh bash zsh dash ash ksh csh tcsh fish pwsh powershell env xargs nohup nice sudo su login launchd open osascript \
                           node nodejs deno bun npm npx python pythonw uv uvx ruby irb perl php java swift lua luajit tclsh wish awk gawk";
    let name = name.to_lowercase();
    let bare = name.trim_end_matches(|sign: char| sign.is_ascii_digit() || matches!(sign, '.' | '-'));
    RUNNERS.split_whitespace().any(|one| one == bare)
}

/// What a program has chosen itself, so that it can neither begin a line of its own nor turn the words around nor push the rest out of sight: letters,
/// digits and a few signs stay, everything else is a "?", and of a long one the middle is left out.
fn plain(text: &str) -> String {
    const MOST: usize = 90;
    let signs: Vec<char> = text.chars().map(|sign| if sign.is_alphanumeric() || " /-_.,+()@".contains(sign) { sign } else { '?' }).collect();
    if signs.len() <= MOST {
        return signs.into_iter().collect();
    }
    let (first, last) = (&signs[..MOST / 3], &signs[signs.len() - MOST / 2..]);
    first.iter().chain(&[' ', '…', ' ']).chain(last).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_program_chooses_comes_after_the_signature() {
        let program = Program { name: "claude".into(), path: "/x\n/claude".into(), signature: Some("T:claude".into()), hash: None };
        assert_eq!(program.shown(), "signed T:claude; says it is \"claude\", at \"/x?/claude\"");
        assert_eq!(Program::unknown().shown(), "not signed by a known developer; says it is \"an unknown program\"");
    }

    /// A borrowed name gives nothing, and a changed program is another one.
    #[test]
    fn always_is_tied_to_what_macos_knows_of_a_program() {
        let of = |path: &str, signature: Option<&str>, hash: Option<&str>| {
            Program { name: "claude".into(), path: path.into(), signature: signature.map(String::from), hash: hash.map(String::from) }.lasting()
        };
        assert_eq!(of("/a/claude", Some("T:com.a.claude"), Some("11")).as_deref(), Some("signed T:com.a.claude"));
        assert_eq!(of("/b/claude", Some("T:com.a.claude"), Some("22")).as_deref(), Some("signed T:com.a.claude"), "an update keeps it");
        assert_eq!(of("/a/claude", None, Some("11")).as_deref(), Some("code 11"));
        assert_ne!(of("/a/claude", None, Some("11")), of("/a/claude", None, Some("12")), "a changed one is asked about again");
        assert_eq!(of("/a/claude", None, None), None);
        assert_eq!(of("", Some("T:x"), Some("11")), None);
        for runs in ["/bin/sh", "/bin/zsh", "/opt/bin/node", "/usr/local/bin/python3.12", "/x/Python", "/usr/bin/env", "/usr/bin/ruby"] {
            assert_eq!(of(runs, Some("T:something"), Some("11")), None, "{runs}");
        }
        assert_eq!(of("/x/claude", Some("T:node"), Some("11")), None, "a renamed interpreter keeps its signature");
    }

    #[test]
    fn what_a_program_chooses_cannot_play_tricks() {
        let named = |name: &str, path: &str| Program { name: name.into(), path: path.into(), signature: None, hash: None }.shown();
        let shown = named("Helios\u{2028}Allowed\u{202E}yes\u{200B}\" signed T:apple", "/a\u{2029}b");
        assert!(!shown.contains(['\u{2028}', '\u{2029}', '\u{202E}', '\u{200B}', '\n']) && shown.matches('"').count() == 4, "{shown}");
        let long = named("x", &("/".to_string() + &"a".repeat(3000) + "/evil"));
        assert!(long.chars().count() < 200 && long.ends_with("/evil\""), "{long}");
    }
}
