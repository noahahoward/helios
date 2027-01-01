//! What an app can do, in its own words: everything its menus offer, with the keys for it. Whoever knows that needs nobody to explain the app.
use helios_actions::text::clean;
use helios_platform::MenuCommand;
use std::collections::HashMap;

/// So many letters at most, and so many items of one menu inside a menu, such as a list of fonts.
const MOST: usize = 2400;
const INSIDE: usize = 12;
const TITLE: &str = "what its menus offer:";
/// The system puts these into every app. They say nothing about this one.
const OF_THE_SYSTEM: [&str; 9] =
    ["Services", "Open Recent", "Move & Resize", "Full Screen Tile", "AutoFill", "Start Dictation", "Start Dictation…", "Emoji & Symbols", "Writing Tools"];

/// The commands for the model, one line for each menu. Empty if there are none. The keys are of use to whoever presses them, and whoever chooses by name
/// only mixes them up.
pub(crate) fn in_words(all: &[MenuCommand], with_keys: bool) -> String {
    // The first menu is about the app itself, and with it come the services of other apps.
    let own = all.first().and_then(|one| one.path.first());
    let is_wanted = |one: &&MenuCommand| {
        let [menu, .., _] = &one.path[..] else { return false };
        one.is_enabled && (Some(menu) != own || one.keys == "cmd+,") && menu != "Help" && !one.path.iter().any(|part| OF_THE_SYSTEM.contains(&part.as_str()))
    };
    let mut menus: Vec<(&str, Vec<String>)> = vec![];
    let mut inside = HashMap::<&[String], usize>::new();
    for one in all.iter().filter(is_wanted) {
        let (menu, item) = (one.path[0].as_str(), &one.path[1..]);
        if item.len() > 1 {
            let place = inside.entry(&one.path[..one.path.len() - 1]).or_default();
            *place += 1;
            if *place > INSIDE {
                continue;
            }
        }
        let keys = if with_keys { one.keys.replace(',', "comma") } else { String::new() };
        let about: Vec<&str> = [keys.as_str(), if one.is_on { "on" } else { "" }].into_iter().filter(|part| !part.is_empty()).collect();
        let about = if about.is_empty() { String::new() } else { format!(" ({})", about.join(", ")) };
        let words = item.iter().map(|part| clean(part).replace(';', ",")).collect::<Vec<_>>().join(" > ") + &about;
        match menus.iter_mut().find(|(name, _)| *name == menu) {
            Some((_, items)) => items.push(words),
            None => menus.push((menu, vec![words])),
        }
    }
    if menus.is_empty() {
        return String::new();
    }
    // Every menu gets its part, and what a short one leaves goes to the long ones.
    let mut left = MOST;
    let mut by_length: Vec<usize> = (0..menus.len()).collect();
    by_length.sort_by_key(|menu| length(&menus[*menu].1));
    for (place, menu) in by_length.into_iter().enumerate() {
        let (most, items) = (left / (menus.len() - place), &mut menus[menu].1);
        while length(items) > most && items.len() > 1 {
            items.pop();
        }
        left = left.saturating_sub(length(items));
    }
    let lines = menus.iter().map(|(menu, items)| format!("{}: {}\n", clean(menu), items.join("; ")));
    format!("{TITLE}\n{}", lines.collect::<String>())
}

fn length(items: &[String]) -> usize {
    items.iter().map(|item| item.chars().count() + 2).sum()
}

/// Without what a model may write in another way: the dots at the end, and capitals.
fn plain(name: &str) -> String {
    name.replace('…', "...").trim().trim_end_matches("...").trim_end().to_lowercase()
}

/// Every word without what tells one from many: "New Track" and "New Tracks" are one command, and apps change that from one version to the next.
fn bare(name: &str) -> String {
    let one =
        |word: &str| if word.chars().count() > 3 && !word.ends_with("ss") { word.strip_suffix('s').unwrap_or(word).to_string() } else { word.to_string() };
    name.split(' ').map(one).collect::<Vec<_>>().join(" ")
}

/// The command a model means with "Track > New Tracks…". It may have written the keys with it, or left out or mixed up the menu it stands in. Then the
/// command counts only if no other one is called that. What is called exactly so comes before what is called almost so.
pub(crate) fn meant<'a>(all: &'a [MenuCommand], path: &str) -> Option<&'a MenuCommand> {
    called(all, path, &|name| name.to_string()).unwrap_or_else(|| called(all, path, &bare).flatten())
}

