//! The actions on the screen, and the form in which a model writes them. Like the tools of `helios-agent`, they stand in
//! `{"say":…,"do":…}`, and the engine lets the model write nothing else: only controls that are on the screen right now can be
//! named at all.
use crate::Combo;
use helios_core::{ErrorCode, Json, Problem, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Up,
    Down,
    Left,
    Right,
}
const SIDES: [(&str, Side); 4] = [("up", Side::Up), ("down", Side::Down), ("left", Side::Left), ("right", Side::Right)];

/// Whether all of it stands on the keys of a calculator. Anything else could be a shortcut of the app.
pub fn is_keypad(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|sign| sign.is_ascii_digit() || "+-*/=.,%()".contains(sign))
}

/// Controls go by their number on the present screen, `e12`. Places run from 0 to 1000 across and down the picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Click(String),
    DoubleClick(String),
    RightClick(String),
    Type {
        on: String,
        text: String,
        replace: bool,
    },
    Press {
        keys: Combo,
        times: u8,
    },
    /// Digits and the signs of a sum, typed into an app that has no field for text, such as a calculator. It takes them as keys.
    Keypad(String),
    Scroll {
        on: String,
        to: Side,
        pages: u8,
    },
    Drag {
        from: String,
        to: String,
    },
    Hover(String),
    Menu(Vec<String>),
    OpenApp(String),
    OpenPath(String),
    Look(String),
    Wait {
        seconds: u8,
        text: String,
    },
    ClickAt {
        x: u16,
        y: u16,
    },
    /// What is meant in the picture, in words. Whoever carries it out finds the place first and makes `ClickAt` of it.
    ClickSeen(String),
    /// The same, and then again wherever it comes up, for so many seconds.
    KeepClicking {
        what: String,
        seconds: u8,
    },
    DragAt {
        from: (u16, u16),
        to: (u16, u16),
    },
    /// The same, both ends in words, see `ClickSeen`.
    DragSeen {
        what: String,
        to: String,
    },
}

/// An action, and what should be on the screen afterwards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub action: Action,
    pub expect: String,
}

/// What can be chosen from right now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Choices {
    pub pressable: Vec<String>,
    pub editable: Vec<String>,
    pub scrollable: Vec<String>,
    /// Everything that is listed.
    pub any: Vec<String>,
    pub has_menu: bool,
    pub can_look: bool,
    /// The model has the picture that belongs to this list.
    pub can_point: bool,
    /// Another model finds places, so this one says in words what it means.
    pub names_places: bool,
    /// And it may drag from one place in it to another.
    pub can_drag_at: bool,
    /// The user has named a path. Otherwise a model only makes one up.
    pub can_open_path: bool,
    /// The user only wants to be shown something. Nothing that presses, types or moves the pointer is there to choose.
    pub only_looks: bool,
}

