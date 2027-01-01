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
}

impl Program {
    pub fn unknown() -> Self {
        Self { name: "an unknown program".into(), path: PathBuf::new(), signature: None }
    }

    /// What the question to the user says about it. The signature comes first: a program chooses its name and its folders, and
    /// could write anything into them.
    pub fn shown(&self) -> String {
        let signature = self.signature.as_deref().map_or("not signed by a known developer".into(), |signature| format!("signed {signature}"));
        let path = plain(&self.path.to_string_lossy());
        let at = if path.is_empty() { path } else { format!(", at \"{path}\"") };
        format!("{signature}; says it is \"{}\"{at}", plain(&self.name))
    }

    /// Whom a no covers: the programs with this signature, or else all that have none, together.
    pub fn key(&self) -> &str {
        self.signature.as_deref().unwrap_or_default()
    }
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
        let program = Program { name: "claude".into(), path: "/x\n/claude".into(), signature: Some("T:claude".into()) };
        assert_eq!(program.shown(), "signed T:claude; says it is \"claude\", at \"/x?/claude\"");
        assert_eq!(Program::unknown().shown(), "not signed by a known developer; says it is \"an unknown program\"");
    }

    #[test]
    fn what_a_program_chooses_cannot_play_tricks() {
        let named = |name: &str, path: &str| Program { name: name.into(), path: path.into(), signature: None }.shown();
        let shown = named("Helios\u{2028}Allowed\u{202E}yes\u{200B}\" signed T:apple", "/a\u{2029}b");
        assert!(!shown.contains(['\u{2028}', '\u{2029}', '\u{202E}', '\u{200B}', '\n']) && shown.matches('"').count() == 4, "{shown}");
        let long = named("x", &("/".to_string() + &"a".repeat(3000) + "/evil"));
        assert!(long.chars().count() < 200 && long.ends_with("/evil\""), "{long}");
    }
}