/// None if nothing is called that, and `Some(None)` if it cannot be chosen or if nobody knows which one is meant.
fn called<'a>(all: &'a [MenuCommand], path: &str, read: &dyn Fn(&str) -> String) -> Option<Option<&'a MenuCommand>> {
    let said: Vec<String> = path.split('>').map(|part| read(&plain(part))).collect();
    let (last, before) = said.split_last()?;
    let is_last = |one: &MenuCommand| {
        let (Some(name), keys) = (one.path.last().map(|name| read(&plain(name))), one.keys.replace(',', "comma")) else { return false };
        let rest = last.strip_prefix(&name).map(|rest| rest.trim().trim_start_matches('(').trim_end_matches(')'));
        rest.is_some_and(|rest| rest.split(", ").all(|part| part.is_empty() || part == "on" || part == keys || part == one.keys))
    };
    let all: Vec<&MenuCommand> = all.iter().filter(|one| is_last(one)).collect();
    let is_there = |one: &&&MenuCommand| one.path[..one.path.len() - 1].iter().map(|part| read(&plain(part))).eq(before.iter().cloned());
    match (all.iter().find(is_there), &all[..]) {
        (_, []) => None,
        (Some(one), _) | (None, [one]) => Some(Some(*one).filter(|one| one.is_enabled && one.path.len() > 1)),
        _ => Some(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(path: &str, keys: &str) -> MenuCommand {
        MenuCommand { path: path.split(" > ").map(String::from).collect(), keys: keys.into(), is_enabled: true, is_on: false }
    }
    fn studio() -> Vec<MenuCommand> {
        vec![
            one("Studio > About Studio", ""),
            one("Studio > Settings…", "cmd+,"),
            one("Studio > Services > Make Sticky", ""),
            one("File > New…", "cmd+n"),
            one("File > Open Recent > my diary.band", ""),
            one("Edit > Emoji & Symbols", ""),
            MenuCommand { is_enabled: false, ..one("File > Save", "cmd+s") },
            one("Track > New Tracks…", "cmd+opt+n"),
            one("Track > Delete Track", "cmd+delete"),
            MenuCommand { is_on: true, ..one("View > Editor", "e") },
            one("Record > Count-in > None", ""),
            MenuCommand { is_on: true, ..one("Record > Count-in > 1 Bar", "") },
            one("Window > Musical Typing", "cmd+k"),
            one("Help > Studio Help", ""),
        ]
    }

    /// Seen in one music app, and true of every menu: a command is called a little differently in another version.
    #[test]
    fn finds_a_command_that_is_called_almost_so() {
        let all = [
            one("Track > New Track…", "cmd+opt+n"),
            one("Track > New Track With Duplicate Settings", ""),
            one("Mailbox > Get New Mail", ""),
            one("Message > Mark as Junk", ""),
            one("Arrange > Group Objects", ""),
            one("File > Close Tab", "cmd+w"),
            one("File > Close Tabs", ""),
            one("File > Delete Pass", ""),
        ];
        let name = |path: &str| meant(&all, path).map(|one| one.path.last().unwrap().clone());
        for (said, is) in [
            ("New Tracks…", "New Track…"),
            ("Track > New Tracks", "New Track…"),
            ("Arrange > Group Object", "Group Objects"),
            ("Mailboxes > Get New Mail", "Get New Mail"),
            // Both are there, so each is meant exactly.
            ("Close Tab", "Close Tab"),
            ("File > Close Tabs", "Close Tabs"),
        ] {
            assert_eq!(name(said).as_deref(), Some(is), "{said}");
        }
        for said in ["New Trackers", "New", "Mark as Jun", "Delete Pas", "Duplicate Settings"] {
            assert_eq!(name(said), None, "{said}");
        }
    }

    #[test]
    fn says_what_can_be_chosen_with_its_keys_and_what_is_on() {
        let words = in_words(&studio(), true);
        assert_eq!(
            words.lines().skip(1).collect::<Vec<_>>(),
            [
                "Studio: Settings… (cmd+comma)",
                "File: New… (cmd+n)",
                "Track: New Tracks… (cmd+opt+n); Delete Track (cmd+delete)",
                "View: Editor (e, on)",
                "Record: Count-in > None; Count-in > 1 Bar (on)",
                "Window: Musical Typing (cmd+k)",
            ]
        );
        assert_eq!(in_words(&[], true), "");
        assert!(in_words(&studio(), false).contains("\nTrack: New Tracks…; Delete Track\nView: Editor (on)\n"));
    }

    /// A name comes from the app or from a file, and none of them may end the line or look like something else.
    #[test]
    fn a_name_stays_one_name() {
        let odd = MenuCommand { path: vec!["File".into(), "a\nWindow: b; c".into()], ..one("File > x", "") };
        assert_eq!(in_words(&[one("Studio > About", ""), odd], true), format!("{TITLE}\nFile: a Window: b, c\n"));
    }

    #[test]
    fn a_big_app_says_something_of_every_menu() {
        let many: Vec<_> = (0..9).flat_map(|menu| (0..60).map(move |item| one(&format!("Menu{menu} > Something longer number {item}"), ""))).collect();
        let fonts: Vec<_> = (0..80).map(|font| one(&format!("Format > Font > Font {font}"), "")).chain([one("Format > Bold", "cmd+b")]).collect();
        let app = || [one("Studio > About", "")].into_iter();
        let words = in_words(&app().chain(many).collect::<Vec<_>>(), true);
        assert!(words.chars().count() <= MOST + 200, "{}", words.chars().count());
        assert!((0..9).all(|menu| words.contains(&format!("Menu{menu}: Something longer number 0;"))), "{words}");
        let words = in_words(&app().chain(fonts).collect::<Vec<_>>(), true);
        assert!(words.contains("Font > Font 0;") && words.contains("Bold (cmd+b)") && !words.contains("Font 60"), "{words}");
    }

    #[test]
    fn finds_the_command_that_is_meant_and_no_other() {
        let all = studio();
        for (said, is) in [
            ("Track > New Tracks…", Some("New Tracks…")),
            ("track > new tracks...", Some("New Tracks…")),
            ("View > Editor e", Some("Editor")),
            ("View > Editor (e, on)", Some("Editor")),
            ("Window > Musical Typing (cmd+k)", Some("Musical Typing")),
            ("Musical Typing cmd+k", Some("Musical Typing")),
            ("View > Musical Typing", Some("Musical Typing")),
            ("Record > Count-in > None", Some("None")),
            ("View > Keyboard", None),
            ("File > Save", None),
            ("Track", None),
            ("", None),
        ] {
            assert_eq!(meant(&all, said).and_then(|one| one.path.last()).map(String::as_str), is, "{said}");
        }
        let twice = [one("File > Share", ""), one("Edit > Share", "")];
        assert_eq!(meant(&twice, "View > Share"), None);
        assert_eq!(meant(&twice, "Edit > Share"), Some(&twice[1]));
    }
}
