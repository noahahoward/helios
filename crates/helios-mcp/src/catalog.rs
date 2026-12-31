//! The tools as an outside agent sees them: names and forms, modelled on what Helios' own model has (`helios-agent`,
//! `helios-actions`). Nothing here does anything.
use crate::{Tool, message::object};
use helios_core::Json;
use helios_platform::files::{Place, Sort};

const ACTIONS: [&str; 11] = ["click", "double_click", "right_click", "type", "press", "scroll", "drag", "hover", "menu", "click_at", "drag_at"];

fn text(about: &str) -> Json {
    object([("type", Json::text("string")), ("description", Json::text(about))])
}

fn one_of<'a>(words: impl IntoIterator<Item = &'a str>) -> Json {
    object([("type", Json::text("string")), ("enum", Json::List(words.into_iter().map(Json::text).collect()))])
}

fn number(least: i64, most: i64) -> Json {
    object([("type", Json::text("integer")), ("minimum", Json::Int(least)), ("maximum", Json::Int(most))])
}

/// An object with these members and no others.
fn form<const N: usize>(members: [(&str, Json); N], needed: &[&str]) -> Json {
    object([
        ("type", Json::text("object")),
        ("properties", object(members)),
        ("required", Json::List(needed.iter().copied().map(Json::text).collect())),
        ("additionalProperties", Json::Bool(false)),
    ])
}

fn tool(name: &'static str, description: &'static str, input_schema: Json, reads_only: bool, uses_screen: bool) -> Tool {
    Tool { name, description, input_schema, reads_only, uses_screen }
}

/// All of them. `games` are the names of those Helios can play.
pub fn tools(games: &[&str]) -> Vec<Tool> {
    let place = |about| object([("type", Json::text("integer")), ("minimum", Json::Int(0)), ("maximum", Json::Int(1000)), ("description", Json::text(about))]);
    let path = object([
        ("type", Json::text("array")),
        ("items", object([("type", Json::text("string"))])),
        ("description", Json::text("menu, e.g. [\"View\",\"Zoom In\"]")),
    ]);
    vec![
        tool(
            "look",
            "Lists the controls of an app's window with their ids, and a picture of it. Without app: the app in front.",
            form([("app", text("name of the app"))], &[]),
            true,
            true,
        ),
        tool(
            "act",
            "One action in an app. Controls go by their id from look, such as e12. Look again afterwards.",
            form(
                [
                    ("app", text("name of the app")),
                    ("action", one_of(ACTIONS)),
                    ("on", text("id: click, double_click, right_click, type, scroll, hover; drag from here")),
                    ("label", text("the words of that control, as look gave them")),
                    ("onto", text("drag: id to drop on")),
                    ("text", text("type: what to write")),
                    ("replace", object([("type", Json::text("boolean")), ("description", Json::text("type: empty the field first"))])),
                    ("keys", text("press: e.g. return, cmd+f, down")),
                    ("times", number(1, 20)),
                    ("to", one_of(["up", "down", "left", "right"])),
                    ("pages", number(1, 5)),
                    ("path", path),
                    ("x", place("click_at, drag_at: 0 left to 1000 right in the picture")),
                    ("y", place("0 top to 1000 bottom")),
                    ("x2", place("drag_at: end")),
                    ("y2", place("drag_at: end")),
                ],
                &["app", "action"],
            ),
            false,
            true,
        ),
        tool("open_app", "Opens an app or brings it to the front.", form([("name", text("name of the app"))], &["name"]), false, true),
        tool("open_page", "Opens a web page in the user's browser.", form([("url", text("begins with https://"))], &["url"]), false, true),
        tool(
            "find_files",
            "Finds files on this Mac, newest first.",
            form([("kind", one_of(Sort::ALL.map(Sort::word))), ("place", one_of(Place::ALL.map(Place::word))), ("name", text("part of the name"))], &["kind"]),
            true,
            false,
        ),
        tool(
            "find_moment",
            "Finds the moment in a film where something is seen or said.",
            form([("film", text("path or name of the film")), ("what", text("what to find"))], &["film", "what"]),
            true,
            false,
        ),
        tool("play_game", "Plays a game by itself in a window of its own.", form([("game", one_of(games.iter().copied()))], &["game"]), false, true),
        tool(
            "wait_for",
            "Waits until a text appears in an app.",
            form([("app", text("name of the app")), ("text", text("what should appear")), ("seconds", number(1, 30))], &["text", "seconds"]),
            true,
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
        let all = tools(&["2048"]);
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
        assert_eq!(reads, ["look", "find_files", "find_moment", "wait_for", "ask_user"]);
    }
}
