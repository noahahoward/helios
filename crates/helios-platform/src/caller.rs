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
        let plain = |text: &str| text.chars().filter(|sign| !sign.is_control()).collect::<String>();
        let path = plain(&self.path.to_string_lossy());
        let at = if path.is_empty() { path } else { format!(", at {path}") };
        format!("{signature}; says it is {}{at}", plain(&self.name))
    }

    /// Whom a no covers: the programs with this signature, or else all that have none, together.
    pub fn key(&self) -> &str {
        self.signature.as_deref().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_program_chooses_comes_after_the_signature() {
        let program = Program { name: "claude".into(), path: "/x\n/claude".into(), signature: Some("T:claude".into()) };
        assert_eq!(program.shown(), "signed T:claude; says it is claude, at /x/claude");
        assert_eq!(Program::unknown().shown(), "not signed by a known developer; says it is an unknown program");
    }
}
