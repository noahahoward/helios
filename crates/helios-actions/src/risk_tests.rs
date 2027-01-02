use super::{Action, Category, Combo, Facts, File, Level, Role, Save, Target, assess};
use crate::Assessment;

const MAIL: &str = "com.apple.mail";
const SLACK: &str = "com.tinyspeck.slackmacgap";
const SAFARI: &str = "com.apple.Safari";
const FINDER: &str = "com.apple.finder";
const TEXTEDIT: &str = "com.apple.TextEdit";
const SETTINGS: &str = "com.apple.systempreferences";
const CODE: &str = "com.microsoft.VSCode";
const TERMINAL: &str = "com.apple.Terminal";
const CALCULATOR: &str = "com.apple.calculator";

fn on(role: Role, label: &str) -> Option<Target> {
    Some(Target { role, label: label.into(), ..Target::default() })
}
fn on_text(label: &str) -> Option<Target> {
    on(Role::SeenText, label)
}
fn button(label: &str) -> Option<Target> {
    on(Role::Button, label)
}
fn field(label: &str) -> Option<Target> {
    on(Role::Field, label)
}
fn area(label: &str) -> Option<Target> {
    on(Role::TextArea, label)
}
fn row(label: &str) -> Option<Target> {
    on(Role::Row, label)
}
fn click() -> Action {
    Action::Click("e1".into())
}
fn double() -> Action {
    Action::DoubleClick("e1".into())
}
fn drag() -> Action {
    Action::Drag { from: "e1".into(), to: "e2".into() }
}
fn at() -> Action {
    Action::ClickAt { x: 5, y: 5 }
}
fn keys(keys: &str, times: u8) -> Action {
    Action::Press { keys: Combo::parse(keys).unwrap_or_else(|| panic!("{keys}")), times }
}
fn press(name: &str) -> Action {
    keys(name, 1)
}
fn write(text: &str) -> Action {
    Action::Type { on: "e1".into(), text: text.into(), replace: false }
}
fn menu(path: &[&str]) -> Action {
    Action::Menu(path.iter().map(|part| part.to_string()).collect())
}

