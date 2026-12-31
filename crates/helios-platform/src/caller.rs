//! A program that asks from outside, as the system knows it.
use std::path::PathBuf;

/// The name of a program that cannot be told.
pub const UNKNOWN: &str = "an unknown program";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    /// The name of its file, for showing.
    pub name: String,
    /// Its full real path, for showing beside the name. Empty if it cannot be told.
    pub path: PathBuf,
    /// What a choice of the user is kept for: who has signed it, or else this one run of it. Empty if it cannot be told.
    pub key: String,
    /// Whether the user may be offered "always": a signed program that is no shell and no interpreter of scripts.
    pub can_be_always: bool,
}

impl Program {
    pub fn unknown() -> Self {
        Self { name: UNKNOWN.into(), path: PathBuf::new(), key: String::new(), can_be_always: false }
    }
}
