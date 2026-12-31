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

    /// What the question to the user says about it.
    pub fn shown(&self) -> String {
        let signature = self.signature.as_deref().map_or("not signed by a known developer".into(), |signature| format!("signed {signature}"));
        format!("says it is {} ({}, {signature})", self.name, self.path.display())
    }

    /// Whom a no covers: the programs with this signature, or else all that have none, together.
    pub fn key(&self) -> &str {
        self.signature.as_deref().unwrap_or_default()
    }
}