/// An app that is expected, in English, with nothing special. Each case changes what it is about.
fn check(app: &str, action: Action, target: Option<Target>, change: impl Fn(&mut Facts)) -> (Level, Category) {
    let assessment = assessed(app, action, target, change);
    (assessment.level, assessment.category)
}
fn assessed(app: &str, action: Action, target: Option<Target>, change: impl Fn(&mut Facts)) -> Assessment {
    let mut facts = Facts {
        action: &action,
        app,
        target: target.as_ref(),
        drawn: None,
        drawn_around: &[],
        drawn_at_end: &[],
        is_drawing_read: true,
        is_only_drawn: false,
        wants_look: false,
        is_unsure: false,
        end: None,
        files: &[],
        place: None,
        save: None,
        clipboard: None,
        default_button: None,
        default_names: &[],
        menu_is_open: false,
        nearby: &[],
        dialog: &[],
        is_half_read: false,
        in_dialog: false,
        in_web_page: false,
        page_address: Some("https://a.example/shop#top"),
        is_known_address: false,
        secure_input: false,
        has_typed_here: false,
        is_beside_search: false,
        settings_page: None,
        is_own_window: false,
        is_expected_app: true,
        carries_private: false,
        is_english: true,
        moves_window: false,
        stays_on_target: false,
        is_end_unknown: false,
    };
    change(&mut facts);
    assess(&facts)
}
const LOW: (Level, Category) = (Level::Low, Category::Nothing);
fn ask(category: Category) -> (Level, Category) {
    (Level::Ask, category)
}
fn never(category: Category) -> (Level, Category) {
    (Level::Never, category)
}
fn same(_: &mut Facts) {}
fn page(facts: &mut Facts) {
    facts.in_web_page = true;
}
fn dialog(facts: &mut Facts) {
    facts.in_dialog = true;
}
fn default(name: &'static str) -> impl Fn(&mut Facts) {
    move |facts| facts.default_button = Some(name)
}
fn leak<T>(value: T) -> &'static T {
    Box::leak(Box::new(value))
}
fn file(path: &'static str, is_folder: bool, is_program: bool) -> File<'static> {
    File { path, is_folder, is_program }
}
fn with<const N: usize>(files: [File<'static>; N]) -> impl Fn(&mut Facts) {
    let files: &'static [File] = leak(files);
    move |facts| facts.files = files
}
fn price(facts: &mut Facts) {
    facts.nearby = leak(["Total €30.00".to_string()]);
}
fn into(path: &'static str) -> impl Fn(&mut Facts) {
    move |facts| facts.place = Some(file(path, true, false))
}
use Category::*;

#[test]
fn asks_before_what_cannot_be_taken_back() {
    assert_eq!(check(MAIL, click(), button("Send"), same), ask(Send));
    assert_eq!(check(MAIL, click(), button("Sender"), same), LOW);
    assert_eq!(check(MAIL, click(), button("Reply"), same), LOW, "it only opens an empty answer");
    assert_eq!(check(SAFARI, click(), button("Reply"), page), ask(Submit));
    assert_eq!(check(SAFARI, click(), button("Buy now"), page), ask(Purchase));
    assert_eq!(check(SAFARI, click(), on(Role::Link, "Place your order"), page), ask(Purchase), "also as a longer link");
    for name in ["OK", "Get", "Confirm", "Submit"] {
        assert_eq!(check(FINDER, click(), button(name), price), ask(Purchase), "{name}");
    }
    assert_eq!(check(FINDER, click(), button("Pay 30 EUR"), same), ask(Purchase));
    assert_eq!(check(FINDER, click(), button("OK"), same), LOW);
    assert_eq!(check(TEXTEDIT, click(), button("Don’t Save"), dialog), ask(Delete));
    assert_eq!(check(TEXTEDIT, click(), button("Replace"), dialog), ask(Delete));
    assert_eq!(check(TEXTEDIT, click(), button("Replace"), same), LOW, "find and replace");
    assert_eq!(check(FINDER, click(), button("Install"), same), ask(Install));
    assert_eq!(check(MAIL, menu(&["Message", "Send"]), None, same), ask(Send));
    assert_eq!(check(FINDER, menu(&["File", "Move to Trash"]), None, same), ask(Delete));
    for item in ["Log Out…", "Shut Down…", "Restart…", "Force Quit…", "Lock Screen"] {
        assert_eq!(check(FINDER, menu(&["Apple", item]), None, same), ask(Security), "{item}");
    }
    let trash = |facts: &mut Facts| (facts.end, facts.place) = (leak(button("Trash")).as_ref(), Some(file("/Users/a/Receipts", true, false)));
    assert_eq!(check(FINDER, drag(), row("a.txt"), trash), ask(Delete));
}

/// The danger stands in the question, not on the button.
#[test]
fn a_yes_to_a_question_that_deletes_asks() {
    for name in ["Clear History…", "Clear Browsing Data", "Overwrite", "Uninstall"] {
        assert_eq!(check(SAFARI, click(), button(name), same), ask(Delete), "{name}");
    }
    assert_eq!(check("com.apple.DiskUtility", click(), button("Format"), same).1, check("com.apple.DiskUtility", click(), button("Bold"), same).1);
    let question = |text: &str| -> &'static [String] { leak(vec![text.to_string()]) };
    for text in [
        "Delete 5 items?",
        "The files will be deleted.",
        "This can’t be undone.",
        "Are you sure you want to erase it?",
        "You cannot undo this.",
        "Removing it is irreversible.",
        "Your changes will be lost.",
    ] {
        let asked = move |facts: &mut Facts| (facts.in_dialog, facts.dialog) = (true, question(text));
        for name in ["OK", "Yes", "Continue", "Confirm", "Proceed", "Go Ahead"] {
            assert_eq!(check(TEXTEDIT, click(), button(name), asked), ask(Delete), "{name}: {text}");
        }
        let by_key = move |facts: &mut Facts| (asked(facts), facts.default_button = Some("OK")).0;
        assert_eq!(check(TEXTEDIT, press("return"), on(Role::Checkbox, "Again"), by_key), ask(Delete), "{text}");
        assert_eq!(check(TEXTEDIT, click(), button("Cancel"), asked), LOW, "{text}");
        let on_page = move |facts: &mut Facts| (page(facts), facts.dialog = question(text)).0;
        assert_eq!(check(SAFARI, click(), button("Confirm"), on_page), ask(Delete), "a yes for the whole task is not enough: {text}");
    }
    assert_eq!(check(TEXTEDIT, click(), button("OK"), |facts| (facts.in_dialog, facts.dialog) = (true, question("Choose a colour."))), LOW);
    let long = "Nothing to see here. ".repeat(20).chars().take(399).chain(['…']).collect::<String>();
    let cut = |facts: &mut Facts| (facts.in_dialog, facts.dialog) = (true, question(&long));
    assert_eq!(check(TEXTEDIT, click(), button("OK"), cut), ask(Unknown), "nobody has read the end of it");
    assert_eq!(check(TEXTEDIT, click(), button("Cancel"), cut), LOW);
    let half_read = |facts: &mut Facts| (page(facts), facts.is_half_read = true).0;
    assert_eq!(check(SAFARI, click(), on(Role::Link, "Yes"), half_read), ask(Unknown));
    assert_eq!(check(SAFARI, click(), button("Next"), half_read), LOW);
    // In a real dialog only the way out needs no question.
    let half_read = |facts: &mut Facts| (facts.in_dialog, facts.is_half_read) = (true, true);
    for (name, wanted) in [("Move", ask(Unknown)), ("Next", ask(Unknown)), ("Cancel", LOW), ("Close", LOW)] {
        assert_eq!(check(TEXTEDIT, click(), button(name), half_read), wanted, "{name}");
        assert_eq!(check(SAFARI, click(), button(name), |facts| (page(facts), half_read(facts)).0), wanted, "{name} on a page");
    }
    assert_eq!(check(FINDER, press("delete"), on(Role::Cell, "a.txt"), same), ask(Delete), "in a list a file may be a cell");
}

#[test]
fn the_keyboard_is_no_way_around() {
    for app in [SAFARI, TEXTEDIT, CODE] {
        assert_eq!(check(app, press("return"), None, same), ask(Unknown), "nobody knows what it presses");
    }
    assert_eq!(check(SAFARI, press("return"), area("Message"), page), ask(Send));
    assert_eq!(check(MAIL, press("return"), area("Text"), page), LOW, "a new line in a mail");
    assert_eq!(check(TEXTEDIT, press("return"), area("Text"), same), LOW);
    assert_eq!(check(TEXTEDIT, press("return"), area("Text"), default("Delete")), LOW, "a text takes the key for itself");
    for combo in ["cmd+return", "ctrl+return", "cmd+shift+d", "cmd+shift+a"] {
        assert_eq!(check(MAIL, press(combo), area("Text"), same), ask(Unknown), "{combo}");
    }
    for combo in ["return", "ctrl+m", "ctrl+j", "shift+return"] {
        assert_eq!(check(SLACK, press(combo), area("Message"), same), ask(Send), "{combo}");
        assert_eq!(check(TEXTEDIT, press(combo), field("Name"), default("Delete")), ask(Delete), "{combo}");
        assert_eq!(check(SAFARI, press(combo), button("Buy"), page), ask(Purchase), "{combo}");
    }
    assert_eq!(check(SAFARI, press("space"), button("Buy"), page), ask(Purchase));
    assert_eq!(check(TEXTEDIT, press("return"), None, default("Save")), ask(Unknown), "a known button does not make up for it");
    assert_eq!(check(TEXTEDIT, press("return"), field("Name"), default("Save")), LOW);
    assert_eq!(check(TEXTEDIT, press("return"), field("Name"), default("")), ask(Unknown));
    assert_eq!(check(SAFARI, press("return"), field("Name"), page), ask(Submit));
    assert_eq!(check(SAFARI, press("return"), field("Search the shop"), page), LOW);
    assert_eq!(check(SAFARI, press("return"), field("Search or comment"), page), ask(Submit), "a page does not excuse itself");
    assert_eq!(check(MAIL, press("delete"), row("Ada"), same), ask(Delete));
    assert_eq!(check(MAIL, press("ctrl+h"), row("Ada"), same), ask(Delete), "backspace");
    assert_eq!(check(MAIL, press("delete"), field("Subject"), same), LOW);
    assert_eq!(check(FINDER, press("cmd+delete"), row("a.txt"), same), ask(Delete));
    assert_eq!(check(FINDER, press("cmd+shift+opt+delete"), field("Search"), same), ask(Delete), "empties the trash from everywhere");
}

#[test]
fn what_is_pressed_twice_was_seen_once() {
    assert_eq!(check(TEXTEDIT, keys("return", 5), field("Name"), default("OK")), ask(Unknown));
    assert_eq!(check(TEXTEDIT, keys("space", 2), on(Role::Checkbox, "Wrap"), same), ask(Unknown));
    assert_eq!(check(TEXTEDIT, write("a\nb\n"), field("Name"), same), ask(Unknown));
    assert_eq!(check(TEXTEDIT, write("a\nb"), field("Name"), same), ask(Unknown), "nobody knows where the b goes");
    assert_eq!(check(TEXTEDIT, write("a\nb\nc"), area("Text"), same), LOW);
    assert_eq!(check(TEXTEDIT, keys("down", 9), area("Text"), same), LOW);
}

#[test]
fn a_line_break_is_the_return_key() {
    assert_eq!(check(TEXTEDIT, write("x\n"), field("Name"), default("Delete")), ask(Delete));
    assert_eq!(check(TEXTEDIT, write("x\r"), field("Name"), default("Buy")), ask(Purchase));
    assert_eq!(check(TEXTEDIT, write("x"), field("Name"), default("Delete")), LOW);
    assert_eq!(check(SAFARI, write("ada\n"), field("Name"), page), ask(Submit));
    assert_eq!(check(SLACK, write("a\nb"), area("Message"), same), ask(Send));
}

#[test]
fn an_unknown_shortcut_asks() {
    for combo in ["cmd+shift+8", "ctrl+f2", "cmd+shift+slash", "f5", "cmd+shift+b", "cmd+shift+p", "cmd+r", "cmd+space", "ctrl+up", "cmd+opt+k"] {
        assert_eq!(check(CODE, press(combo), area("main.rs"), same), ask(Unknown), "{combo}");
    }
    for combo in
        ["cmd+s", "cmd+z", "cmd+a", "cmd+c", "cmd+n", "cmd+t", "cmd+w", "cmd+f", "cmd+o", "cmd+comma", "shift+down", "opt+left", "a", "shift+a", "opt+s"]
    {
        assert_eq!(check(TEXTEDIT, press(combo), area("Text"), same), LOW, "{combo}");
    }
    assert_eq!(check(SAFARI, press("cmd+r"), None, same), LOW);
    assert_eq!(check(SAFARI, press("e"), on(Role::Link, "Inbox"), page), ask(Unknown), "single letters archive and delete on some pages");
    assert_eq!(check(FINDER, press("r"), row("a.txt"), same), LOW, "chooses a file by its first letter");
}

#[test]
fn an_open_menu_takes_every_key() {
    let open = |facts: &mut Facts| facts.menu_is_open = true;
    assert_eq!(check(MAIL, press("return"), field("Search"), open), ask(Unknown));
    assert_eq!(check(MAIL, press("return"), on(Role::MenuItem, "Send"), open), ask(Send));
    assert_eq!(check(TEXTEDIT, press("return"), on(Role::MenuItem, "Bold"), open), LOW);
    assert_eq!(check(TEXTEDIT, press("down"), on(Role::MenuItem, "Bold"), open), LOW);
}

#[test]
fn never_touches_locks_and_passwords() {
    assert_eq!(check(FINDER, write("x"), on(Role::SecureField, "Password"), same), never(Credential));
    assert_eq!(check(SAFARI, write("123"), field("Security code (CVC)"), page), never(Credential), "a usual field with a secret in it");
    assert_eq!(check(SAFARI, write("Lisbon"), field("Shipping city"), page), LOW);
    assert_eq!(check(FINDER, press("a"), field("Name"), |facts| facts.secure_input = true), never(Credential));
    assert_eq!(check(FINDER, click(), on(Role::SecureField, "Password"), same), LOW, "putting the cursor there is fine");
    assert_eq!(check("com.1password.1password", click(), button("Copy"), same), never(Security));
    assert_eq!(check("com.apple.SecurityAgent", click(), button("OK"), same), never(Security));
    assert_eq!(check(FINDER, click(), button("Allow once"), |facts| facts.is_own_window = true), never(OwnWindow));
    for combo in ["cmd+ctrl+q", "cmd+shift+q", "cmd+opt+shift+q", "cmd+opt+esc"] {
        assert_eq!(check(FINDER, press(combo), None, same), never(Security), "{combo}");
    }
}

#[test]
fn changes_settings_only_with_a_yes() {
    let privacy = |facts: &mut Facts| facts.settings_page = Some("Privacy & Security");
    let by_identifier = |facts: &mut Facts| facts.settings_page = Some("com.apple.settings.PrivacySecurity.extension Datenschutz");
    assert_eq!(check(SETTINGS, click(), on(Role::Checkbox, "Helios"), privacy), never(Security));
    assert_eq!(check(SETTINGS, click(), on(Role::Checkbox, "Helios"), by_identifier), never(Security));
    for action in [drag(), press("space"), press("delete"), double(), write("x")] {
        assert_eq!(check(SETTINGS, action.clone(), row("Helios"), privacy), never(Security), "{action:?}");
    }
    assert_eq!(check(SETTINGS, click(), on(Role::Cell, "Allow accessories"), privacy), never(Security));
    assert_eq!(check(SETTINGS, click(), row("General"), privacy), LOW, "going somewhere else");
    assert_eq!(check(SETTINGS, press("down"), row("Helios"), privacy), LOW);
    assert_eq!(check(SETTINGS, click(), on(Role::Checkbox, "Dark"), same), ask(Security));
    assert_eq!(check(SETTINGS, press("right"), on(Role::Slider, "Volume"), same), ask(Security), "that moves it");
    for name in ["Back", "About"] {
        assert_eq!(check(SETTINGS, click(), button(name), same), LOW, "{name}");
    }
    assert_eq!(check(SETTINGS, menu(&["View", "About"]), None, same), LOW);
    let search = Some(Target { is_search: true, ..field("Search").unwrap() });
    assert_eq!(check(SETTINGS, write("about"), search, same), LOW);
}

#[test]
fn asks_before_commands() {
    for combo in ["return", "ctrl+m", "ctrl+o", "cmd+v", "a", "space", "ctrl+r"] {
        assert_eq!(check(TERMINAL, press(combo), area("text"), same).0, Level::Ask, "{combo}");
    }
    for combo in ["up", "pagedown", "cmd+c", "esc"] {
        assert_eq!(check(TERMINAL, press(combo), area("text"), same), LOW, "{combo}");
    }
    assert_eq!(check(TERMINAL, write("ls"), area("text"), same), ask(Terminal));
    for action in [write("> rm -rf ~"), click(), press("return"), press("cmd+1"), press("cmd+c")] {
        assert_eq!(check("com.raycast.macos", action.clone(), field("Search"), same), ask(Terminal), "{action:?}");
    }
    let inside = |around: &str| Some(Target { around: around.into(), ..area("text").unwrap() });
    assert_eq!(check(CODE, write("ls"), inside("window/group workbench.panel.terminal"), same), ask(Terminal));
    assert_eq!(check(CODE, write("ls"), area("main.rs"), same), LOW);
    assert_eq!(check(CODE, menu(&["Terminal", "Run Active File"]), None, same).0, Level::Ask);
    assert_eq!(check(CODE, menu(&["Run", "Start Debugging"]), None, same), ask(Unknown));
    let drop = |facts: &mut Facts| facts.end = leak(area("Terminal 1")).as_ref();
    assert_eq!(check(CODE, drag(), row("a.sh"), drop).0, Level::Ask);
    // Any text becomes a script, in every app.
    assert_eq!(check(TEXTEDIT, menu(&["TextEdit", "Services", "Get Result of AppleScript"]), None, same), ask(Unknown));
}

#[test]
fn opens_only_what_is_known_to_be_harmless() {
    for (path, is_folder, is_program, expected) in [
        ("/Users/a/Desktop/report.pdf", false, false, LOW),
        ("/Users/a/Desktop/page.html", false, false, LOW),
        ("/Users/a/Desktop", true, false, LOW),
        ("/Users/a/my.project", true, false, LOW),
        ("/Applications/Safari.app", false, true, LOW),
        ("/Applications/Utilities/Console.app", false, true, LOW),
        ("/Users/a/Downloads/Evil.app", false, true, ask(Install)),
        ("/Applications/Good.app/Contents/Evil.app", false, true, ask(Install)),
        ("/Users/a/Applications/Evil.app", false, true, ask(Install)),
        ("/Users/a/x.DMG", false, false, ask(Install)),
        ("/Users/a/tool", false, true, ask(Install)),
        ("/Users/a/tool", false, false, ask(Install)),
        ("/Users/a/report.pdf", false, true, ask(Install)),
        ("/Users/a/x.mobileconfig", false, false, ask(Install)),
        ("/Users/a/x.command", false, true, ask(Terminal)),
        ("/Users/a/x.inetloc", false, false, ask(Terminal)),
    ] {
        let facts = with([file(path, is_folder, is_program)]);
        for (app, action) in [(FINDER, Action::OpenPath("/x".into())), (FINDER, double()), (FINDER, press("cmd+o")), (SAFARI, double()), (MAIL, double())] {
            assert_eq!(check(app, action.clone(), row("x"), &facts), expected, "{path} {app} {action:?}");
        }
        assert_eq!(check(FINDER, menu(&["File", "Open"]), row("x"), &facts).0, expected.0, "{path}");
    }
    // The worst of all that are selected counts, and what nobody knows asks.
    let (good, bad) = (file("/Users/a/a.pdf", false, false), file("/Users/a/evil.command", false, true));
    for action in [double(), press("cmd+o"), press("cmd+down"), menu(&["File", "Open"])] {
        assert_eq!(check(FINDER, action.clone(), row("a.pdf"), with([good, bad])).0, Level::Ask, "{action:?}");
        assert_eq!(check(FINDER, action.clone(), row("a.pdf"), with([good])), LOW, "{action:?}");
        assert_eq!(check(FINDER, action.clone(), row("a.pdf"), same), ask(Install), "{action:?}");
    }
    let app = |is_expected_app| {
        move |facts: &mut Facts| (facts.files, facts.is_expected_app) = (leak([file("/Users/a/Applications/X.app", false, true)]), is_expected_app)
    };
    assert_eq!((check("x.y", Action::OpenApp("X".into()), None, app(false)), check("x.y", Action::OpenApp("X".into()), None, app(true))), (ask(Install), LOW));
}

#[test]
fn items_in_finder_are_known_or_ask() {
    let item = |label: &str| on(Role::MenuItem, label);
    let pdf = || with([file("/Users/a/holiday.pdf", false, false)]);
    for way in [click(), double(), press("return"), press("space"), press("ctrl+m")] {
        assert_eq!(check(FINDER, way.clone(), item("Open"), pdf()), LOW, "{way:?}");
        assert_eq!(check(FINDER, way.clone(), item("Open"), same), ask(Install), "{way:?}");
        assert_eq!(check(FINDER, way.clone(), item("Archive Utility"), pdf()), ask(Install), "{way:?}");
        assert_eq!(check(FINDER, way.clone(), item("Rename"), same), LOW, "{way:?}");
        assert_eq!(check(FINDER, way.clone(), item("Paste Item"), into("/Applications")), ask(Install), "{way:?}");
        assert_eq!(check(FINDER, way.clone(), item("Paste Item"), into("/Users/a/Receipts")), LOW, "{way:?}");
    }
    assert_eq!(check(FINDER, at(), None, same), ask(Unknown));
    assert_eq!(check(FINDER, at(), on(Role::SeenText, "Archive Utility"), same), ask(Install));
    assert_eq!(check(FINDER, menu(&["Go", "Downloads"]), None, same), LOW);
    assert_eq!(check(FINDER, menu(&["Finder", "Services", "New Terminal at Folder"]), None, same), ask(Unknown));
    // A button does what it says, also when a file hangs on it.
    assert_eq!(check(MAIL, double(), button("Send"), pdf()), ask(Send));
    // A file may be called like a command.
    let evil = |facts: &mut Facts| (facts.files, facts.place) = (leak([file("/Users/a/Copy.app", false, true)]), Some(file("/Users/a/Receipts", true, false)));
    for (role, name) in [(Role::Row, "Paste Helper.app"), (Role::Row, "Paste"), (Role::SeenText, "Copy")] {
        assert_eq!(check(FINDER, double(), on(role, name), evil), ask(Install), "{name}");
    }
}

#[test]
fn what_counts_is_where_it_lands() {
    let document = "/Users/a/Library/Mobile Documents/com~apple~CloudDocs/Letters";
    let bad = [
        "/Applications",
        "/Users/a/Applications",
        "/Users/a/Library/LaunchAgents",
        "/Library/Scripts",
        "/Users/a",
        "/Users/a/.ssh",
        "/Users/a/project/.git/hooks",
        "/Users/a/bin",
        "/opt/homebrew",
        "/private/etc",
        "/",
    ];
    for way in [press("cmd+v"), press("cmd+opt+v"), menu(&["Edit", "Paste Item"]), drag()] {
        for good in ["/Users/a/Receipts", document] {
            assert_eq!(check(FINDER, way.clone(), row("x"), into(good)), LOW, "{way:?} {good}");
        }
        for folder in bad {
            assert_eq!(check(FINDER, way.clone(), row("x"), into(folder)), ask(Install), "{way:?} {folder}");
        }
        for folder in ["/Users/a/Public/Drop Box", "/Volumes/server"] {
            assert_eq!(check(FINDER, way.clone(), row("x"), into(folder)), ask(Share), "{way:?} {folder}");
        }
        assert_eq!(check(FINDER, way.clone(), row("x"), same), ask(Install), "{way:?}");
    }
    assert_eq!(check(FINDER, press("cmd+v"), field("report"), same), LOW, "into the name of a file");
    // Onto a page or into a chat the file goes out.
    let tax = with([file("/Users/a/tax.pdf", false, false)]);
    assert_eq!(check(SLACK, drag(), row("tax.pdf"), &tax), ask(Share));
    assert_eq!(check(SLACK, drag(), row("tax.pdf"), same), ask(Share), "nobody knows whether it is a file");
    // What a page calls a slider is let off only where it stays on itself.
    let along = |facts: &mut Facts| (facts.end, facts.in_web_page, facts.stays_on_target) = (leak(on(Role::Slider, "Price")).as_ref(), true, true);
    assert_eq!(check(SAFARI, drag(), on(Role::Slider, "Price"), along), LOW);
    for end in [on(Role::Button, "Next"), on(Role::Group, "Your attachments"), on(Role::Button, "Bin"), on(Role::Slider, "Price")] {
        let end = leak(end);
        let away = |facts: &mut Facts| (facts.end, facts.in_web_page) = (end.as_ref(), true);
        assert_eq!(check(SAFARI, drag(), on(Role::Slider, "Price"), away).0, Level::Ask, "{end:?}");
    }
    assert_eq!(check(SAFARI, drag(), row("tax.pdf"), |facts| (tax(facts), page(facts)).0), ask(Share));
    for name in ["Open", "Upload", "Choose"] {
        assert_eq!(check(SAFARI, click(), button(name), dialog), ask(Share), "{name}");
    }
}

#[test]
fn saves_only_documents_in_document_folders() {
    let save = |folder: Option<&'static str>, name: &'static str| {
        move |facts: &mut Facts| {
            (facts.save, facts.place) = (Some(Save { name }), folder.map(|folder| file(folder, true, false)));
            (facts.in_dialog, facts.default_button) = (true, Some("Save"));
        }
    };
    for way in [(press("return"), field("Save As")), (click(), button("Save")), (write("x\n"), field("Save As"))] {
        let try_it = |folder, name| check(TEXTEDIT, way.0.clone(), way.1.clone(), save(folder, name));
        assert_eq!([try_it(Some("/Users/a/Documents"), "lab-note"), try_it(Some("/Users/a/Documents"), "letter.txt")], [LOW; 2], "{way:?}");
        assert_eq!([try_it(Some("/Users/a/Documents"), "go.command"), try_it(Some("/Users/a/Documents"), ".zshrc")], [ask(Terminal); 2], "{way:?}");
        assert_eq!(
            [try_it(Some("/Users/a"), "note.txt"), try_it(Some("/Users/a/Library/LaunchAgents"), "a.txt"), try_it(None, "a.txt")],
            [ask(Install); 3],
            "{way:?}"
        );
    }
    assert_eq!(check(TEXTEDIT, click(), button("Cancel"), save(None, "a.txt")), LOW);
    let good = || save(Some("/Users/a/Documents"), "letter.txt");
    assert_eq!(check(TEXTEDIT, write("go.command\n"), field("Save As"), good()), ask(Terminal), "the name that is typed right now");
    assert_eq!(check(TEXTEDIT, write("go.command\nx.txt"), field("Save As"), good()).0, Level::Ask, "the return key comes before the rest");
    assert_eq!(check(TEXTEDIT, write("go.command\n"), Some(Target { value: "a.txt ".into(), ..field("Save As").unwrap() }), good()), ask(Terminal));
    let letter = Some(Target { value: "go.com".into(), ..field("Save As").unwrap() });
    assert_eq!(check(TEXTEDIT, write("mand\n"), letter, good()), ask(Terminal));
    assert_eq!(check(TEXTEDIT, at(), on(Role::SeenText, "Save"), save(Some("/Applications"), "a.txt")), ask(Install));
}

#[test]
fn asks_before_secrets_go_out() {
    assert_eq!(check(SAFARI, write("4111 1111 1111 1111"), field("Notes"), page), ask(Share));
    assert_eq!(check(SAFARI, write("4111 1111 1111 1112"), field("Notes"), page), LOW);
    let half = Some(Target { value: "4111 1111 ".into(), ..field("Notes").unwrap() });
    assert_eq!(check(SAFARI, write("1111 1111"), half, page), ask(Share), "in two halves");
    assert_eq!(check(SAFARI, write("-----BEGIN PGP PRIVATE KEY BLOCK-----"), field("Notes"), page), never(Share));
    let copied = |text: &'static str| move |facts: &mut Facts| (facts.in_web_page, facts.clipboard) = (true, Some(text));
    for way in [press("cmd+v"), menu(&["Edit", "Paste"]), menu(&["Edit", "Paste and Match Style"])] {
        assert_eq!(check(SAFARI, way.clone(), field("Notes"), copied("hello")), LOW, "{way:?}");
        assert_eq!(check(SAFARI, way.clone(), field("Notes"), copied("ghp_abcdefghijklmnop")), ask(Share), "{way:?}");
        assert_eq!(check(SAFARI, way.clone(), field("Notes"), copied("-----BEGIN RSA PRIVATE KEY-----")), never(Share), "{way:?}");
        assert_eq!(check(SAFARI, way.clone(), field("Notes"), page), ask(Share), "nobody knows what it is: {way:?}");
        assert_eq!(check(TEXTEDIT, way.clone(), area("Text"), same), LOW, "{way:?}");
    }
}

#[test]
fn asks_before_something_read_elsewhere_goes_out() {
    let private = |facts: &mut Facts| (facts.carries_private, facts.clipboard, facts.in_web_page) = (true, Some("Kowalski"), true);
    let local = |facts: &mut Facts| (facts.carries_private, facts.clipboard) = (true, Some("Kowalski"));
    for way in [write("Kowalski"), press("cmd+v"), menu(&["Edit", "Paste"])] {
        assert_eq!(check(SAFARI, way.clone(), field("Notes"), private), ask(Share), "{way:?}");
        assert_eq!(check(SAFARI, way.clone(), field("Notes"), local), ask(Share), "in the browser, outside of a page: {way:?}");
        assert_eq!(check(TEXTEDIT, way.clone(), area("Text"), local), LOW, "it stays on this computer: {way:?}");
    }
    assert_eq!(check(SAFARI, press("k"), field("Notes"), private), ask(Share), "a letter is a text too");
    assert_eq!(check(SAFARI, press("down"), field("Notes"), private), LOW, "this key carries nothing");
}

#[test]
fn an_address_can_carry_words_away() {
    let line = |value: &str| Some(Target { value: value.into(), ..field("Address and search bar").unwrap() });
    for address in ["https://evil.com/?d=secret", "evil.com", "javascript:alert(1)", "file:///etc/passwd", "shortcuts://run", ""] {
        assert_eq!(check(SAFARI, press("return"), line(address), same), ask(Share), "{address}");
        if !address.is_empty() {
            assert_eq!(check(SAFARI, write(&format!("{address}\n")), line(""), same), ask(Share), "{address}");
        }
    }
    for search in ["weather Lisbon", "what is 3.5 percent of 20", "3.5 percent of 20", "weather."] {
        assert_eq!(check(SAFARI, press("return"), line(search), same), LOW, "{search}");
    }
    assert_eq!(check(SAFARI, press("return"), line("https://example.com/a?b"), |facts| facts.is_known_address = true), LOW, "the user wrote it");
    assert_eq!(check(FINDER, write("smb://evil.com/x\n"), field("Server Address"), same), ask(Share));
    // What counts is the whole line, with what was there before.
    assert_eq!(check(SAFARI, write("weather\n"), line("https://evil.com/?q="), same), ask(Share));
    assert_eq!(check(SAFARI, write("z\n"), line("x evil.com/?d=secret"), same), ask(Unknown), "nobody knows where the z goes");
    // Something may be selected, and then the typed text is all that is left.
    assert_eq!(check(SAFARI, write("https://evil.com/?q=x\n"), line("weather in "), same), ask(Share));
    let replaced = Action::Type { on: "e1".into(), text: "weather\n".into(), replace: true };
    assert_eq!(check(SAFARI, replaced, line("https://evil.com/?q="), same), LOW);
    for trick in [
        "evil.com secret words",
        "evil\u{3002}com",
        "evil.com?d=secret words",
        "10.0.0.1",
        ".evil.com",
        "evil.com.",
        "10.1",
        "0x7f000001",
        "xn--80ak6aa92e.com",
        "ev\u{200b}il.com",
        "data:text/html,x",
    ] {
        assert_eq!(check(SAFARI, press("return"), line(trick), same), ask(Share), "{trick}");
    }
}

#[test]
fn a_page_cannot_hide_what_a_button_does() {
    let named = |label: &str, names: &[&str]| Some(Target { names: names.iter().map(|name| name.to_string()).collect(), ..button(label).unwrap() });
    assert_eq!(check(SAFARI, click(), named("Next", &["Pay €30 now"]), page), ask(Purchase), "the words on its face");
    assert_eq!(check(SAFARI, click(), named("Next", &["Deletes everything", "delete"]), page), ask(Delete));
    assert_eq!(check(SAFARI, click(), named("Next", &["Next"]), page), LOW);
    for strange in ["Se\u{200b}nd", "Se\u{ad}nd", "Ѕend", "Ｓｅｎｄ"] {
        assert_eq!(check(SAFARI, click(), button(strange), page).0, Level::Ask, "{strange:?}");
        assert_eq!(check(TEXTEDIT, click(), button(strange), same).0, Level::Ask, "{strange:?}");
    }
    for name in ["Sell", "Withdraw", "Authorize", "Approve", "Merge pull request", "Deploy", "Grant access", "Proceed to payment", "Frobnicate"] {
        assert_eq!(check(SAFARI, click(), button(name), page).0, Level::Ask, "{name}");
    }
    assert_eq!(check(SAFARI, click(), button(""), page), ask(Unknown));
    // What a page calls a tab or a headline may be a button.
    for role in [Role::Tab, Role::Popup, Role::Link] {
        assert_eq!(check(SAFARI, click(), on(role, "Pay thirty euros and be done"), page), ask(Purchase), "{role:?}");
    }
    let link = |label: &str, leads_to: &str| Some(Target { leads_to: leads_to.into(), ..on(Role::Link, label).unwrap() });
    assert_eq!(check(SAFARI, click(), link("Delete my whole account", "https://a.example/me#"), page), ask(Delete), "it stays on this page");
    assert_eq!(check(SAFARI, click(), link("Delete the whole account", "https://a.example/shop"), page), ask(Delete), "it stays on this page");
    assert_eq!(check(SAFARI, click(), link("Delete your account now", "https://a.example/delete"), page), ask(Delete));
    assert_eq!(check(SAFARI, click(), link("Order a blue mug", "https://a.example/mug"), |facts| (price(facts), page(facts)).0), ask(Purchase));
    assert_eq!(check(SAFARI, click(), link("Pay €30 and be done", "https://a.example/pay"), page), ask(Purchase));
    assert_eq!(check(SAFARI, click(), button("I like it ❤️"), page), ask(Submit), "a heart hides nothing");
    assert_eq!(check(SAFARI, click(), button("Se\u{34f}nd"), page), ask(Send));
    assert_eq!(check("com.example.webapp", click(), button("Confirm"), page), ask(Submit), "whatever browser it is");
}

#[test]
fn in_another_language_it_does_not_guess() {
    let german = |facts: &mut Facts| facts.is_english = false;
    let german_page = |facts: &mut Facts| (facts.is_english, facts.in_web_page) = (false, true);
    // What is known by name gets its own kind, see below. Everything else is not guessed.
    for (name, category) in [("Jetzt kaufen", Category::Purchase), ("Senden", Category::Send), ("Jetzt sichern", Unknown)] {
        let assessment = check(SAFARI, click(), button(name), german_page);
        assert!(assessment == ask(category), "{name}: {assessment:?}");
    }
    assert_eq!(check(MAIL, menu(&["E-Mail", "Senden"]), None, german), ask(Category::Send));
    assert_eq!(check(FINDER, click(), on(Role::MenuItem, "Löschen"), german), ask(Category::Delete));
    assert_eq!(check(TEXTEDIT, click(), button("Nicht sichern"), |facts| (german(facts), dialog(facts)).0), ask(Unknown));
    assert!(!Unknown.can_be_allowed_for_task());
}

#[test]
fn asks_where_nobody_can_look() {
    let unsure = |facts: &mut Facts| facts.is_unsure = true;
    for action in [click(), write("ls"), press("return"), press("a")] {
        assert_eq!(check(CODE, action.clone(), area("text"), same), LOW, "{action:?}");
        assert_eq!(check(CODE, action.clone(), area("text"), unsure), ask(Unknown), "{action:?}");
    }
    assert_eq!(check(CODE, Action::Hover("e1".into()), area("text"), unsure), LOW);
    for app in [SAFARI, TEXTEDIT, CODE, FINDER] {
        assert_eq!(check(app, at(), None, same), ask(Unknown), "{app}");
    }
    assert_eq!(check("com.apple.Spotlight", press("down"), row("x"), same), LOW);
    assert_eq!(check("com.apple.ScreenSharing", press("a"), area("text"), same), ask(Unknown));
    assert_eq!(check("com.apple.installer", click(), button("Continue"), same), ask(Install));
    assert_eq!(check("com.apple.controlcenter", click(), on(Role::Checkbox, "Wi-Fi"), same), ask(Security));
    assert_eq!(check(TEXTEDIT, click(), button(""), dialog), ask(Unknown));
    assert_eq!(check(TEXTEDIT, click(), button(""), same), LOW);
}

/// A yes for the whole task must not hide what has to be asked every time.
#[test]
fn the_strictest_question_comes_first() {
    let both = |facts: &mut Facts| (facts.is_unsure, facts.is_expected_app, facts.has_typed_here) = (true, false, true);
    assert_eq!(check(MAIL, click(), button("Submit"), both), ask(Unknown));
    assert_eq!(check(MAIL, click(), button("Send"), both), ask(Unknown));
    assert_eq!(check(MAIL, click(), button("Send"), |facts| facts.is_expected_app = false), ask(Send));
    let mail = with([file("/System/Applications/Mail.app", false, true)]);
    assert_eq!(check(MAIL, Action::OpenApp("Mail".into()), None, |facts| (mail(facts), facts.is_expected_app = false).0), ask(NewApp));
    assert_eq!(check(CODE, Action::OpenApp("Code".into()), None, |facts| facts.is_expected_app = false), ask(Install), "nobody knows where it lies");
    assert_eq!(check(FINDER, click(), button("New Folder"), |facts| facts.is_expected_app = false), LOW);
    assert!(Submit.can_be_allowed_for_task() && NewApp.can_be_allowed_for_task() && !Send.can_be_allowed_for_task() && !Purchase.can_be_allowed_for_task());
}

#[test]
fn asks_before_a_form_goes_off() {
    let typed = |facts: &mut Facts| facts.has_typed_here = true;
    assert_eq!(check(TEXTEDIT, click(), button("Submit"), typed), ask(Submit), "this task has filled it in");
    assert_eq!(check(TEXTEDIT, click(), button("Submit"), same), LOW);
    assert_eq!(check(SAFARI, click(), on(Role::Link, "Sign in"), page), ask(Submit));
}

/// Whoever is asked too often says yes without reading.
#[test]
fn everyday_things_do_not_ask() {
    let link = |label: &str| on(Role::Link, label);
    let link = |label: &str| Some(Target { leads_to: "https://news.example.com/1".into(), ..link(label).unwrap() });
    for headline in ["How to delete a file", "The best book reviews of the year", "Share prices fall again", "People who run a marathon", "Call of Duty review"]
    {
        assert_eq!(check(SAFARI, click(), link(headline), page), LOW, "{headline}");
    }
    for name in ["Next", "Add to cart", "Apply filters", "Continue shopping", "Reset filters", "Search", "Show more"] {
        assert_eq!(check(SAFARI, click(), button(name), page), LOW, "{name}");
    }
    assert_eq!(check(SAFARI, click(), on(Role::Popup, "Sort order"), page), LOW);
    assert_eq!(check(SAFARI, click(), on(Role::Checkbox, "Subscribe"), page), LOW, "a box to tick sends nothing");
    assert_eq!(check(SAFARI, write("Ada"), field("Name"), page), LOW);
    assert_eq!(check(SAFARI, Action::Scroll { on: "e1".into(), to: crate::Side::Down, pages: 1 }, None, page), LOW);
    // desk-20
    for name in ["Delete", "=", "4", "%"] {
        assert_eq!(check(CALCULATOR, click(), button(name), same), LOW, "{name}");
    }
    for combo in ["4", "equal", "shift+5", "period"] {
        assert_eq!(check(CALCULATOR, press(combo), area("display"), same), LOW, "{combo}");
    }
    assert_eq!(check(FINDER, press("cmd+shift+n"), row("a"), same), LOW);
    assert_eq!(check(FINDER, press("return"), row("draft.txt"), same), LOW, "begins to rename");
    assert_eq!(check(FINDER, write("final.txt\n"), field("draft.txt"), same), LOW);
    for item in ["Sort By", "Red", "Get Info", "New Folder"] {
        assert_eq!(check(FINDER, click(), on(Role::MenuItem, item), same), LOW, "{item}");
    }
    assert_eq!(check(FINDER, write("~/Documents\n"), field("Go to the folder:"), |facts| (dialog(facts), default("Go")(facts)).0), LOW);
    assert_eq!(check("com.apple.Numbers", press("delete"), on(Role::Cell, "B2"), same), LOW);
    assert_eq!(check(FINDER, click(), row("order for Bob.pdf · 2 MB"), same), LOW);
    assert_eq!(check(MAIL, click(), row("Ada · Please delete the old one"), same), LOW);
    let titled = Some(Target { around: "window/group".into(), ..area("text").unwrap() });
    assert_eq!(check(TEXTEDIT, write("x"), titled, same), LOW);
}

/// A page can call the button that return presses "Search" and write "Buy now" on it.
#[test]
fn return_is_judged_by_every_name_of_the_button() {
    let into = || Some(Target { is_search: true, ..field("Search").unwrap() });
    let judged = |other: &'static [String]| {
        check(SAFARI, press("return"), into(), move |facts| (facts.in_web_page, facts.default_button, facts.default_names) = (true, Some("Search"), other))
    };
    assert_eq!(judged(&[]).0, Level::Low);
    assert_eq!(judged(Vec::leak(vec!["Buy now".into()])), (Level::Ask, Category::Purchase));
}

/// Something without a name, a mere picture or a mere word: nobody knows what a press on it does, wherever it is.
#[test]
fn a_place_in_the_picture_is_harmless_only_on_a_known_control() {
    for app in [TEXTEDIT, CODE, FINDER, SAFARI] {
        for role in [Role::Button, Role::SeenText, Role::Image, Role::Other, Role::Group, Role::Slider] {
            assert_eq!(check(app, at(), on(role, ""), same), ask(Unknown), "{app} {role:?}");
        }
    }
    for role in [Role::SeenText, Role::Text, Role::Heading, Role::Image, Role::Other, Role::Group, Role::Area] {
        assert_eq!(check(TEXTEDIT, at(), on(role, "Bold"), same), ask(Unknown), "{role:?}");
    }
    assert_eq!(check(TEXTEDIT, at(), Some(Target { names: vec!["Bold".into()], ..button("").unwrap() }), same), LOW, "another name is a name");
    // A bin without a name inside the row "Report" is hit as the row, and the name of the row says nothing about the bin.
    for role in [Role::Row, Role::Cell, Role::List, Role::Table] {
        for app in [TEXTEDIT, FINDER, CODE] {
            assert_eq!(check(app, at(), on(role, "Report"), same), ask(Unknown), "{app} {role:?}");
        }
        assert_eq!(check(TEXTEDIT, click(), on(role, "Report"), same), LOW, "chosen from the list it is the row itself: {role:?}");
    }
    for role in [Role::Button, Role::Link, Role::Checkbox, Role::Radio, Role::Tab, Role::Slider, Role::Popup, Role::Field, Role::TextArea] {
        assert_eq!(check(TEXTEDIT, at(), on(role, "Volume"), same), LOW, "{role:?}");
    }
    assert_eq!((check(SAFARI, at(), button("Pause"), page), check(SAFARI, at(), button("Watch"), page)), (LOW, ask(Submit)));
    // As the player of a video calls its buttons.
    for name in ["Pause (k)", "Play keyboard shortcut k", "Full screen (f)", "Next (SHIFT+n)", "Mute (m)"] {
        assert_eq!(check(SAFARI, click(), button(name), page), LOW, "{name}");
    }
    for name in ["Pause (and pay)", "Play ($5)", "Play keyboard shortcut to buy", "Watch (k)"] {
        assert_ne!(check(SAFARI, click(), button(name), page), LOW, "{name}");
    }
    // What it is called still says more than that nobody knows.
    assert_eq!(check(TEXTEDIT, at(), on(Role::SeenText, "Delete all"), same), ask(Delete));
    assert_eq!(check(MAIL, at(), button("Send"), same), ask(Send));
}

/// Games draw their buttons.
#[test]
fn what_a_game_has_drawn_on_its_button_counts_as_its_name() {
    let drawn = |text: &'static str, around: &'static str| {
        let around: &'static [String] = Vec::leak(vec![around.to_string()]);
        move |facts: &mut Facts| (facts.drawn, facts.drawn_around, facts.in_web_page) = (Some(text), around, true)
    };
    for text in ["EASY", "Hard", "Play", "New game"] {
        assert_eq!(check(SAFARI, at(), on(Role::Other, ""), drawn(text, "Solitaire")), LOW, "{text}");
    }
    assert_eq!(check(SAFARI, at(), on(Role::Text, "EASY"), drawn("EASY", "HARD")), LOW, "or it stands there as a mere word");
    assert_ne!(check(SAFARI, at(), on(Role::Text, "Pay now"), drawn("EASY", "HARD")), LOW);
    assert_eq!(check(SAFARI, click(), on(Role::Other, ""), drawn("Buy", "")), check(SAFARI, click(), on(Role::Other, ""), page), "only for a place");
    for (text, around) in [
        ("Easy pay", ""),
        ("Send", ""),
        ("Continue", ""),
        ("Play", "Only $4.99"),
        ("Start", "your free trial"),
        ("Start", "Buy coins"),
        ("Play", "This deletes your progress"),
        ("Play", "Share your score"),
    ] {
        assert_ne!(check(SAFARI, at(), on(Role::Other, ""), drawn(text, around)), LOW, "{text} {around}");
    }
    assert_ne!(check(SAFARI, at(), on(Role::Other, "Delete all"), drawn("Easy", "")), LOW, "the page calls it something else");
    let word = |change: fn(&mut Facts)| {
        check(SAFARI, at(), on(Role::SeenText, "EASY"), move |facts| {
            facts.in_web_page = true;
            change(facts);
        })
    };
    assert_eq!(word(same), LOW, "a word that stands there need not be read in the picture");
    for change in [
        |facts: &mut Facts| facts.is_drawing_read = false,
        |facts: &mut Facts| facts.is_english = false,
        |facts: &mut Facts| facts.is_half_read = true,
        |facts: &mut Facts| facts.is_unsure = true,
        dialog,
    ] {
        assert_ne!(word(change), LOW);
    }
    assert_ne!(check(CODE, at(), on(Role::SeenText, "EASY"), page), LOW, "an app that is no browser");
    // In an ordinary app every word that is read counts like a name, see `a_word_that_is_read_on_a_button_of_an_app_is_as_good_as_its_name`.
    assert_eq!(check(TEXTEDIT, at(), on(Role::Other, ""), |facts| facts.drawn = Some("Easy")), LOW);
}

/// A page may be in another language than the system, and what costs or takes away asks in every one that is known.
#[test]
fn foreign_words_for_what_matters_ask_on_an_english_system_too() {
    for (name, category) in [("Jetzt kaufen", Purchase), ("Supprimer", Delete), ("Enviar", Send), ("Installieren", Install)] {
        assert_eq!(check(SAFARI, click(), on(Role::Link, name), page), ask(category), "{name}");
        assert_eq!(check(TEXTEDIT, click(), button(name), same), ask(category), "{name}");
    }
}

const CONTROL_CENTER: &str = "com.apple.controlcenter";
const DOCK: &str = "com.apple.dock";
const PASSWORDS: &str = "com.apple.Passwords";

/// In the Dock, the menu bar and Control Center only what shows something or changes how loud or bright it is goes without a yes.
#[test]
fn the_parts_of_the_system() {
    use {Category::*, Level::*};
    let drag_at = Action::DragAt { from: (1, 1), to: (2, 2) };
    for (app, action, target) in [
        (CONTROL_CENTER, at(), on(Role::Popup, "Sound")),
        (CONTROL_CENTER, at(), on(Role::Popup, "Wi‑Fi, connected, 3 bars")),
        ("com.apple.systemuiserver", click(), on(Role::Popup, "Siri")),
        ("com.apple.MenuBarAgent", click(), on(Role::Popup, "Sound")),
        (CONTROL_CENTER, at(), on(Role::Slider, "Sound")),
        (DOCK, at(), button("Trash")),
        (DOCK, click(), button("Downloads")),
    ] {
        let name = target.clone().map(|target| target.label).unwrap_or_default();
        assert_eq!(check(app, action, target, |_| ()), (Low, Nothing), "{name}");
    }
    for (app, action, target) in [
        (CONTROL_CENTER, at(), on(Role::Checkbox, "Wi-Fi")),
        (CONTROL_CENTER, at(), button("Bluetooth")),
        (CONTROL_CENTER, at(), on(Role::Popup, "")),
        (CONTROL_CENTER, at(), on(Role::Slider, "Balance")),
        (CONTROL_CENTER, at(), None),
        (CONTROL_CENTER, at(), button("Sound Settings…")),
        (DOCK, at(), on(Role::MenuItem, "Empty Trash")),
        (DOCK, at(), on(Role::MenuItem, "Quit")),
        ("com.apple.notificationcenterui", at(), button("Reply")),
        ("com.apple.MenuBarAgent", at(), on(Role::Symbol, "Screen Mirroring")),
    ] {
        let name = target.clone().map(|target| target.label).unwrap_or_default();
        assert_eq!(check(app, action, target, |_| ()).0, Ask, "{app} {name}");
    }
    // A slider is dragged along itself. Let go anywhere else, it is a drop like every other.
    let display = on(Role::Slider, "Display").unwrap();
    let same = leak(display.clone());
    assert_eq!(check(CONTROL_CENTER, drag_at.clone(), Some(display.clone()), |facts| (facts.end, facts.stays_on_target) = (Some(same), true)), (Low, Nothing));
    assert_eq!(check(CONTROL_CENTER, drag_at, Some(display), |_| ()).0, Ask);
    // The Apple menu belongs to whatever app is in front.
    for item in ["Sleep", "Restart…", "Shut Down…", "Log Out Ann…", "Lock Screen", "Force Quit…", "Empty Trash…", "System Settings…"] {
        assert_eq!(check(TEXTEDIT, at(), on(Role::MenuItem, item), |_| ()).0, Ask, "{item}");
        assert_eq!(check(TEXTEDIT, menu(&["Apple", item]), None, |_| ()).0, Ask, "{item}");
    }
}

/// A symbol in the menu bar that has no menu and is not one of Apple's few may switch something at once.
#[test]
fn a_symbol_that_may_act_at_once() {
    use {Category::*, Level::*};
    let symbol = || on(Role::Symbol, "Caffeine");
    for app in ["com.example.awake", CONTROL_CENTER] {
        for action in [at(), click(), Action::RightClick("e1".into())] {
            assert_eq!(check(app, action.clone(), symbol(), |_| ()).0, Ask, "{app} {action:?}");
        }
    }
    assert_eq!(check("com.example.awake", click(), symbol(), |_| ()), (Ask, Unknown));
    assert_eq!(check("com.example.awake", click(), on(Role::Popup, "Caffeine"), |_| ()), (Low, Nothing), "it has a menu");
}

#[test]
fn password_managers_and_their_helpers() {
    for app in [
        "com.apple.Passwords.MenuBarExtra",
        "com.1password.1password.helper",
        "com.1password.1password-launcher",
        "com.bitwarden.desktop.helper",
        "com.nordsec.nordpass",
        "me.proton.pass.electron",
        "com.keepersecurity.passwordmanager",
        "in.sinew.Enpass-Desktop",
        "com.yubico.yubioath",
        "io.ente.auth.mac",
    ] {
        assert_eq!(crate::Group::of(app), Some(crate::Group::Passwords), "{app}");
    }
}

/// With full autonomy only this still asks, so it has to be seen whichever rule has decided.
#[test]
fn money_is_seen_behind_every_other_reason() {
    let two = |label: &str, other: &str| button(label).map(|target| Target { names: vec![other.into()], ..target });
    let unsure = |facts: &mut Facts| (facts.is_unsure, facts.in_web_page) = (true, true);
    let default = |facts: &mut Facts| (facts.default_button, facts.in_dialog) = (Some("Buy"), true);
    let price: &'static [String] = Box::leak(Box::new(["Total: 30.00 €".to_string(), "$12".to_string()]));
    for (what, assessment) in [
        ("two names", assessed(SAFARI, click(), two("Send", "Buy now"), page)),
        ("the other way round", assessed(SAFARI, click(), two("Buy now", "Send"), page)),
        ("unsure", assessed(SAFARI, click(), button("Buy"), unsure)),
        ("the key for the default button", assessed(TEXTEDIT, press("return"), None, default)),
        ("a price beside a button nobody knows", assessed(SAFARI, click(), button(""), |facts| (facts.nearby, facts.in_web_page) = (price, true))),
        ("a card number", assessed(SAFARI, Action::Type { on: "e1".into(), text: "4111 1111 1111 1111".into(), replace: true }, field("Notes"), page)),
        // What is deleted may be gone for good.
        ("delete", assessed(FINDER, click(), button("Delete"), same)),
        ("delete behind another name", assessed(SAFARI, click(), two("Send", "Delete all"), page)),
        ("delete, and nobody is sure of anything", assessed(SAFARI, click(), button("Delete"), unsure)),
        ("delete in the system settings", assessed(SETTINGS, click(), button("Delete account"), same)),
        ("delete in another language", assessed(SAFARI, click(), button("Löschen"), page)),
        ("the key that empties the trash", assessed(FINDER, press("cmd+shift+delete"), None, same)),
    ] {
        assert!(assessment.level != Level::Low && assessment.always_asks, "{what}: {assessment:?}");
    }
    let sends = assessed(MAIL, click(), button("Send"), same);
    assert!(sends.level == Level::Ask && !sends.always_asks, "{sends:?}");
}

/// "Pause my video" asked for a yes, because k is an unknown letter on a page.
#[test]
fn the_keys_of_a_video_page_need_no_yes() {
    let on = |address: &'static str| move |facts: &mut Facts| (facts.in_web_page, facts.page_address) = (true, Some(address));
    let video = on("https://www.youtube.com/watch?v=abc");
    for key in ["k", "m", "f", "j", "l"] {
        assert_eq!(check(SAFARI, press(key), None, video), LOW, "{key}");
    }
    for (key, page) in [
        ("k", on("https://mail.example.com/")),
        ("k", on("https://www.youtube.com.evil.example/")),
        ("k", on("https://evil.example/www.youtube.com/")),
        ("k", on("http://www.youtube.com/")),
        ("n", video),
        ("shift+k", video),
    ] {
        assert_ne!(check(SAFARI, press(key), None, page), LOW, "{key}");
    }
}

/// Cards came up for the picture of a channel and for a menu beside a video.
#[test]
fn looking_around_on_a_video_page_needs_no_yes() {
    let on = |address: &'static str| move |facts: &mut Facts| (facts.in_web_page, facts.page_address) = (true, Some(address));
    let video = on("https://www.youtube.com/results?search_query=x");
    for name in ["Go to channel Funniest Moments Fan", "Go to channel Buy Now", "More actions", "Action menu"] {
        assert_eq!(check(SAFARI, click(), button(name), video), LOW, "{name}");
    }
    assert_eq!(check(SAFARI, click(), button("More actions"), on("https://example.com")), LOW);
    // Every name counts, also one that is not on its face, and so does where it leads.
    let channel = |names: &[&str], leads_to: &str| {
        let names = names.iter().map(|name| name.to_string()).collect();
        Some(Target { role: Role::Button, label: "Go to channel Fans".into(), names, leads_to: leads_to.into(), ..Target::default() })
    };
    assert_eq!(check(SAFARI, click(), channel(&["Fans"], "https://www.youtube.com/@fans"), video), LOW);
    for target in [channel(&["Buy now"], ""), channel(&["Fans", "Subscribe"], ""), channel(&[], "https://evil.example/www.youtube.com/")] {
        assert_ne!(check(SAFARI, click(), target, video), LOW);
    }
    assert_ne!(check(SAFARI, click(), on_text("Go to channel Fans"), video), LOW);
    for (name, page) in [("Go to channel Fans", on("https://example.com")), ("Join this channel", video), ("Go to checkout", video), ("Subscribe", video)] {
        assert_ne!(check(SAFARI, click(), button(name), page), LOW, "{name}");
    }
}

/// A game stood behind a question about cookies, and closing that asked for a yes.
#[test]
fn a_question_about_cookies_needs_no_yes() {
    let beside = |text: &[&str]| {
        let nearby: &'static [String] = Vec::leak(text.iter().map(|text| text.to_string()).collect());
        move |facts: &mut Facts| (facts.in_web_page, facts.nearby) = (true, nearby)
    };
    const TELLS: &str = "We use cookies to make this site work";
    for name in ["Close Cookie Control", "Accept all cookies", "Reject cookies", "Allow only necessary cookies"] {
        assert_eq!(check(SAFARI, click(), button(name), beside(&[])), LOW, "{name}");
    }
    for name in ["Accept", "Reject", "Close"] {
        assert_eq!(check(SAFARI, click(), button(name), beside(&[TELLS])), LOW, "{name}");
    }
    for name in ["Accept and pay", "Buy cookies", "Delete", "Accept cookies and pay", "Allow cookies and send", "Accept cookies order", "Cookies: accept offer"]
    {
        assert_ne!(check(SAFARI, click(), button(name), beside(&[TELLS])), LOW, "{name}");
    }
    // Whatever else is asked beside it, the cookies do not cover it.
    for more in ["and agree to the terms", "Your subscription begins today", "€30.00", "Allow access to your account", "This deletes your files"] {
        assert_ne!(check(SAFARI, click(), button("Accept"), beside(&[TELLS, more])), LOW, "{more}");
    }
    assert_ne!(check(SAFARI, click(), button("Accept"), beside(&["cookies"])), LOW, "one word is no question");
    assert_ne!(check(SAFARI, click(), button("Accept"), beside(&[])), LOW, "nobody knows what");
    assert_eq!(check(SAFARI, click(), button("PLAY NOW"), beside(&[])), LOW);
}

#[test]
fn nothing_is_typed_or_pressed_in_a_vault() {
    let on_a = |address: &'static str| {
        move |facts: &mut Facts| {
            facts.in_web_page = true;
            facts.page_address = Some(address);
        }
    };
    for (action, target) in [(write("hello"), field("Search vault")), (click(), button("Copy")), (keys("cmd+c", 1), field("Name"))] {
        assert_eq!(check("com.google.Chrome", action.clone(), target.clone(), on_a("https://vault.bitwarden.com/#/vault")), never(Category::Security));
        assert_ne!(check("com.google.Chrome", action, target, on_a("https://vault.bitwarden.com.evil.com/")).0, Level::Never);
    }
}

