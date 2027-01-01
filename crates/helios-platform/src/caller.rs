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
    /// What its code calls itself in its signature, whoever has signed it. A renamed copy keeps it.
    pub identifier: Option<String>,
}

impl Program {
    pub fn unknown() -> Self {
        Self { name: "an unknown program".into(), path: PathBuf::new(), signature: None, identifier: None }
    }

    /// What the question to the user says about it. The signature comes first: a program chooses its name and its folders, and
    /// could write anything into them.
    pub fn shown(&self) -> String {
        let signature = self.signature.as_deref().map_or("not signed by a known developer".into(), |signature| format!("signed {signature}"));
        let path = plain(&self.path.to_string_lossy());
        let at = if path.is_empty() { path } else { format!(", at \"{path}\"") };
        // Without a signature that counts, what the code calls itself still says something: a renamed program keeps it.
        let other = |identifier: &&String| self.signature.is_none() && !identifier.eq_ignore_ascii_case(&self.name);
        let code = self.identifier.as_ref().filter(other).map_or(String::new(), |identifier| format!("; its code is called \"{}\"", plain(identifier)));
        format!("{signature}; says it is \"{}\"{at}{code}", plain(&self.name))
    }

    /// What "until Helios quits" is tied to: the team and identifier that Apple vouches for, never a name. None for every other program, which
    /// can only be let in this time: a hash or a path says nothing about what a program will be told to do. None also for a
    /// program whose work is to run whatever it is given, by its file name or by what its code calls itself: it would
    /// then let every script in. No such list is complete, which is why an Apple-vouched team is needed as well.
    pub fn lasting(&self) -> Option<String> {
        let signature = self.signature.as_ref()?;
        let file = self.path.file_name().and_then(|name| name.to_str())?;
        let parts = self.identifier.iter().flat_map(|identifier| identifier.split('.'));
        let runs = [file, &self.name].into_iter().chain(parts).any(runs_other_code);
        (!runs).then(|| format!("signed {signature}"))
    }

    /// Whom a no covers: the programs with this signature, or else all that have none, together.
    pub fn key(&self) -> &str {
        self.signature.as_deref().unwrap_or_default()
    }
}

/// Shells, interpreters, terminals, editors and whatever else starts other programs. A name counts also with a version or more
/// behind it, as in "python3.12", "node22" or "Code Helper (Plugin)".
fn runs_other_code(name: &str) -> bool {
    const RUNNERS: &str = "sh bash zsh dash ash ksh csh tcsh fish pwsh powershell env xargs nohup nice sudo su login launchd open find make \
        expect busybox tmux screen osascript automator shortcuts node nodejs deno bun npm npx python pythonw pypy uv uvx ruby irb perl \
        php java swift lua luajit julia tclsh wish awk gawk git ssh terminal iterm warp alacritty kitty wezterm ghostty hyper tabby \
        code cursor electron vscode vscodium windsurf zed xcode emacs vim nvim nano idea pycharm webstorm goland clion rider \
        sublime_text";
    let name = name.to_lowercase();
    let is_more = |rest: &str| !rest.starts_with(|sign: char| sign.is_alphabetic());
    RUNNERS.split_whitespace().any(|one| name.strip_prefix(one).is_some_and(is_more))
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
        let program = Program { name: "claude".into(), path: "/x\n/claude".into(), signature: Some("T:claude".into()), identifier: None };
        assert_eq!(program.shown(), "signed T:claude; says it is \"claude\", at \"/x?/claude\"");
        assert_eq!(Program::unknown().shown(), "not signed by a known developer; says it is \"an unknown program\"");
    }

    /// A borrowed name gives nothing: "until Helios quits" is only for what Apple has vouched for, and for nothing that runs what it is given.
    #[test]
    fn a_lasting_yes_is_only_for_a_program_apple_vouches_for_that_runs_nothing_else() {
        let of = |path: &str, signature: Option<&str>, identifier: Option<&str>| {
            let name = path.rsplit('/').next().unwrap_or_default().into();
            Program { name, path: path.into(), signature: signature.map(String::from), identifier: identifier.map(String::from) }.lasting()
        };
        let signed = |path: &str, identifier: &str| of(path, Some(&format!("TEAM:{identifier}")), Some(identifier));
        assert_eq!(signed("/a/claude", "com.a.claude-code").as_deref(), Some("signed TEAM:com.a.claude-code"));
        assert_eq!(signed("/b/codex", "codex").as_deref(), Some("signed TEAM:codex"), "an update elsewhere keeps it");
        assert_eq!(of("/a/claude", None, Some("claude")), None, "no team: this time only, whatever its code is");
        assert_eq!(of("/a/claude", None, None), None);
        assert_eq!(of("", Some("TEAM:x"), Some("x")), None);
        for runs in [
            "/bin/sh",
            "/bin/zsh",
            "/opt/bin/node",
            "/opt/bin/node22",
            "/usr/local/bin/python3.12",
            "/x/python3.13t",
            "/x/Python",
            "/usr/bin/env",
            "/usr/bin/ruby",
            "/opt/bin/tmux",
            "/usr/bin/screen",
            "/usr/bin/make",
            "/usr/bin/find",
            "/usr/bin/expect",
            "/x/busybox",
            "/x/deno",
            "/x/Electron",
            "/x/Code Helper (Plugin)",
            "/x/Terminal",
            "/x/vim",
        ] {
            assert_eq!(signed(runs, "com.somebody.thing"), None, "{runs}");
        }
        // A renamed copy is known by what its code calls itself.
        for identifier in ["node", "org.python.python", "com.apple.sh", "com.microsoft.VSCode.helper"] {
            assert_eq!(signed("/x/claude", identifier), None, "{identifier}");
        }
        for fine in ["/x/shortcut-keeper", "/x/nodal", "/x/envoy", "/x/finder-helper"] {
            assert!(signed(fine, "com.somebody.thing").is_some(), "{fine}");
        }
    }

    #[test]
    fn what_a_program_chooses_cannot_play_tricks() {
        let named = |name: &str, path: &str| Program { name: name.into(), path: path.into(), signature: None, identifier: Some("x\"\nevil".into()) }.shown();
        let shown = named("Helios\u{2028}Allowed\u{202E}yes\u{200B}\" signed T:apple", "/a\u{2029}b");
        assert!(!shown.contains(['\u{2028}', '\u{2029}', '\u{202E}', '\u{200B}', '\n']) && shown.matches('"').count() == 6, "{shown}");
        let path = ("/".to_string() + &"a".repeat(3000) + "/evil").into();
        let long = Program { name: "x".into(), path, signature: None, identifier: None }.shown();
        assert!(long.chars().count() < 200 && long.ends_with("/evil\""), "{long}");
    }
}
