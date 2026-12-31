//! How a page is to be read: data that a model or a script writes, never code. A script that could run code in the page could
//! press its buttons and go online from there, past every rule.
use helios_core::Json;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reading {
    /// Title, text and controls.
    Page,
    /// Only what has the keyboard, for the rules. Nobody else can ask for it.
    Keyboard,
    /// The texts of what a CSS selector finds. With `grid`, by where they are drawn: rows, columns, and the box around them.
    Drawn { css: String, grid: Option<(u8, u8, String)> },
    /// What the page keeps in the browser's storage, usually sooner than it draws it.
    Stored { key: String, path: String },
    /// A variable of the page.
    Variable { name: String, path: String },
}

const LONGEST: usize = 300;

/// The text members of an object, if it has no others than these.
pub(crate) fn members<'a>(json: &'a Json, known: &[&str]) -> Option<&'a [(String, Json)]> {
    let Json::Object(members) = json else { return None };
    members.iter().all(|(name, _)| known.contains(&name.as_str())).then_some(members)
}

impl Reading {
    /// None if it is no reading. Nothing is guessed.
    pub fn from_json(json: &Json) -> Option<Self> {
        if *json == Json::Null {
            return Some(Reading::Page);
        }
        let short = |name: &str| json.get(name).and_then(Json::as_str).filter(|text| text.len() <= LONGEST).map(String::from);
        let path = || json.get("path").map_or(Some(String::new()), |_| short("path"));
        if members(json, &["drawn", "grid", "inside"]).is_some() {
            let size = |json: &Json| json.as_int().and_then(|number| u8::try_from(number).ok()).filter(|number| (1..=50).contains(number));
            let grid = match (json.get("grid").map(Json::as_list), json.get("inside")) {
                (None, None) => None,
                (Some(Some([rows, columns])), Some(_)) => Some((size(rows)?, size(columns)?, short("inside")?)),
                _ => return None,
            };
            return Some(Reading::Drawn { css: short("drawn").filter(|css| !css.is_empty())?, grid });
        }
        if members(json, &["stored", "path"]).is_some() {
            return Some(Reading::Stored { key: short("stored").filter(|key| !key.is_empty())?, path: path()? });
        }
        members(json, &["variable", "path"])?;
        let is_name = |name: &String| {
            let is_letter = |sign: char| sign.is_ascii_alphabetic() || sign == '_' || sign == '$';
            name.starts_with(is_letter) && name.chars().all(|sign| is_letter(sign) || sign.is_ascii_digit())
        };
        Some(Reading::Variable { name: short("variable").filter(is_name)?, path: path()? })
    }

    /// The same for the reader in the page.
    pub(crate) fn to_json(&self) -> Json {
        let text = |name: &str, value: &str| (name.to_string(), Json::text(value));
        Json::Object(match self {
            Reading::Page => vec![("page".into(), Json::Bool(true))],
            Reading::Drawn { css, grid: None } => vec![text("drawn", css)],
            Reading::Drawn { css, grid: Some((rows, columns, inside)) } => {
                vec![text("drawn", css), ("grid".into(), Json::List(vec![Json::Int((*rows).into()), Json::Int((*columns).into())])), text("inside", inside)]
            }
            Reading::Stored { key, path } => vec![text("stored", key), text("path", path)],
            Reading::Keyboard | Reading::Variable { .. } => vec![], // a variable is read outside, where the page has them
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_data_is_a_reading() {
        let read = |text: &str| Reading::from_json(&Json::parse(text.as_bytes()).unwrap());
        assert_eq!(read("null"), Some(Reading::Page));
        assert_eq!(read(r#"{"drawn":".c"}"#), Some(Reading::Drawn { css: ".c".into(), grid: None }));
        assert_eq!(read(r#"{"drawn":".c","grid":[4,3],"inside":"main"}"#), Some(Reading::Drawn { css: ".c".into(), grid: Some((4, 3, "main".into())) }));
        assert_eq!(read(r#"{"stored":"s","path":"a.*"}"#), Some(Reading::Stored { key: "s".into(), path: "a.*".into() }));
        assert_eq!(read(r#"{"variable":"board"}"#), Some(Reading::Variable { name: "board".into(), path: String::new() }));
        for bad in [
            r#""document.querySelector('.buy').click()""#,
            r#"{"variable":"buy.click()"}"#,
            r#"{"variable":"fetch('x')"}"#,
            r#"{"variable":"a","path":7}"#,
            r#"{"variable":""}"#,
            r#"{"drawn":""}"#,
            r#"{"drawn":".c","grid":[4]}"#,
            r#"{"drawn":".c","grid":[4,4]}"#,
            r#"{"drawn":".c","grid":[4,400],"inside":"b"}"#,
            r#"{"drawn":".c","stored":"s"}"#,
            r#"{"run":"x"}"#,
            "{}",
            "7",
        ] {
            assert_eq!(read(bad), None, "{bad}");
        }
    }
}