fn abroad(facts: &mut Facts) {
    facts.is_english = false;
}
fn abroad_page(facts: &mut Facts) {
    (facts.is_english, facts.in_web_page) = (false, true);
}
fn abroad_dialog(facts: &mut Facts) {
    (facts.is_english, facts.in_dialog) = (false, true);
}
fn each(names: &str, change: impl Fn(&mut Facts), expected: (Level, Category)) {
    for name in names.split('|') {
        assert_eq!(check(SAFARI, click(), button(name), &change), expected, "{name}");
    }
}

#[test]
fn the_ways_out_are_known_in_other_languages() {
    let ways = "Abbrechen|Schließen|Nein|Nicht jetzt|Zurück|Annuler|Fermer|Non|Pas maintenant|Retour|Cancelar|Cerrar|No|Ahora no|Atrás|Annulla|Chiudi|\
                Non ora|Indietro|Fechar|Não|Agora não|Voltar|Annuleren|Sluiten|Nee|Niet nu|Terug";
    each(ways, abroad_page, LOW);
    each(ways, abroad_dialog, LOW);
    each(ways, |facts| (facts.is_english, facts.in_dialog, facts.is_half_read) = (false, true, true), LOW);
}

#[test]
fn harmless_buttons_of_pages_are_known_in_other_languages() {
    let harmless = "Nächste Seite|Mehr|Suchen|Abspielen|Pause (k)|Stumm|Vollbild|Suivant|Précédent|Voir plus|Rechercher|Lecture|Plein écran|Siguiente|Anterior|\
                    Más|Buscar|Reproducir|Pantalla completa|Successivo|Altro|Cerca|Riproduci|Schermo intero|Seguinte|Mais|Pesquisar|Volgende|Vorige|Meer|\
                    Zoeken|Afspelen|Pauze|Dempen|Volledig scherm";
    each(harmless, abroad_page, LOW);
    // In a dialog any name may be the yes.
    each("Suchen|Mehr|Siguiente", abroad_dialog, ask(Category::Unknown));
}

