//! The tools as an outside agent sees them: names and forms, modelled on what Helios' own model has (`helios-agent`,
//! `helios-actions`). Nothing here does anything.
use crate::{Tool, message::object};
use helios_core::Json;
use helios_platform::{
    files::{Place, Sort},
    window::Area,
};

const ACTIONS: [&str; 11] = ["click", "double_click", "right_click", "type", "press", "scroll", "drag", "hover", "menu", "click_at", "drag_at"];
const SPOTS: [&str; 9] = ["top", "bottom", "left", "right", "middle", "top left", "top right", "bottom left", "bottom right"];

fn text(about: &str) -> Json {
    object([("type", Json::text("string")), ("description", Json::text(about))])
}

fn one_of<'a>(words: impl IntoIterator<Item = &'a str>) -> Json {
    object([("type", Json::text("string")), ("enum", Json::List(words.into_iter().map(Json::text).collect()))])
}

fn number(least: i64, most: i64) -> Json {
    object([("type", Json::text("integer")), ("minimum", Json::Int(least)), ("maximum", Json::Int(most))])
}

fn form<const N: usize>(members: [(&str, Json); N], needed: &[&str]) -> Json {
    form_of(members, needed)
}

/// An object with these members and no others.
fn form_of<'a>(members: impl IntoIterator<Item = (&'a str, Json)>, needed: &[&str]) -> Json {
    object([
        ("type", Json::text("object")),
        ("properties", Json::Object(members.into_iter().map(|(name, value)| (name.to_string(), value)).collect())),
        ("required", Json::List(needed.iter().copied().map(Json::text).collect())),
        ("additionalProperties", Json::Bool(false)),
    ])
}

fn tool(name: &'static str, description: &'static str, input_schema: Json, reads_only: bool, uses_screen: bool) -> Tool {
    Tool { name, description, input_schema, reads_only, uses_screen }
}

