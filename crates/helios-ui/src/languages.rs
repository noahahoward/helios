//! The languages the user speaks to Helios. Chosen in the settings, and until then those of this computer.
use helios_core::{Settings, settings::VOICE_LANGUAGES};
use helios_engine::dictation::LANGUAGES;

/// The code under which a language is listed, from something like "en-US". None for one the model does not know.
fn code(language: &str) -> Option<&'static str> {
    let first = language.split(['-', '_']).next()?.to_lowercase();
    // Filipino goes by two codes.
    let first = if first == "tl" { "fil" } else { &first };
    LANGUAGES.iter().map(|(code, _)| *code).find(|code| *code == first)
}

/// What the user has chosen, the first one first. Empty as long as nobody chose.
pub fn chosen(settings: &Settings) -> Vec<String> {
    settings.get(&VOICE_LANGUAGES).lines().filter(|line| code(line).is_some()).map(String::from).collect()
}

/// What is listened for. `computer` are the languages of this computer, like "en-US".
pub fn spoken(settings: &Settings, computer: &[String]) -> Vec<String> {
    let chosen = chosen(settings);
    if chosen.is_empty() { computer.to_vec() } else { chosen }
}

/// Every language there is, by name, and whether it is listened for.
pub fn listed(spoken: &[String]) -> Vec<(&'static str, &'static str, bool)> {
    let on: Vec<_> = spoken.iter().filter_map(|language| code(language)).collect();
    let mut all: Vec<_> = LANGUAGES.iter().filter(|(code, _)| *code != "tl").map(|&(code, name)| (code, name, on.contains(&code))).collect();
    all.sort_by_key(|(_, name, _)| *name);
    all
}

/// The names of what is listened for, the first one first.
pub fn names(spoken: &[String]) -> Vec<&'static str> {
    let mut names = vec![];
    for code in spoken.iter().filter_map(|language| code(language)) {
        let name = LANGUAGES.iter().find(|(known, _)| *known == code).map_or(code, |(_, name)| name);
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// Ticks or unticks one. With the last one gone, those of the computer count again.
pub fn toggle(settings: &Settings, computer: &[String], which: &str) -> std::io::Result<()> {
    let mut codes: Vec<&str> = vec![];
    for one in spoken(settings, computer).iter().filter_map(|language| code(language)) {
        if !codes.contains(&one) {
            codes.push(one);
        }
    }
    match codes.iter().position(|one| *one == which) {
        Some(at) => _ = codes.remove(at),
        None => codes.extend(code(which)),
    }
    settings.set(&VOICE_LANGUAGES, &codes.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn those_of_the_computer_count_until_somebody_chooses() {
        let folder = std::env::temp_dir().join(format!("helios-languages-{}", std::process::id()));
        let settings = Settings::open(&folder.join("settings.json"));
        let mac = ["de-DE".to_string(), "en-US".into(), "tlh".into(), "en-GB".into()];
        assert_eq!(spoken(&settings, &mac), mac);
        assert_eq!(names(&spoken(&settings, &mac)), ["German", "English"]);
        toggle(&settings, &mac, "fr").unwrap();
        assert_eq!(spoken(&settings, &mac), ["de", "en", "fr"], "what was there stays, and the first one stays first");
        toggle(&settings, &mac, "de").unwrap();
        toggle(&settings, &mac, "en").unwrap();
        assert_eq!(chosen(&settings), ["fr"]);
        toggle(&settings, &mac, "fr").unwrap();
        assert!(chosen(&settings).is_empty() && spoken(&settings, &mac) == mac, "nobody speaks nothing");
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn every_language_is_listed_once_by_name() {
        let all = listed(&["tl-PH".into()]);
        assert_eq!(all.len(), 30);
        assert!(all.is_sorted_by_key(|(_, name, _)| *name));
        assert_eq!(all.iter().filter(|(_, _, on)| *on).map(|(code, name, _)| (*code, *name)).collect::<Vec<_>>(), [("fil", "Filipino")]);
    }
}