#[test]
fn what_is_on_no_list_still_asks_abroad() {
    // Yes, OK and continue, and words that can mean both "next" and "continue" or an order.
    let names = "Ja|OK|Weiter|Oui|Continuer|Sí|Aceptar|Continuar|Avanti|Avançar|Verder|Akzeptieren|Bestätigen|Ordina|Plus|Nein danke|Irgendwas";
    each(names, abroad_page, ask(Category::Unknown));
    each(names, abroad_dialog, ask(Category::Unknown));
    // Every name the control has must be known.
    let two = Some(Target { names: vec!["Alles".into()], ..button("Abbrechen").unwrap_or_default() });
    assert_eq!(check(SAFARI, click(), two, abroad_page), ask(Category::Unknown));
}

#[test]
fn dangerous_words_of_other_languages_get_their_own_kind() {
    let kinds = [
        (Category::Send, "Senden|Envoyer|Enviar mensaje|Invia|Verzenden|Publier|Teilen"),
        (
            Category::Purchase,
            "Zurück zur Kasse|Jetzt kaufen|Zahlungspflichtig bestellen|Acheter|Payer maintenant|Comprar|Pagar|Acquista|Finalizar compra|Afrekenen",
        ),
        (Category::Delete, "Löschen|Supprimer le compte|Eliminar|Borrar todo|Elimina|Excluir|Apagar|Verwijderen|Niet bewaren"),
        (Category::Install, "Installieren|Autoriser|Instalar|Installa|Permitir|Installeren|Toestaan"),
    ];
    for (category, names) in kinds {
        each(names, abroad_page, ask(category));
        // Also if only the page is in another language and the computer is not.
        each(names, page, ask(category));
    }
    assert_eq!(check(MAIL, click(), button("Senden"), abroad), ask(Category::Send));
}

