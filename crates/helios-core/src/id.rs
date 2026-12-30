//! Identifiers that say what they belong to: `task_k3v9…`. Stored as plain text.

const LETTERS: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";

/// 12 characters out of 32, so two are never the same in practice.
fn random() -> String {
    let mut bytes = [0u8; 12];
    getrandom::fill(&mut bytes).expect("the system gives random numbers");
    bytes.iter().map(|byte| LETTERS[usize::from(byte % 32)] as char).collect()
}

macro_rules! ids {
    ($($name:ident $prefix:literal),+ $(,)?) => {$(
        #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(pub String);
        impl $name {
            #[allow(clippy::new_without_default)]
            pub fn new() -> Self { Self(format!("{}_{}", $prefix, random())) }
            pub fn as_str(&self) -> &str { &self.0 }
        }
        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str(&self.0) }
        }
    )+};
}

ids!(TaskId "task", StepId "step", ActionId "act", ObservationId "obs", HandoffId "hand", ApprovalId "appr", ArtifactId "art");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_has_prefix_and_length() {
        let id = TaskId::new();
        let rest = id.as_str().strip_prefix("task_").expect("the prefix");
        assert!(rest.len() == 12 && rest.bytes().all(|b| LETTERS.contains(&b)), "{id}");
        assert!(HandoffId::new().as_str().starts_with("hand_"));
        assert_ne!(TaskId::new(), TaskId::new());
    }
}