/// Its word, its fields with the names of their rules, and its line in the instructions.
type Row = (&'static str, &'static [(&'static str, &'static str)], &'static str);

const CLICK: Row = (
    "click",
    &[("label", "name-60"), ("on", "press-id")],
    "click (label, on) presses a button, link, tab, row, checkbox or menu item. label: the words in quotes behind its id",
);
const DOUBLE: Row = ("double_click", &[("label", "name-60"), ("on", "press-id")], "double_click (label, on) opens an item");
const RIGHT: Row = ("right_click", &[("label", "name-60"), ("on", "press-id")], "right_click (label, on) opens the context menu of an item");
const TYPE: Row =
    ("type", &[("on", "edit-id"), ("text", "text-1900"), ("replace", "flag")], "type (on, text, replace) writes into a field. replace true empties it first");
// The examples must be harmless: a small model copies them, and then saves what nobody asked it to save.
const PRESS: Row = ("press", &[("keys", "keys"), ("times", "to-20")], "press (keys, times) presses a key or shortcut such as \"return\", \"cmd+f\", \"down\"");
const SCROLL: Row =
    ("scroll", &[("on", "scroll-id"), ("to", "side"), ("pages", "to-5")], "scroll (on, to, pages) scrolls a list or area up, down, left or right");
const DRAG: Row = ("drag", &[("from", "any-id"), ("to", "any-id")], "drag (from, to) drags one item onto another");
const HOVER: Row = ("hover", &[("on", "any-id")], "hover (on) moves the pointer over an item");
const MENU: Row = ("menu", &[("path", "path")], "menu (path) chooses from the menu bar, for example [\"View\",\"Zoom In\"]");
const OPEN_PATH: Row = ("open_path", &[("path", "text-400")], "open_path (path) opens a file or folder");
const LOOK: Row = (
    "look",
    &[("at", "look-id")],
    "look (at) \"screen\" lists the Dock and the menu bar symbols with their ids; \"window\" shows the window closer for one turn",
);
const WAIT: Row = ("wait", &[("seconds", "to-30"), ("for", "text-60")], "wait (seconds, for) waits until this text appears");
const CLICK_AT: Row = (
    "click_at",
    &[("x", "to-1000"), ("y", "to-1000")],
    "click_at (x, y) clicks a place in the picture. x runs from 0 at its left edge to 1000 at its right edge, y from 0 at the top to 1000 at the bottom",
);
const CLICK_SEEN: Row = (
    "click_at",
    &[("what", "name-100")],
    "click_at (what) clicks something in the picture that is not in the list. what: what it is, how it looks and where, as in \"round plus button at the top left\"",
);
const KEEP_CLICKING: Row = (
    "keep_clicking",
    &[("what", "name-100"), ("seconds", "to-30")],
    "keep_clicking (what, seconds) clicks something in the picture again and again, wherever it comes up, much faster than you could. Only for that, as in a game of reaction",
);
const DRAG_AT: Row = (
    "drag_at",
    &[("x", "to-1000"), ("y", "to-1000"), ("x2", "to-1000"), ("y2", "to-1000")],
    "drag_at (x, y, x2, y2) takes hold at a place in the picture and lets go at another, where drag cannot say it: moves a thing or a window by its title bar, \
sets a slider, selects with a frame",
);
const DRAG_SEEN: Row = (
    "drag_at",
    &[("what", "name-100"), ("to", "name-100")],
    "drag_at (what, to) takes hold of something in the picture and lets go somewhere else in it, where drag cannot say it: moves a thing or a window by its title \
bar, sets a slider, selects with a frame. what: what to take, how it looks and where. to: where to let go, such as \"the empty space right of bar 5\"",
);

const RULES: [(&str, &str); 14] = [
    ("flag", "\"true\" | \"false\""),
    ("name-60", "\"\\\"\" char{1,60} \"\\\"\""),
    ("name-100", "\"\\\"\" char{3,100} \"\\\"\""),
    ("text-60", "\"\\\"\" char{0,60} \"\\\"\""),
    ("text-400", "\"\\\"\" char{1,400} \"\\\"\""),
    ("text-1900", "\"\\\"\" char{0,1900} \"\\\"\""),
    ("keys", "\"\\\"\" ([a-z]{1,8} \"+\"){0,4} [a-z0-9]{1,13} \"\\\"\""),
    ("to-5", "[1-5]"),
    ("to-20", "[1-9] | \"1\" [0-9] | \"20\""),
    ("to-30", "[1-9] | [1-2] [0-9] | \"30\""),
    ("to-1000", "\"0\" | [1-9] [0-9]{0,2} | \"1000\""),
    ("side", "\"\\\"up\\\"\" | \"\\\"down\\\"\" | \"\\\"left\\\"\" | \"\\\"right\\\"\""),
    ("path-part", "\"\\\"\" char{1,60} \"\\\"\""),
    ("path", "\"[\" path-part (\",\" path-part){0,4} \"]\""),
];

/// What one field may hold, as a schema, by the name of its rule in the grammar.
fn value(rule: &str) -> String {
    let text = |least: u32, most: u32| format!(r#"{{"type":"string","minLength":{least},"maxLength":{most}}}"#);
    let number = |least: u32, most: u32| format!(r#"{{"type":"integer","minimum":{least},"maximum":{most}}}"#);
    let one_of = |words: &[&str]| {
        let words: Vec<_> = words.iter().map(|word| Json::text(*word).to_string()).collect();
        format!(r#"{{"type":"string","enum":[{}]}}"#, words.join(","))
    };
    match rule {
        "flag" => r#"{"type":"boolean"}"#.into(),
        "name-60" => text(1, 60),
        "name-100" => text(3, 100),
        "text-60" => text(0, 60),
        "text-400" => text(1, 400),
        "text-1900" => text(0, 1900),
        "keys" => r#"{"type":"string","pattern":"^([a-z]{1,8}\\+){0,4}[a-z0-9]{1,13}$"}"#.into(),
        "to-5" => number(1, 5),
        "to-20" => number(1, 20),
        "to-30" => number(1, 30),
        "to-1000" => number(0, 1000),
        "side" => one_of(&SIDES.map(|(name, _)| name)),
        "path" => format!(r#"{{"type":"array","minItems":1,"maxItems":5,"items":{}}}"#, text(1, 60)),
        "look-id" => one_of(&["window", "screen"]),
        // The lists of controls stand once in `$defs`.
        list => format!(r##"{{"$ref":"#/$defs/{list}"}}"##),
    }
}

const THEN: [&str; 5] = ["click", "type", "press", "scroll", "menu"];
const MOST_THEN: usize = 3;

impl Choices {
    fn rows(&self) -> Vec<Row> {
        let (presses, edits, scrolls, many) = (!self.pressable.is_empty(), !self.editable.is_empty(), !self.scrollable.is_empty(), self.any.len() > 1);
        let offered = [
            (presses, CLICK),
            (presses, DOUBLE),
            (presses, RIGHT),
            (edits, TYPE),
            (true, PRESS),
            (scrolls, SCROLL),
            (many, DRAG),
            (!self.any.is_empty(), HOVER),
            (self.has_menu, MENU),
            (self.can_open_path, OPEN_PATH),
            (self.can_look, LOOK),
            (true, WAIT),
            (self.can_point, if self.names_places { CLICK_SEEN } else { CLICK_AT }),
            (self.can_point && self.names_places, KEEP_CLICKING),
            (self.can_drag_at, if self.names_places { DRAG_SEEN } else { DRAG_AT }),
        ];
        let changes_nothing = |row: &Row| !self.only_looks || [SCROLL.0, LOOK.0, WAIT.0].contains(&row.0);
        offered.into_iter().filter(|(is_offered, row)| *is_offered && changes_nothing(row)).map(|(_, row)| row).collect()
    }

    /// One line for each, for the instructions.
    pub fn lines(&self) -> Vec<&'static str> {
        self.rows().into_iter().map(|(.., line)| line).collect()
    }

    /// What may follow `"do":` in the language of the engine: one alternative for each action, each with `expect` at its end.
    /// The rule `char` is the caller's.
    pub fn alternatives(&self) -> Vec<String> {
        let field = |(name, rule): &(&str, &str)| format!("\",\\\"{name}\\\":\" {rule}");
        let row = |(word, fields, _): Row| {
            let fields: Vec<_> = fields.iter().chain(&[("expect", "text-60")]).map(field).collect();
            format!("\"\\\"{word}\\\"\" {}", fields.join(" "))
        };
        self.rows().into_iter().map(row).collect()
    }

    /// What may stand after an action: up to three more that the model knows already, such as the other fields of a form. Only such as need no
    /// new look and no picture.
    pub fn then_rules(&self) -> String {
        let field = |(name, rule): &(&str, &str)| format!("\",\\\"{name}\\\":\" {rule}");
        let row = |(word, fields, _): Row| {
            let fields: Vec<_> = fields.iter().chain(&[("expect", "text-60")]).map(field).collect();
            format!("\"\\\"{word}\\\"\" {}", fields.join(" "))
        };
        let known = self.rows().into_iter().filter(|(word, ..)| THEN.contains(word)).map(row).collect::<Vec<_>>().join(" | ");
        if known.is_empty() {
            return "then ::= \"\"\n".into();
        }
        format!("then ::= (\",\\\"then\\\":[\" next (\",\" next){{0,2}} \"]\")?\nnext ::= \"{{\\\"do\\\":\" ({known}) \"}}\"\n")
    }
    /// The further actions of a reply, each as it was written. They are read one by one, for the window as it is then.
    pub fn then(reply: &Json) -> &[Json] {
        // What a drag has done has to be seen first. Whatever was planned to follow it may undo it.
        let is_drag = reply.get("do").and_then(Json::as_str).is_some_and(|word| [DRAG.0, DRAG_AT.0, KEEP_CLICKING.0].contains(&word));
        let more = reply.get("then").and_then(Json::as_list).filter(|_| !is_drag).unwrap_or_default();
        &more[..more.len().min(MOST_THEN)]
    }
    /// Whether this one may be among them.
    pub fn may_follow(next: &Json) -> bool {
        next.get("do").and_then(Json::as_str).is_some_and(|word| THEN.contains(&word)) && next.get("then").is_none()
    }

    /// The rules the alternatives use.
    pub fn rules(&self) -> String {
        let ids = |ids: &mut dyn Iterator<Item = &str>| ids.map(|id| format!("\"\\\"{id}\\\"\"")).collect::<Vec<_>>().join(" | ");
        let mut rules = String::new();
        for (name, list) in [("press-id", &self.pressable), ("edit-id", &self.editable), ("scroll-id", &self.scrollable), ("any-id", &self.any)] {
            if !list.is_empty() {
                rules += &format!("{name} ::= {}\n", ids(&mut list.iter().map(String::as_str)));
            }
        }
        if self.can_look {
            rules += &format!("look-id ::= {}\n", ids(&mut ["window", "screen"].into_iter()));
        }
        for (name, rule) in RULES {
            rules += &format!("{name} ::= {rule}\n");
        }
        rules
    }

    /// The same actions as JSON schemas, for a server that takes no grammar: one whole reply for each, and nothing that is not
    /// its own may stand in it. With them what they point to, as the members of `$defs`: the lists of the controls and the form of
    /// a further action, which would otherwise stand there a dozen times and be read again with every step.
    pub fn schemas(&self) -> (Vec<String>, String) {
        let object = |word: &str, fields: &[(&str, &str)], say: bool, then: &str| {
            let fields = fields.iter().chain(&[("expect", "text-60")]);
            let say = say.then_some(("say", r#"{"type":"string","maxLength":200}"#.to_string()));
            let what = ("do", format!(r#"{{"type":"string","enum":["{word}"]}}"#));
            let all: Vec<_> = say.into_iter().chain([what]).chain(fields.map(|(name, rule)| (*name, value(rule)))).collect();
            let properties: Vec<_> = all.iter().map(|(name, value)| format!("\"{name}\":{value}")).collect();
            let required: Vec<_> = all.iter().map(|(name, _)| format!("\"{name}\"")).collect();
            format!(r#"{{"type":"object","properties":{{{}{then}}},"required":[{}],"additionalProperties":false}}"#, properties.join(","), required.join(","))
        };
        let lists = [("press-id", &self.pressable), ("edit-id", &self.editable), ("scroll-id", &self.scrollable), ("any-id", &self.any)];
        let mut defs: Vec<_> = lists
            .iter()
            .filter(|(_, ids)| !ids.is_empty())
            .map(|(name, ids)| {
                let ids: Vec<_> = ids.iter().map(|id| Json::text(id.as_str()).to_string()).collect();
                format!(r#""{name}":{{"type":"string","enum":[{}]}}"#, ids.join(","))
            })
            .collect();
        let known: Vec<_> = self.rows().into_iter().filter(|(word, ..)| THEN.contains(word)).map(|(word, fields, _)| object(word, fields, false, "")).collect();
        let mut then = String::new();
        if !known.is_empty() {
            defs.push(format!(r#""next":{{"anyOf":[{}]}}"#, known.join(",")));
            then = format!(r##","then":{{"type":"array","maxItems":{MOST_THEN},"items":{{"$ref":"#/$defs/next"}}}}"##);
        }
        (self.rows().into_iter().map(|(word, fields, _)| object(word, fields, true, &then)).collect(), defs.join(","))
    }

    /// The action in a reply. None if `do` names none. Nothing is repaired: what does not fit exactly does not count.
    pub fn read(&self, reply: &Json) -> Option<Result<Step>> {
        let word = reply.get("do").and_then(Json::as_str)?;
        let click_at = if self.names_places { CLICK_SEEN } else { CLICK_AT };
        let drag_at = if self.names_places { DRAG_SEEN } else { DRAG_AT };
        let (word, fields, _) = [CLICK, DOUBLE, RIGHT, TYPE, PRESS, SCROLL, DRAG, HOVER, MENU, OPEN_PATH, LOOK, WAIT, click_at, KEEP_CLICKING, drag_at]
            .into_iter()
            .find(|row| row.0 == word)?;
        Some(self.step(word, fields, reply).ok_or_else(|| Problem::new(ErrorCode::BadReply).because("an action that is not possible")))
    }

    /// What the model calls the control it has chosen. It says so before it names the number.
    pub fn meant(reply: &Json) -> Option<&str> {
        reply.get("label").and_then(Json::as_str).map(str::trim).filter(|what| !what.is_empty())
    }

    fn step(&self, word: &str, fields: &[(&str, &str)], reply: &Json) -> Option<Step> {
        let Json::Object(members) = reply else { return None };
        let is_known = |name: &str| matches!(name, "say" | "do" | "expect" | "then") || fields.iter().any(|(field, _)| *field == name);
        // An app without a field offers no typing, but a calculator takes the signs of a sum as keys.
        let is_sum = word == "type" && self.editable.is_empty() && reply.get("on").is_none();
        if !is_sum && !self.rows().iter().any(|row| row.0 == word) || !members.iter().all(|(name, _)| is_known(name)) {
            return None;
        }
        let text = |name: &str, most: usize| reply.get(name).and_then(Json::as_str).filter(|text| text.chars().count() <= most).map(String::from);
        let named = |name: &str| text(name, 100).map(|what| what.trim().to_string()).filter(|what| what.chars().count() >= 3);
        let id = |name: &str, list: &[String]| text(name, 8).filter(|id| list.contains(id));
        let number = |name: &str, least: i64, most: i64| reply.get(name).and_then(Json::as_int).filter(|number| (least..=most).contains(number));
        let small = |name: &str, most: i64| number(name, 1, most).and_then(|number| u8::try_from(number).ok());
        let place = |x: &str, y: &str| Some((u16::try_from(number(x, 0, 1000)?).ok()?, u16::try_from(number(y, 0, 1000)?).ok()?));
        let action = match word {
            "click" => Action::Click(id("on", &self.pressable)?),
            "double_click" => Action::DoubleClick(id("on", &self.pressable)?),
            "right_click" => Action::RightClick(id("on", &self.pressable)?),
            "type" if reply.get("on").is_none() => Action::Keypad(text("text", 60).filter(|text| self.editable.is_empty() && is_keypad(text))?),
            "type" => Action::Type {
                on: id("on", &self.editable)?,
                text: text("text", 1900).filter(|text| !text.chars().any(|sign| sign.is_control() && sign != '\n'))?,
                replace: reply.get("replace")?.as_bool()?,
            },
            "press" => Action::Press { keys: Combo::parse(&text("keys", 60)?)?, times: small("times", 20)? },
            "scroll" => {
                let to = text("to", 5)?;
                Action::Scroll { on: id("on", &self.scrollable)?, to: SIDES.iter().find(|(name, _)| *name == to)?.1, pages: small("pages", 5)? }
            }
            "drag" => Action::Drag { from: id("from", &self.any)?, to: id("to", &self.any)? },
            "hover" => Action::Hover(id("on", &self.any)?),
            "menu" => {
                let path: Option<Vec<_>> = reply.get("path")?.as_list()?.iter().map(|part| part.as_str().map(String::from)).collect();
                Action::Menu(
                    path.filter(|path| (1..=5).contains(&path.len()) && path.iter().all(|part| !part.trim().is_empty() && part.chars().count() <= 60))?,
                )
            }
            "open_path" => Action::OpenPath(text("path", 400).filter(|path| path.starts_with('/') || path.starts_with("~/"))?),
            "look" => Action::Look(text("at", 8).filter(|at| at == "window" || at == "screen")?),
            "wait" => Action::Wait { seconds: small("seconds", 30)?, text: text("for", 60)? },
            "click_at" if self.names_places => Action::ClickSeen(named("what")?),
            "keep_clicking" => Action::KeepClicking { what: named("what")?, seconds: small("seconds", 30)? },
            "click_at" => {
                let (x, y) = place("x", "y")?;
                Action::ClickAt { x, y }
            }
            "drag_at" if self.names_places => Action::DragSeen { what: named("what")?, to: named("to")? },
            "drag_at" => Action::DragAt { from: place("x", "y")?, to: place("x2", "y2")? },
            _ => return None,
        };
        Some(Step { action, expect: text("expect", 60)? })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A slider stood at 100, and the click that had been planned to make sure of it set it back to 50.
    #[test]
    fn nothing_follows_a_drag_unseen() {
        let reply = |word: &str| Json::parse(format!(r#"{{"do":"{word}","then":[{{"do":"click","on":"e1"}}]}}"#).as_bytes()).unwrap();
        for (word, many) in [("click", 1), ("type", 1), ("drag", 0), ("drag_at", 0), ("keep_clicking", 0)] {
            assert_eq!(Choices::then(&reply(word)).len(), many, "{word}");
        }
    }

    fn all() -> Choices {
        let ids = |ids: &[&str]| ids.iter().map(|id| id.to_string()).collect();
        Choices {
            pressable: ids(&["e1", "e3"]),
            editable: ids(&["e2"]),
            scrollable: ids(&["e4"]),
            any: ids(&["e1", "e2", "e3", "e4"]),
            has_menu: true,
            can_look: true,
            can_point: true,
            names_places: false,
            can_drag_at: true,
            can_open_path: true,
            only_looks: false,
        }
    }
    fn read(choices: &Choices, fields: &str) -> Option<Step> {
        let json = Json::parse(format!("{{\"say\":\"x\",{fields},\"expect\":\"Saved\"}}").as_bytes()).unwrap();
        choices.read(&json).unwrap().ok()
    }

    #[test]
    fn who_only_looks_can_scroll_and_nothing_that_presses_or_types() {
        let shown = Choices { only_looks: true, ..all() };
        assert_eq!(shown.rows().iter().map(|row| row.0).collect::<Vec<_>>(), ["scroll", "look", "wait"]);
        for fields in [r#""do":"click","on":"e1""#, r#""do":"press","keys":"return","times":1"#, r#""do":"hover","on":"e1""#, r#""do":"click_at","x":1,"y":1"#]
        {
            assert_eq!(read(&shown, fields), None, "{fields}");
        }
        assert!(read(&shown, r#""do":"scroll","on":"e4","to":"down","pages":1"#).is_some());
        // Nothing to scroll: what may follow is nothing, and the rule for it is still whole.
        let still = Choices { scrollable: vec![], ..shown };
        assert_eq!(still.then_rules(), "then ::= \"\"\n");
    }

    #[test]
    fn reads_every_action() {
        let e = |id: &str| id.to_string();
        let cases = [
            (r#""do":"click","on":"e1""#, Action::Click(e("e1"))),
            (r#""do":"double_click","on":"e3""#, Action::DoubleClick(e("e3"))),
            (r#""do":"right_click","on":"e3""#, Action::RightClick(e("e3"))),
            (r#""do":"type","on":"e2","text":"a\nb","replace":true"#, Action::Type { on: e("e2"), text: "a\nb".into(), replace: true }),
            (r#""do":"press","keys":"cmd+s","times":2"#, Action::Press { keys: Combo::parse("cmd+s").unwrap(), times: 2 }),
            (r#""do":"scroll","on":"e4","to":"down","pages":3"#, Action::Scroll { on: e("e4"), to: Side::Down, pages: 3 }),
            (r#""do":"drag","from":"e1","to":"e4""#, Action::Drag { from: e("e1"), to: e("e4") }),
            (r#""do":"hover","on":"e2""#, Action::Hover(e("e2"))),
            (r#""do":"menu","path":["File","Save As…"]"#, Action::Menu(vec![e("File"), e("Save As…")])),
            (r#""do":"open_path","path":"~/Desktop""#, Action::OpenPath(e("~/Desktop"))),
            (r#""do":"look","at":"window""#, Action::Look(e("window"))),
            (r#""do":"wait","seconds":30,"for":"Done""#, Action::Wait { seconds: 30, text: e("Done") }),
            (r#""do":"click_at","x":0,"y":1000"#, Action::ClickAt { x: 0, y: 1000 }),
            (r#""do":"drag_at","x":1,"y":2,"x2":3,"y2":4"#, Action::DragAt { from: (1, 2), to: (3, 4) }),
        ];
        assert_eq!(cases.len(), all().rows().len(), "one for each");
        for (fields, action) in cases {
            assert_eq!(read(&all(), fields), Some(Step { action, expect: "Saved".into() }), "{fields}");
        }
    }

    /// With a model that finds places, this one only says what it means, and no number of its own is taken.
    #[test]
    fn says_what_it_means_if_somebody_else_finds_the_place() {
        let named = Choices { names_places: true, ..all() };
        let plus = r#""do":"click_at","what":"round plus button""#;
        assert_eq!(read(&named, plus).unwrap().action, Action::ClickSeen("round plus button".into()));
        assert_eq!((read(&all(), plus), read(&named, r#""do":"click_at","x":1,"y":2"#)), (None, None));
        assert_eq!(read(&named, r#""do":"click_at","what":"    ""#), None);
        let again = r#""do":"keep_clicking","what":"blue square","seconds":30"#;
        assert_eq!(read(&named, again).unwrap().action, Action::KeepClicking { what: "blue square".into(), seconds: 30 });
        assert_eq!((read(&all(), again), read(&named, &again.replace("30", "31"))), (None, None));
        assert!(named.rules().contains("name-100 ::= ") && named.alternatives().iter().any(|row| row.contains("what") && row.contains("name-100")));
        assert_eq!(read(&Choices { can_point: false, ..named.clone() }, plus), None, "without a picture nobody points");
        let drag = r#""do":"drag_at","what":"blue card","to":"empty column on the right""#;
        assert_eq!(read(&named, drag).unwrap().action, Action::DragSeen { what: "blue card".into(), to: "empty column on the right".into() });
        assert_eq!((read(&all(), drag), read(&named, r#""do":"drag_at","x":1,"y":2,"x2":3,"y2":4"#)), (None, None));
    }

    #[test]
    fn no_example_speaks_of_saving() {
        // A small model copies the examples, also when the user did not ask for it.
        for line in all().lines() {
            assert!(!line.contains("cmd+s") && !line.contains("Save"), "{line}");
        }
    }

    #[test]
    fn refuses_what_does_not_fit() {
        for wrong in [
            r#""do":"click","on":"e2""#,
            r#""do":"click","on":"e99""#,
            r#""do":"click""#,
            r#""do":"click","on":"e1","force":true"#,
            r#""do":"type","on":"e2","text":"a","replace":"yes""#,
            // A tab goes to the next control, and then the rest of the text would press that.
            r#""do":"type","on":"e2","text":"a\t ","replace":true"#,
            r#""do":"type","on":"e2","text":"a\u0003","replace":true"#,
            r#""do":"type","on":"e2","text":"a\r","replace":true"#,
            r#""do":"press","keys":"cmd+banana","times":1"#,
            r#""do":"press","keys":"down","times":21"#,
            r#""do":"press","keys":"down","times":0"#,
            r#""do":"scroll","on":"e4","to":"in","pages":1"#,
            r#""do":"menu","path":[]"#,
            r#""do":"menu","path":["File",3]"#,
            r#""do":"open_path","path":"../../etc""#,
            r#""do":"look","at":"e77""#,
            r#""do":"look","at":"e1""#, // every control is in the list already
            r#""do":"wait","seconds":31,"for":"""#,
            r#""do":"click_at","x":1001,"y":5"#,
            r#""do":"click_at","x":-1,"y":5"#,
        ] {
            assert_eq!(read(&all(), wrong), None, "{wrong}");
        }
        assert!(all().read(&Json::parse(br#"{"do":"answer","text":"x"}"#).unwrap()).is_none(), "somebody else's word");
    }

    #[test]
    fn offers_only_what_is_possible() {
        let nothing = Choices::default();
        assert_eq!(nothing.rows().iter().map(|row| row.0).collect::<Vec<_>>(), ["press", "wait"]);
        assert_eq!(read(&nothing, r#""do":"click_at","x":5,"y":5"#), None, "without a picture nobody points");
        let points = Choices { can_point: true, ..Choices::default() };
        assert_eq!(points.rows().iter().map(|row| row.0).collect::<Vec<_>>(), ["press", "wait", "click_at"]);
        assert_eq!(read(&points, r#""do":"drag_at","x":1,"y":2,"x2":3,"y2":4"#), None, "dragging is something else");
        let (rules, words) = (all().rules(), all().alternatives().join(" | "));
        assert!(rules.contains("press-id ::= \"\\\"e1\\\"\" | \"\\\"e3\\\"\"\n") && !nothing.rules().contains("-id"));
        // Every rule that is used exists, and `expect` is always last.
        for name in words.split([' ', '(', ')']).filter(|word| word.ends_with("-id") || RULES.iter().any(|(rule, _)| rule == word)) {
            assert!(rules.contains(&format!("{name} ::= ")), "{name}");
        }
        assert!(all().alternatives().iter().all(|row| row.ends_with("\",\\\"expect\\\":\" text-60")));
    }

    /// A server takes no grammar, so the same has to stand in schemas.
    #[test]
    fn every_action_has_a_schema_of_its_own() {
        let (schemas, defs) = all().schemas();
        assert_eq!(schemas.len(), all().rows().len());
        for (schema, (word, fields, _)) in schemas.iter().zip(all().rows()) {
            let schema = Json::parse(schema.as_bytes()).unwrap_or_else(|_| panic!("{schema}"));
            let properties = schema.get("properties").unwrap();
            assert_eq!(properties.get("do").unwrap().to_string(), format!(r#"{{"type":"string","enum":["{word}"]}}"#));
            assert!(fields.iter().all(|(name, _)| properties.get(name).is_some()) && properties.get("expect").is_some(), "{word}");
        }
        assert!(defs.contains(r#""enum":["e1","e3"]"#) && schemas[0].contains(r##""$ref":"#/$defs/press-id""##), "{defs} {}", schemas[0]);
        assert!(schemas[0].contains(r##""$ref":"#/$defs/next""##) && defs.contains(r#""next":{"anyOf""#), "{defs}");
        Json::parse(format!("{{{defs}}}").as_bytes()).unwrap();
        let shown = Choices { only_looks: true, ..all() }.schemas().0;
        assert!(shown.len() == 3 && !shown.concat().contains(r#"["click"]"#));
    }

    /// It is sent with every step, so what there is much of stands in it once.
    #[test]
    fn the_schemas_of_a_full_window_stay_small() {
        let ids: Vec<String> = (1..=300).map(|number| format!("e{number}")).collect();
        let full = Choices { pressable: ids.clone(), editable: ids.clone(), scrollable: ids.clone(), any: ids, ..all() };
        let (schemas, defs) = full.schemas();
        let (size, ids) = (schemas.concat().len() + defs.len(), full.any.len() * 7);
        assert!(size < 4 * ids + 8_000, "{size} letters");
    }

    /// The engine refuses rules that repeat something more than 2,000 times.
    #[test]
    fn stays_within_the_limits_of_the_engine() {
        let most = RULES.iter().flat_map(|(_, rule)| rule.split(['{', '}', ','])).filter_map(|number| number.parse::<u32>().ok()).max();
        assert_eq!(most, Some(1900));
    }
}