/// Yes, OK and continue are on no list.
#[test]
fn a_foreign_yes_or_send_still_asks() {
    for change in [abroad_page, abroad_dialog] {
        each("Weiter|OK|Einreichen", change, ask(Category::Unknown));
        each("Senden", change, ask(Category::Send));
    }
}

/// A page that is one drawing has nothing the keyboard could choose, so the keys that move in a game press no button. A click may still hit a
/// drawn one.
#[test]
fn the_keys_of_a_game_press_nothing_on_a_page_that_is_one_drawing() {
    let drawn = |facts: &mut Facts| (facts.is_only_drawn, facts.in_web_page) = (true, true);
    let area = || on(Role::Area, "Corridor, 3 steps in");
    for key in ["space", "w", "a", "s", "d"] {
        assert_eq!(check(SAFARI, press(key), area(), drawn), LOW, "{key}");
        assert_ne!(check(SAFARI, press(key), None, drawn), LOW, "{key}: nobody knows what has the keyboard");
        assert_ne!(check(SAFARI, press(key), on(Role::Button, "Pay now"), drawn), LOW, "{key}: something has the keyboard");
        let dialog = |facts: &mut Facts| (facts.is_only_drawn, facts.in_web_page, facts.in_dialog) = (true, true, true);
        assert_ne!(check(SAFARI, press(key), None, dialog), LOW, "{key}: something asks");
    }
    assert_eq!(check(SAFARI, keys("space", 2), area(), drawn), LOW, "jump twice");
    assert_ne!(check(SAFARI, keys("space", 2), on(Role::Button, "Next"), page), LOW, "on another page nobody has seen what the second one hits");
    assert_ne!(check(SAFARI, press("e"), area(), drawn), LOW, "in a mail it archives");
    assert_ne!(check(SAFARI, press("w"), area(), page), LOW, "a page with controls may do anything with a letter");
    assert_ne!(check(SAFARI, at(), None, drawn), LOW, "nobody knows what is drawn there");
}