/// The fields of one action, without the app.
fn action() -> [(&'static str, Json); 15] {
    let path = object([
        ("type", Json::text("array")),
        ("items", object([("type", Json::text("string"))])),
        ("description", Json::text("menu, e.g. [\"View\",\"Zoom In\"]")),
    ]);
    let place =
        |about: &str| object([("type", Json::text("integer")), ("minimum", Json::Int(0)), ("maximum", Json::Int(1000)), ("description", Json::text(about))]);
    [
        ("action", one_of(ACTIONS)),
        ("on", text("id: click, double_click, right_click, type, scroll, hover; drag from here")),
        ("label", text("click, double_click, right_click: the words of that control, as look gave them")),
        ("onto", text("drag: id to drop on")),
        ("text", text("type: what to write")),
        ("replace", object([("type", Json::text("boolean")), ("description", Json::text("type: empty the field first"))])),
        ("keys", text("press: e.g. return, cmd+f, down")),
        ("times", number(1, 20)),
        ("to", one_of(["up", "down", "left", "right"])),
        ("pages", number(1, 5)),
        ("path", path),
        ("x", place("click_at, drag_at: in the picture of your last look, from 0 at the left to 1000 at the right. Only for what has no id")),
        ("y", place("from 0 at the top to 1000 at the bottom")),
        ("x2", place("drag_at: where to let go")),
        ("y2", place("drag_at: where to let go")),
    ]
}

/// All of them. Only what Helios really does for another program is here.
pub fn tools() -> Vec<Tool> {
    vec![
        tool(
            "look",
            "Lists the controls of an app's window with their ids, and may add a picture of it. The app must be open. Without app: the app in front. For mail, messages, the settings, a command window and the like the user is asked first, once, so that may take a while.",
            form([("app", text("name of the app"))], &[]),
            true,
            true,
        ),
        tool(
            "act",
            "One action in the app you have just looked at. Controls go by their id from that look, such as e12. Look again afterwards. The user may be asked first.",
            form_of([("app", text("name of the app, as look gave it"))].into_iter().chain(action()), &["app", "action"]),
            false,
            true,
        ),
        tool(
            "steps",
            "Up to eight actions in the app you have just looked at, one after the other, such as filling in a form. Faster than one act for each. It ends at the first that does not show as done. Controls keep their ids. A place in the picture (click_at, drag_at) is possible only as the first.",
            form(
                [
                    ("app", text("name of the app, as look gave it")),
                    (
                        "steps",
                        object([
                            ("type", Json::text("array")),
                            ("minItems", Json::Int(1)),
                            ("maxItems", Json::Int(8)),
                            ("items", form_of(action(), &["action"])),
                        ]),
                    ),
                ],
                &["app", "steps"],
            ),
            false,
            true,
        ),
        tool(
            "read_page",
            "The text of the whole page in front in a browser, also what is scrolled out of sight.",
            form(
                [("app", text("name of the browser; without it the app in front")), ("about", text("what you look for; then only the parts about that"))],
                &[],
            ),
            true,
            true,
        ),
        tool(
            "open_app",
            "Opens an app or brings it to the front. The user may be asked first.",
            form([("name", text("name of the app"))], &["name"]),
            false,
            true,
        ),
        tool(
            "open_page",
            "Opens a web page in the user's browser. Some well-known pages and first pages open at once. For others the user may be asked first.",
            form([("url", text("begins with https://"))], &["url"]),
            false,
            true,
        ),
        tool(
            "find_files",
            "Finds files on this Mac, newest first, and gives each a number.",
            form([("kind", one_of(Sort::ALL.map(Sort::word))), ("place", one_of(Place::ALL.map(Place::word))), ("name", text("part of the name"))], &["kind"]),
            true,
            false,
        ),
        tool(
            "use_file",
            "Opens a found file, shows it in the Finder, or moves it to the Trash. The user is asked before anything goes to the Trash.",
            form([("file", text("its number from find_files, such as f1")), ("to", one_of(["open", "show", "trash"]))], &["file", "to"]),
            false,
            true,
        ),
        tool(
            "rename_files",
            "Renames found files. The user is asked and sees every name.",
            form(
                [("files", text("their numbers, such as f1, f2")), ("pattern", text("the new name without its ending; {n} counts from 1"))],
                &["files", "pattern"],
            ),
            false,
            true,
        ),
        tool(
            "move_files",
            "Moves found files into a folder, which is made if it is not there. The user is asked and sees every file.",
            form(
                [
                    ("files", text("their numbers, such as f1, f2")),
                    ("place", one_of(Place::ALL.map(Place::word))),
                    ("folder", text("a folder in that place; without it the place itself")),
                ],
                &["files", "place"],
            ),
            false,
            true,
        ),
        tool(
            "write_file",
            "Writes a new text file. The user is asked and sees the whole text. Nothing is ever written over.",
            form(
                [
                    ("name", text("with its ending: txt, md, html or csv")),
                    ("place", one_of(Place::ALL.map(Place::word))),
                    ("content", text("up to 1500 letters")),
                ],
                &["name", "place", "content"],
            ),
            false,
            true,
        ),
        tool("undo_changes", "Takes back the last rename, move or new file of this connection. The user is asked.", form([], &[]), false, true),
        tool(
            "find_moment",
            "Says at which time of a film something is seen. The film is not moved.",
            form(
                [("file", text("its number from find_files, such as f1; without it the film open in QuickTime Player")), ("what", text("what to find"))],
                &["what"],
            ),
            true,
            true,
        ),
        tool(
            "wait_for",
            "Waits until a text appears in an app. For mail, messages, the settings and the like the user is asked first, once.",
            form([("app", text("name of the app")), ("text", text("what should appear")), ("seconds", number(1, 30))], &["text", "seconds"]),
            true,
            true,
        ),
        tool(
            "move_window",
            "Moves and resizes the window of an open app.",
            form([("app", text("name of the app")), ("position", one_of(Area::ALL.map(Area::word)))], &["app", "position"]),
            false,
            true,
        ),
        tool("move_pointer", "Moves the mouse pointer to a part of the screen.", form([("to", one_of(SPOTS))], &["to"]), false, true),
        tool(
            "set_volume",
            "Changes how loud the computer is.",
            form([("level", text("up, down, mute, unmute, or a number from 0 to 100"))], &["level"]),
            false,
            true,
        ),
        tool(
            "set_reminder",
            "Reminds the user after some minutes. It says that it comes from you.",
            form([("minutes", number(1, 10_080)), ("about", text("what to remind them of, up to 100 letters"))], &["minutes", "about"]),
            false,
            true,
        ),
        tool(
            "ask_user",
            "Asks the user a question on their screen and gives their answer.",
            form([("question", text("the question"))], &["question"]),
            true,
            true,
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_has_its_own_name_and_needs_only_what_it_has() {
        let all = tools();
        let names: std::collections::BTreeSet<_> = all.iter().map(|tool| tool.name).collect();
        assert_eq!(names.len(), all.len());
        for tool in &all {
            let properties = tool.input_schema.get("properties").unwrap();
            for needed in tool.input_schema.get("required").and_then(Json::as_list).unwrap() {
                assert!(properties.get(needed.as_str().unwrap()).is_some(), "{}", tool.name);
            }
            assert!(Json::parse(tool.input_schema.to_string().as_bytes()).is_ok());
        }
        let reads: Vec<_> = all.iter().filter(|tool| tool.reads_only).map(|tool| tool.name).collect();
        assert_eq!(reads, ["look", "read_page", "find_files", "find_moment", "wait_for", "ask_user"]);
    }
}
