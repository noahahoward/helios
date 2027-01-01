//! Shortcuts as a model writes them: `cmd+shift+s`.
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Combo {
    pub cmd: bool,
    pub shift: bool,
    pub opt: bool,
    pub ctrl: bool,
    pub key: String,
}

const NAMED: [&str; 22] = [
    "return",
    "tab",
    "esc",
    "space",
    "delete",
    "forwarddelete",
    "up",
    "down",
    "left",
    "right",
    "home",
    "end",
    "pageup",
    "pagedown",
    "comma",
    "period",
    "minus",
    "equal",
    "slash",
    "semicolon",
    "quote",
    "backslash",
];

impl Combo {
    /// A letter or a key such as space by itself, which means whatever the thing with the keyboard makes of it.
    pub fn is_bare(&self) -> bool {
        !(self.cmd || self.ctrl || self.opt) && !(self.key.len() > 1 && self.key.starts_with('f'))
    }

    /// None if it is no key that exists. Nothing is guessed.
    pub fn parse(text: &str) -> Option<Self> {
        let mut combo = Self::default();
        let words: Vec<_> = text.split('+').map(|word| word.trim().to_lowercase()).collect();
        let (key, modifiers) = words.split_last()?;
        for word in modifiers {
            let place = match word.as_str() {
                "cmd" | "command" => &mut combo.cmd,
                "shift" => &mut combo.shift,
                "opt" | "option" | "alt" => &mut combo.opt,
                "ctrl" | "control" => &mut combo.ctrl,
                _ => return None,
            };
            if std::mem::replace(place, true) {
                return None;
            }
        }
        let key = match key.as_str() {
            "enter" => "return",
            "escape" => "esc",
            "backspace" => "delete",
            key => key,
        };
        let is_function = key.strip_prefix('f').and_then(|number| number.parse().ok()).is_some_and(|number: u8| (1..=20).contains(&number) && key.len() < 4);
        let is_sign = key.len() == 1 && key.bytes().all(|sign| sign.is_ascii_lowercase() || sign.is_ascii_digit());
        combo.key = key.into();
        (is_function || is_sign || NAMED.contains(&key)).then_some(combo)
    }

    pub fn is(&self, text: &str) -> bool {
        Self::parse(text).as_ref() == Some(self)
    }
    pub fn is_plain(&self) -> bool {
        !(self.cmd || self.shift || self.opt || self.ctrl)
    }
}

impl fmt::Display for Combo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (is_held, name) in [(self.cmd, "cmd+"), (self.shift, "shift+"), (self.opt, "opt+"), (self.ctrl, "ctrl+")] {
            f.write_str(if is_held { name } else { "" })?;
        }
        f.write_str(&self.key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_people_write() {
        let read = |text| Combo::parse(text).map(|combo| combo.to_string());
        for (text, meant) in [
            ("Command + Shift + S", "cmd+shift+s"),
            ("shift+cmd+s", "cmd+shift+s"),
            ("enter", "return"),
            ("Backspace", "delete"),
            ("escape", "esc"),
            ("f5", "f5"),
            ("ctrl+alt+7", "opt+ctrl+7"),
        ] {
            assert_eq!(read(text).as_deref(), Some(meant), "{text}");
        }
        for nonsense in ["cmd+banana", "", "cmd+", "+", "cmd", "cmd+cmd+s", "f0", "f21", "f05x", "ä", "s+cmd", "hyper+s"] {
            assert_eq!(read(nonsense), None, "{nonsense}");
        }
    }
}