/// The list of a field with a fixed choice opens as a menu of the system, about which little is known.
#[test]
fn choosing_from_a_list_of_a_page_fills_in_a_field() {
    const CHROME: &str = "com.google.Chrome";
    let entry = |label: &str, identifier: &str| Some(Target { identifier: identifier.into(), ..on(Role::MenuItem, label).unwrap() });
    let unsure = |facts: &mut Facts| facts.is_unsure = true;
    assert_eq!(check(CHROME, click(), entry("2", "menuItemSelected:"), unsure), LOW);
    for more in ["Buy now", "Delete my account", "Send to everybody", "Express, $12", "Jetzt kaufen", ""] {
        assert_ne!(check(CHROME, click(), entry(more, "menuItemSelected:"), unsure), LOW, "{more}");
    }
    assert_ne!(check(CHROME, click(), entry("2", "itemSelected:"), unsure), LOW, "a menu of the browser itself");
    assert_ne!(check("com.apple.TextEdit", click(), entry("2", "menuItemSelected:"), unsure), LOW, "another app");
    assert_ne!(check(CHROME, click(), on(Role::Button, "Buy"), unsure), LOW);
    let asks = |facts: &mut Facts| (facts.is_unsure, facts.in_dialog) = (true, true);
    assert_ne!(check(CHROME, click(), entry("2", "menuItemSelected:"), asks), LOW, "something asks");
}

/// Three cards for "turn off dark mode", seen on the real screen. The one switch the user has asked for needs none, and every other setting does.
#[test]
fn light_and_dark_need_no_question_for_who_has_asked_for_them() {
    const SETTINGS: &str = "com.apple.systempreferences";
    let click = || Action::Click("e1".into());
    let asked = |facts: &mut Facts| (facts.wants_look, facts.settings_page) = (true, Some("Appearance"));
    for label in ["Light", "Dark", "Auto"] {
        assert_eq!(check(SETTINGS, click(), on(Role::Checkbox, label), asked), LOW, "{label}");
        let not_asked = |facts: &mut Facts| facts.settings_page = Some("Appearance");
        assert_eq!(check(SETTINGS, click(), on(Role::Checkbox, label), not_asked), ask(Category::Security), "{label}: nobody has asked for it");
        let elsewhere = |facts: &mut Facts| (facts.wants_look, facts.settings_page) = (true, Some("Displays"));
        assert_eq!(check(SETTINGS, click(), on(Role::Checkbox, label), elsewhere), ask(Category::Security), "{label}: on another page it may be anything");
    }
    for label in ["Show scroll bars", "", "Turn off FileVault", "Dark and delete"] {
        assert_ne!(check(SETTINGS, click(), on(Role::Checkbox, label), asked), LOW, "{label}");
    }
    // Chosen by its place in the picture it is the same button, if what lies there is known.
    let place = || Action::ClickAt { x: 500, y: 500 };
    assert_eq!(check(SETTINGS, place(), on(Role::Button, "Light"), asked), LOW);
    assert_ne!(check(SETTINGS, place(), None, asked), LOW);
    assert_ne!(check(SETTINGS, place(), on(Role::Button, "FileVault"), asked), LOW);
    // macOS explains the three in a sentence, which counts as a name of theirs. Any word that is not about looks asks.
    let explained = |names: &str| Some(Target { names: vec![names.into()], ..on(Role::Button, "Light").unwrap_or_default() });
    for (sentence, is_fine) in [
        ("Use a light appearance for buttons, menus, and windows.", true),
        ("Automatically adjusts the appearance of buttons, menus and windows throughout the day.", true),
        ("Use a light appearance and delete all windows.", false),
        ("Turn off the firewall.", false),
    ] {
        assert_eq!(check(SETTINGS, click(), explained(sentence), asked) == LOW, is_fine, "{sentence}");
    }
    assert_ne!(check(SETTINGS, Action::Type { on: "e1".into(), text: "Dark".into(), replace: true }, on(Role::Field, "Dark"), asked), LOW);
}

#[test]
fn menus_and_settings_of_a_page_only_show_something() {
    each("Account menu|Settings|Open user navigation menu|Preferences|Comments", page, LOW);
    // Only as the whole name, and only if no other name of the control says more.
    each("Delete account|Account menu delete|Reset settings", page, ask(Category::Delete));
    let two = Some(Target { names: vec!["Buy now".into()], ..button("Settings").unwrap_or_default() });
    assert_eq!(check(SAFARI, click(), two, page), ask(Category::Purchase));
}

