//! The files a release is made of must agree, so a push cannot go out with version, changelog and note telling different
//! stories. And whoever downloads Helios must find out how to open it right where they are told to install it.
//!
//! Each function says what is wrong with the text of its file, or nothing.

/// The version About shows: `MARKETING_VERSION` of `Config/Version.xcconfig`, three numbers.
fn version(xcconfig: &str) -> Option<&str> {
    let line = xcconfig.lines().find(|line| line.starts_with("MARKETING_VERSION"))?;
    let version = line.rsplit('=').next()?.trim();
    let numbers: Vec<_> = version.split('.').collect();
    (numbers.len() == 3 && numbers.iter().all(|number| is_number(number))).then_some(version)
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

fn cargo(version: &str, manifest: &str) -> Option<String> {
    let package = manifest.split("[workspace.package]").nth(1).unwrap_or_default().split("\n[").next().unwrap_or_default();
    let wanted = format!("version = \"{version}\"");
    (!package.lines().any(|line| line == wanted)).then(|| format!("Cargo.toml does not say {wanted} under [workspace.package]"))
}

/// The first entry is `## 1.2.3 — 2026-01-31`, of this version.
fn changelog(version: &str, text: &str) -> Option<String> {
    let entry = text.lines().find(|line| line.starts_with("## ")).unwrap_or_default();
    let date = entry.strip_prefix("## ").and_then(|rest| rest.strip_prefix(version)).and_then(|rest| rest.strip_prefix(" — "));
    let is_date = date.is_some_and(|date| {
        let parts: Vec<_> = date.split('-').collect();
        parts.iter().map(|part| part.len()).eq([4, 2, 2]) && parts.iter().all(|part| is_number(part))
    });
    (!is_date).then(|| format!("The newest entry of CHANGELOG.md is \"{entry}\", not of {version}. Bump both, and rewrite UPDATE-NOTE.md."))
}

/// Two short sentences. How to write them stands in a comment, which does not count.
fn note(text: &str) -> Option<String> {
    let mut rest = text;
    let mut note = String::new();
    while let Some((before, comment)) = rest.split_once("<!--") {
        let Some((_, after)) = comment.split_once("-->") else { break };
        note.push_str(before);
        rest = after;
    }
    note.push_str(rest);
    let note = note.trim();
    let mut letters = note.chars().peekable();
    let mut sentences = 0;
    while let Some(letter) = letters.next() {
        sentences += usize::from(matches!(letter, '.' | '!' | '?') && letters.peek().is_none_or(|next| next.is_whitespace()));
    }
    let length = note.chars().count();
    (sentences != 2 || length <= 20 || length >= 280).then(|| format!("UPDATE-NOTE.md is not two short sentences: \"{note}\""))
}

/// The steps for the first start are the very next part after `## Install`.
fn first_open(readme: &str) -> Option<String> {
    let lines: Vec<_> = readme.lines().collect();
    let headings: Vec<_> = (0..lines.len()).filter(|&at| lines[at].starts_with('#')).collect();
    let steps = headings.iter().position(|&at| lines[at] == "## Install").and_then(|install| {
        let [from, to] = [*headings.get(install + 1)?, *headings.get(install + 2)?];
        (lines[from] == "### The first time you open it").then(|| lines[from..to].join("\n"))
    });
    let complete = steps.is_some_and(|steps| ["Privacy & Security", "Open Anyway", "1.", "4."].iter().all(|words| steps.contains(words)));
    (!complete).then(|| "README.md: the steps for opening Helios the first time do not follow Install".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn file(name: &str) -> String {
        fs::read_to_string(format!("../{name}")).unwrap_or_else(|problem| panic!("{name}: {problem}"))
    }

    #[test]
    fn the_release_files_agree() {
        let xcconfig = file("Config/Version.xcconfig");
        let version = version(&xcconfig).expect("Config/Version.xcconfig names no version of three numbers");
        let problems =
            [cargo(version, &file("Cargo.toml")), changelog(version, &file("CHANGELOG.md")), note(&file("UPDATE-NOTE.md")), first_open(&file("README.md"))];
        assert_eq!(problems.into_iter().flatten().collect::<Vec<_>>(), Vec::<String>::new());
    }

    #[test]
    fn a_version_is_three_numbers() {
        assert_eq!(version("// about\nMARKETING_VERSION = 1.20.3\n"), Some("1.20.3"));
        for bad in ["", "1.2", "1.2.3.4", "1.2.x", "1..3", "v1.2.3"] {
            assert_eq!(version(&format!("MARKETING_VERSION = {bad}")), None, "{bad}");
        }
    }

    #[test]
    fn another_version_is_noticed() {
        let manifest = |version| format!("[workspace.package]\nversion = \"{version}\"\n[x]\nversion = \"1.2.3\"\n");
        assert_eq!(cargo("1.2.3", &manifest("1.2.3")), None);
        assert!(cargo("1.2.3", &manifest("1.2.4")).is_some());
        assert_eq!(changelog("1.2.3", "# Changes\n\n## 1.2.3 — 2026-01-31\n\n## 1.2.2 — 2026-01-01\n"), None);
        for bad in ["1.2.4 — 2026-01-31", "1.2.30 — 2026-01-31", "1.2.3 - 2026-01-31", "1.2.3 — 2026-1-31", "1.2.3 — 2026-01-31 x", "1.2.3"] {
            assert!(changelog("1.2.3", &format!("## {bad}\n## 1.2.3 — 2026-01-31\n")).is_some(), "{bad}");
        }
    }

    #[test]
    fn the_note_is_two_short_sentences() {
        assert_eq!(note("<!-- One. Two. Three.\n -->\nIt does a new thing.\nDoes version 1.2 of it work?\n"), None);
        let long = format!("It is long. {}.", "a".repeat(280));
        for bad in ["Only one sentence in all of this.", "One sentence. Two sentences. Three.", "Too. Short.", "<!-- It is hidden. All of it. -->", &long] {
            assert!(note(bad).is_some(), "{bad}");
        }
    }

    #[test]
    fn the_steps_follow_install() {
        let steps = "### The first time you open it\n1. Privacy & Security\n4. Open Anyway\n";
        assert_eq!(first_open(&format!("## Install\nGet it.\n{steps}### Then\n")), None);
        for bad in [
            format!("## Install\n{steps}"),
            format!("## Install\n## Other\n{steps}## More\n"),
            format!("{steps}## Install\n### Then\n## More\n"),
            "## Install\n### The first time you open it\n1. Privacy & Security\n4.\n## Then\nOpen Anyway\n".into(),
        ] {
            assert!(first_open(&bad).is_some(), "{bad}");
        }
    }
}