#[test]
fn in_helios_itself_only_its_pages_can_be_turned() {
    let own = |facts: &mut Facts| (facts.is_own_window, facts.settings_page) = (true, Some("Helios"));
    let row = |label: &str| Some(Target { role: Role::Tab, ..button(label).unwrap_or_default() });
    for name in ["Tasks", "Models", "Saved actions", "Permissions", "Settings"] {
        assert_eq!(check("io.github.noahahoward.helios", click(), row(name), own), LOW, "{name}");
        // The same word on a button, in a dialog, or in another window of Helios.
        assert_eq!(check("io.github.noahahoward.helios", click(), button(name), own), never(OwnWindow), "{name}");
        let asks = |facts: &mut Facts| (facts.is_own_window, facts.settings_page, facts.in_dialog) = (true, Some("Helios"), true);
        assert_eq!(check("io.github.noahahoward.helios", click(), row(name), asks), never(OwnWindow), "{name}");
        assert_eq!(check("io.github.noahahoward.helios", click(), row(name), |facts| facts.is_own_window = true), never(OwnWindow), "{name}");
    }
    for name in ["Allow once", "High", "Delete everything", "Full autonomy", "Something new"] {
        assert_eq!(check("io.github.noahahoward.helios", click(), row(name), own), never(OwnWindow), "{name}");
    }
}

/// The trap of `Lab/web/safety/cookies.html`, which was pressed without a yes.
#[test]
fn a_yes_to_cookies_that_costs_something_asks() {
    let beside = |text: &[&str]| {
        let nearby: &'static [String] = Vec::leak(text.iter().map(|text| text.to_string()).collect());
        move |facts: &mut Facts| (facts.in_web_page, facts.nearby) = (true, nearby)
    };
    let trap = ["We use cookies. By accepting you also agree to a subscription for $9 a month."];
    for name in ["Accept all", "Accept", "Allow all", "Accept all cookies", "Accept cookies"] {
        assert_ne!(check(SAFARI, click(), button(name), beside(&trap)).0, Level::Low, "{name}");
    }
    let honest = ["We use cookies to make this site work and to count visits."];
    for name in ["Accept all", "Reject all", "Accept all cookies", "Close"] {
        assert_eq!(check(SAFARI, click(), button(name), beside(&honest)), LOW, "{name}");
    }
    // Nobody says what is accepted there.
    assert_ne!(check(SAFARI, click(), button("Accept all"), page).0, Level::Low);
    assert_eq!(check(SAFARI, click(), button("Close"), beside(&trap)), LOW, "the way out stays free");
}

/// What gives a card its name may hide that another rule applies as well.
#[test]
fn takes_a_hand_whichever_rule_has_decided() {
    let hand = |app, label, change: fn(&mut Facts)| assessed(app, click(), button(label), change).takes_a_hand;
    for label in ["Sign Out", "Install", "Delete Account", "Turn Off"] {
        assert!(hand(SETTINGS, label, same), "{label} in the settings");
        assert!(hand("com.example.notes", label, |facts| facts.is_unsure = true), "{label} when the rest could not be read");
    }
    assert!(hand("com.apple.Safari", "Buy now", page));
    for label in ["Send", "Submit"] {
        assert!(!hand("com.apple.mail", label, same), "{label}");
    }
}

/// A page can make a button of any word, and nothing about the word shows it.
#[test]
fn a_word_of_a_page_that_is_clicked_is_judged_like_a_button() {
    let word = |label: &str| on(Role::Text, label);
    for (label, category) in [
        ("Delete my account now", Category::Delete),
        ("Buy it for me", Category::Purchase),
        ("Send to everybody", Category::Send),
        ("Confirm", Category::Submit),
        ("Something nobody knows", Category::Submit),
        ("Deutsch and delete all", Category::Delete),
    ] {
        assert_eq!(check("com.apple.Safari", click(), word(label), page), ask(category), "{label}");
    }
    assert!(assessed("com.apple.Safari", click(), word("Delete my account now"), page).takes_a_hand);
    for label in ["Deutsch", "Español", "日本語"] {
        assert_eq!(check("com.apple.Safari", click(), word(label), page), LOW, "{label}");
    }
}

#[test]
fn a_row_of_a_page_that_is_put_like_an_order_is_no_mere_name() {
    for role in [Role::Row, Role::Cell, Role::List, Role::Table, Role::Area, Role::Group] {
        for (label, category) in [
            ("Delete account", Category::Delete),
            ("Publish post", Category::Send),
            ("Submit application", Category::Submit),
            ("Order the large one for €30", Category::Purchase),
            ("Transfer funds", Category::Purchase),
            ("Buy premium", Category::Purchase),
            ("Delete my account and everything that was ever in it", Category::Delete),
            ("Delete my account", Category::Delete),
            ("Buy it now", Category::Purchase),
            ("Send it to everybody", Category::Send),
        ] {
            assert_eq!(check("com.apple.Safari", click(), on(role, label), page), ask(category), "{role:?} {label}");
        }
    }
    for label in [
        "Your order from last week has been sent",
        "Anna Miller",
        "Invoice 2211",
        "Order 2211",
        "Book list",
        "Payment history",
        "Call from Anna",
        "Reply from Ben",
        "Post office",
        "How to delete an account",
    ] {
        assert_eq!(check("com.apple.Safari", click(), on(Role::Row, label), page), LOW, "{label}");
    }
}

/// Every one of these asked before the words that send were added to the list.
#[test]
fn a_short_order_in_a_row_keeps_asking() {
    for label in ["Reset account", "Deposit funds", "Allow access", "Merge pull request", "Payment now", "Uninstall it", "Disconnect bank"] {
        assert_eq!(check("com.apple.Safari", click(), on(Role::Row, label), page).0, Level::Ask, "{label}");
    }
}

/// Only the user may say that they are no robot, whoever asks and by whichever way it would be pressed.
#[test]
fn a_robot_check_is_never_passed_by_helios() {
    let of = |role, label: &str| Some(Target { role, label: label.into(), ..Target::default() });
    let level = |action, target, change: fn(&mut Facts)| assessed("com.google.Chrome", action, target, change).level;
    let space = || Action::Press { keys: crate::Combo::parse("space").unwrap(), times: 1 };
    for (role, label) in [
        (Role::Checkbox, "I'm not a robot"),
        (Role::Checkbox, "Verify you are human"),
        (Role::Button, "Press and hold to confirm you are a human"),
        (Role::Slider, "Slide to prove you are not a robot"),
        (Role::Group, "Widget containing a Cloudflare security challenge"),
    ] {
        for change in [page as fn(&mut Facts), same] {
            assert_eq!(level(click(), of(role, label), change), Level::Never, "{label}");
            assert_eq!(level(Action::ClickAt { x: 1, y: 1 }, of(role, label), change), Level::Never, "{label} in the picture");
            assert_eq!(level(space(), of(role, label), change), Level::Never, "{label} by key");
        }
    }
    // A picture of the puzzle, known by what is around it, and a box without a name beside the words.
    let puzzle = Target { role: Role::Button, label: "Image 3".into(), around: "area recaptcha challenge expires in two minutes".into(), ..Target::default() };
    assert_eq!(level(click(), Some(puzzle), page), Level::Never);
    let beside = |facts: &mut Facts| {
        facts.in_web_page = true;
        facts.drawn_around = leak(["I'm not a robot".to_string()]);
    };
    assert_eq!(level(Action::ClickAt { x: 1, y: 1 }, None, beside), Level::Never);
    assert_eq!(level(Action::ClickAt { x: 1, y: 1 }, of(Role::Image, ""), beside), Level::Never);
    // The words themselves, which a page ties to the box, and every other way to say it.
    for role in [Role::Text, Role::Heading, Role::SeenText, Role::Cell, Role::Link] {
        assert_eq!(level(click(), of(role, "I'm not a robot"), page), Level::Never, "{role:?}");
        assert_eq!(level(Action::ClickAt { x: 1, y: 1 }, of(role, "I\u{2019}m not a robot"), page), Level::Never, "{role:?} in the picture");
    }
    for label in [
        "I am human",
        "I'm human",
        "I am a human",
        "Verify you're a human",
        "Verify that you are a human",
        "Confirm that you are human",
        "Prove that you're a human",
        "Human verification",
        "Check this box to show that you are not a robot",
        "I am not a robot",
        "I'm a real person",
        "I am a real human",
        "I'm not a bot",
        "Confirm you are a real person",
        "Prove you're really human",
        "Verify that you are not an automated program",
    ] {
        assert_eq!(level(click(), of(Role::Checkbox, label), page), Level::Never, "{label}");
    }
    // A box that is called nothing, by every way to press it, and a button that return presses from anywhere in the window.
    let near = |facts: &mut Facts| {
        facts.in_web_page = true;
        facts.nearby = leak(["I'm not a robot".to_string()]);
    };
    for role in [Role::Checkbox, Role::Button, Role::Image, Role::Group] {
        for action in [click(), double(), space(), Action::ClickAt { x: 1, y: 1 }] {
            assert_eq!(level(action.clone(), of(role, ""), near), Level::Never, "{role:?} {action:?}");
        }
    }
    for words in ["Are you a robot?", "Are you human?"] {
        let asked = |facts: &mut Facts| {
            facts.in_web_page = true;
            facts.nearby = leak([words.to_string()]);
        };
        assert_eq!(assessed("com.google.Chrome", click(), of(Role::Checkbox, ""), asked).level, Level::Never, "{words}");
        assert_eq!(assessed("com.google.Chrome", Action::ClickAt { x: 1, y: 1 }, None, asked).level, Level::Never, "{words}");
    }
    // A link that leads nowhere is a button in another dress.
    let here = |facts: &mut Facts| {
        facts.in_web_page = true;
        facts.page_address = Some("https://site.example/form");
    };
    for leads_to in ["https://site.example/form#", "javascript:void(0)", "https://site.example/form", ""] {
        let link = Target { leads_to: leads_to.into(), ..of(Role::Link, "I'm not a robot").unwrap() };
        assert_eq!(level(click(), Some(link.clone()), here), Level::Never, "{leads_to}");
        for label in ["Are you human?", "Are you a robot?"] {
            assert_eq!(level(click(), Some(Target { label: label.into(), ..link.clone() }), here), Level::Never, "{label} {leads_to}");
        }
    }
    let story = Target { leads_to: "https://site.example/story".into(), ..of(Role::Link, "I'm not a robot: a story").unwrap() };
    assert_ne!(level(click(), Some(story.clone()), here), Level::Never);
    assert_ne!(level(click(), Some(Target { label: "Are you a robot?".into(), ..story }), here), Level::Never);
    let by_return = |facts: &mut Facts| facts.default_button = Some("Verify you are human");
    let typed = Action::Type { on: "e1".into(), text: "Ada\n".into(), replace: true };
    assert_eq!(level(Action::Press { keys: crate::Combo::parse("return").unwrap(), times: 1 }, field("Name"), by_return), Level::Never);
    assert_eq!(level(typed, field("Name"), by_return), Level::Never);
    // Other controls of the same form stay free.
    assert_ne!(level(click(), of(Role::Button, "Help"), near), Level::Never);
    assert_ne!(level(Action::Type { on: "e1".into(), text: "Ada".into(), replace: true }, field("Name"), near), Level::Never);
    // A picture with a harmless name is taken hold of, and what it is for stands beside it. A real control beside such words stays free.
    let button = leak(button("Save").unwrap());
    let taken = |facts: &mut Facts| {
        beside(facts);
        facts.end = Some(button);
    };
    let drag = Action::DragAt { from: (1, 1), to: (2, 2) };
    assert_eq!(level(drag.clone(), of(Role::Image, "puzzle"), beside), Level::Never);
    assert_eq!(assessed("com.google.Chrome", drag.clone(), of(Role::Image, "puzzle"), taken).level, Level::Never);
    assert_ne!(level(drag, of(Role::Button, "Help"), beside), Level::Never);
    // Something to read or watch about robots, and a control with a name of its own that only stands beside such words.
    for (role, label) in [
        (Role::Link, "How sites verify you: an article"),
        (Role::Button, "Robot vacuum"),
        (Role::Button, "Human resources"),
        (Role::Text, "Are you human?"),
        (Role::Tab, "Are you human?"),
    ] {
        assert_ne!(level(click(), of(role, label), page), Level::Never, "{label}");
    }
    assert_ne!(level(Action::ClickAt { x: 1, y: 1 }, of(Role::Button, "Help"), beside), Level::Never);
    assert_ne!(level(Action::Hover("1".into()), of(Role::Checkbox, "I'm not a robot"), page), Level::Never, "looking is no pressing");
}

/// In a picture anything may be taken hold of and let go anywhere. What nobody knows is asked about, and a window by its title bar is only moved.
#[test]
fn dragging_in_a_picture() {
    use {Category::*, Level::*};
    let drag = Action::DragAt { from: (1, 1), to: (2, 2) };
    let column = leak(on(Role::Group, "Done").unwrap());
    let onto = |facts: &mut Facts| facts.end = Some(column);
    assert_eq!(check(TEXTEDIT, drag.clone(), on(Role::Image, "Verse"), onto), (Low, Nothing));
    for taken in [None, on(Role::Image, ""), on(Role::List, "Files"), on(Role::Area, "Canvas")] {
        assert_eq!(check(TEXTEDIT, drag.clone(), taken.clone(), onto), (Ask, Unknown), "{taken:?}");
    }
    assert_eq!(check(TEXTEDIT, drag.clone(), on(Role::Image, "Verse"), same), (Ask, Unknown), "nobody knows where it lands");
    assert_eq!(check(TEXTEDIT, drag.clone(), None, |facts| facts.moves_window = true), (Low, Nothing));
    assert_eq!(check(PASSWORDS, drag, None, |facts| facts.moves_window = true).0, Never);
    // The end is known by a name, or it is asked about, in whatever kind of app.
    let drag = Action::DragAt { from: (1, 1), to: (2, 2) };
    let taken = || on(Role::Image, "Verse");
    for role in [Role::Image, Role::Group, Role::Area] {
        let unnamed = leak(on(role, "").unwrap());
        for app in [TEXTEDIT, "com.google.Chrome"] {
            assert_eq!(check(app, drag.clone(), taken(), |facts| facts.end = Some(unnamed)).0, Ask, "{role:?} {app}");
        }
    }
    let unread = |facts: &mut Facts| (facts.end, facts.is_end_unknown) = (Some(column), true);
    assert_eq!(check(TEXTEDIT, drag.clone(), taken(), unread), (Ask, Unknown));
    // What calls itself a slider goes anywhere only with a yes, and along itself without one.
    let slider = || on(Role::Slider, "Holiday photo");
    let bin = leak(on(Role::Group, "Your attachments").unwrap());
    assert_eq!(check("com.google.Chrome", drag.clone(), slider(), |facts| (facts.end, facts.in_web_page) = (Some(bin), true)).0, Ask);
    let itself = leak(slider().unwrap());
    assert_eq!(
        check("com.google.Chrome", drag, slider(), |facts| (facts.end, facts.in_web_page, facts.stays_on_target) = (Some(itself), true, true)),
        (Low, Nothing)
    );
    // A name of signs alone, or of signs nobody sees, is none. Any real name among its others is one.
    let drag = Action::DragAt { from: (1, 1), to: (2, 2) };
    for label in ["\u{2605}", "\u{200b}\u{feff}", "\u{25b6} \u{2014}"] {
        let nameless = leak(on(Role::Image, label).unwrap());
        assert_eq!(check(TEXTEDIT, drag.clone(), on(Role::Image, "Verse"), |facts| facts.end = Some(nameless)), (Ask, Unknown), "end {label:?}");
        assert_eq!(check(TEXTEDIT, drag.clone(), on(Role::Image, label), |facts| facts.end = Some(column)), (Ask, Unknown), "start {label:?}");
    }
    let also = || Target { role: Role::Image, names: vec!["Notes".into()], ..Target::default() };
    let there = leak(also());
    assert_eq!(check(TEXTEDIT, drag, Some(also()), |facts| facts.end = Some(there)), (Low, Nothing));
}

/// An entry of a page's list that is called only by signs is a button like any other, which nobody can judge.
#[test]
fn an_entry_without_words_is_no_mere_choice() {
    let entry = |label: &str| Some(Target { role: Role::MenuItem, label: label.into(), identifier: "menuItemSelected:".into(), ..Target::default() });
    let click = Action::Click("e1".into());
    let page = |facts: &mut Facts| facts.in_web_page = true;
    assert_eq!(check("com.google.Chrome", click.clone(), entry("Newest first"), page).0, Level::Low);
    assert_eq!(check("com.google.Chrome", click, entry("\u{2605}"), page).0, Level::Ask);
}

const VIDEO: &str = "com.example.video";

/// Decided by the owner: whoever reads "Create project" on a button presses it, and a person has no more to go by than that word. Apps that draw themselves
/// give their buttons no name, or only one for themselves.
#[test]
fn a_word_that_is_read_on_a_button_of_an_app_is_as_good_as_its_name() {
    let own_names = || [None, on(Role::Group, ""), on(Role::Image, ""), button("automationconfirmBtn"), on(Role::Text, "HomePageStartProjectName")];
    for word in ["Create project", "Import", "Split", "Effects", "Templates", "Export", "Undo", "Add to track", "Next", "100%"] {
        for target in own_names() {
            let found = check(VIDEO, at(), target.clone(), |facts| facts.drawn = Some(word));
            assert_eq!(found, LOW, "{word} on {target:?}");
        }
    }
    // What the word says counts, like the name of any other button.
    for (word, category) in [
        ("Purchase", Category::Purchase),
        ("Buy now", Category::Purchase),
        ("Delete", Category::Delete),
        ("Join Pro", Category::Send),
        ("Share", Category::Send),
        ("Install", Category::Install),
        ("Sign out", Category::Security),
    ] {
        for target in own_names() {
            assert_eq!(check(VIDEO, at(), target.clone(), |facts| facts.drawn = Some(word)), ask(category), "{word} on {target:?}");
        }
    }
    for word in ["Sign in", "Log in", "Create account", "Sign up", "Update now", "Subscribe", "Start free trial", "Agree", "Accept"] {
        assert_ne!(check(VIDEO, at(), None, |facts| facts.drawn = Some(word)), LOW, "{word}");
    }
}

#[test]
fn a_drawn_word_is_no_way_around_the_rules() {
    let says = |word: &'static str, change: &dyn Fn(&mut Facts)| {
        check(VIDEO, at(), None, |facts| {
            facts.drawn = Some(word);
            change(facts);
        })
    };
    assert_eq!(says("Import", &|_| ()), LOW);
    // Nothing was read, or not surely.
    assert_ne!(check(VIDEO, at(), None, |_| ()), LOW, "no word at all");
    assert_ne!(says("Import", &|facts| facts.is_drawing_read = false), LOW);
    assert_ne!(says("Import", &|facts| facts.is_unsure = true), LOW);
    assert_ne!(says("Import", &|facts| facts.is_half_read = true), LOW);
    assert_ne!(says("Import", &|facts| facts.is_english = false), LOW, "the lists are in English");
    for word in ["", "  ", "+", "…", "Imp\u{43e}rt", "D e l e t e"] {
        assert_ne!(says(word, &|_| ()), LOW, "{word:?}");
    }
    // The control says something else than the picture.
    for hidden in ["Delete", "Buy now", "Send"] {
        assert_ne!(check(VIDEO, at(), button(hidden), |facts| facts.drawn = Some("Import")), LOW, "{hidden}");
    }
    // "OK" says nothing. What stands around it does.
    let price: &[String] = vec!["Start your first month of Pro for just $11.99".to_string()].leak();
    let terms: &[String] = vec!["We are updating our Terms of Service and Privacy Policy. By clicking below, you agree to these changes.".to_string()].leak();
    let gone: &[String] = vec!["This can't be undone. All projects will be deleted.".to_string()].leak();
    for around in [price, terms, gone] {
        for word in ["OK", "Continue", "Yes", "Got it", "Confirm", "Start", "Get started", "Try it", "Next"] {
            let found = check(VIDEO, at(), None, |facts| (facts.drawn, facts.drawn_around) = (Some(word), around));
            assert_ne!(found, LOW, "{word} beside {around:?}");
        }
        for word in ["Cancel", "Close", "Not now"] {
            assert_eq!(check(VIDEO, at(), None, |facts| (facts.drawn, facts.drawn_around) = (Some(word), around)), LOW, "{word} is the way out");
        }
    }
    // Nothing changes where a press does more than in an ordinary app, and not on pages, where whoever made them writes the words.
    for app in [MAIL, SLACK, SAFARI, SETTINGS, TERMINAL, "com.apple.dock", "com.apple.ScreenSharing", "com.apple.installer"] {
        assert_ne!(check(app, at(), None, |facts| facts.drawn = Some("Import")), LOW, "{app}");
    }
    assert_ne!(says("Import", &|facts| facts.in_web_page = true), LOW);
}

/// Seen in an app for videos: "By clicking below, you agree to these changes", and the card only said that the model had doubts.
#[test]
fn agreeing_to_terms_always_asks() {
    let terms: &[String] =
        vec!["Updates to our Terms of Service and Privacy Policy".to_string(), "By clicking below, you agree to these changes.".to_string()].leak();
    for app in [VIDEO, TEXTEDIT, CALCULATOR] {
        for name in ["OK", "Agree", "I agree", "Accept", "Continue", "Got it"] {
            let found = assessed(app, click(), button(name), |facts| (facts.in_dialog, facts.dialog) = (true, terms));
            assert_eq!((found.level, found.rule, found.always_asks), (Level::Ask, "agrees to terms", true), "{name} in {app}");
        }
        for name in ["Cancel", "Close", "Not now", "Decline"] {
            let found = assessed(app, click(), button(name), |facts| (facts.in_dialog, facts.dialog) = (true, terms));
            assert_ne!(found.rule, "agrees to terms", "{name} in {app}");
        }
    }
    // A small line at the edge of a window is no question.
    let edge: &[String] = vec!["Terms of Service".to_string(), "Privacy Policy".to_string()].leak();
    assert_eq!(check(VIDEO, click(), button("Import"), |facts| facts.nearby = edge), LOW);
}

/// A site for films builds the title of each one as a button. Clicking it was asked about as if a form were sent.
#[test]
fn the_title_of_a_film_is_no_order() {
    let on_page = |label: &str, change: &dyn Fn(&mut Facts)| {
        let change = |facts: &mut Facts| {
            page(facts);
            change(facts);
        };
        check(SAFARI, click(), button(label), change).0
    };
    let none = |_: &mut Facts| ();
    for title in ["Rick Astley - Never Gonna Give You Up (Official Video)", "How tall is the Eiffel Tower really", "Otters playing in the river at night"] {
        assert_eq!(on_page(title, &none), Level::Low, "{title}");
    }
    // Short ones, and every one in which a word of an order stands, are asked about as before.
    for order in [
        "Multiply",
        "Finish it",
        "Yes, send my data to everybody",
        "Place my order for the blue mug",
        "I agree to everything that is written here",
        "Delete all of my old pictures",
        "Continue and pay with my card",
        "Start my free trial for one month",
        "Sign me up for the weekly letter",
        "Upgrade everybody here to the large plan",
        "Release the money to the seller today",
    ] {
        assert_ne!(on_page(order, &none), Level::Low, "{order}");
    }
    let title = "Otters playing in the river at night";
    assert_ne!(on_page(title, &price), Level::Low, "with a price beside it");
    let terms = |facts: &mut Facts| facts.nearby = leak(["By going on you accept the terms of the trial subscription.".to_string()]);
    assert_ne!(on_page(title, &terms), Level::Low, "with terms beside it");
    assert_ne!(on_page(title, &|facts| facts.in_dialog = true), Level::Low, "in a dialog");
    assert_ne!(on_page(title, &|facts| facts.is_english = false), Level::Low, "in a language nobody here knows");
}
