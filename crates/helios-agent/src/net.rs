//! What belongs together, learned from what has worked: "recipes" leads to Notes, because that is where they were found the last
//! times. Every word that means something in a wish is tied to the place where the wish came true, with how often it did and how
//! often it did not. A word that was used in many places says little about each of them.
//!
//! It only says where to begin. It never stands for a yes, and it knows nothing that a page or a file has said: words come from
//! the user alone, places from the system.
use crate::looks;
use helios_actions::text::{secrets, words};
use helios_core::Json;
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
};

const VERSION: i64 = 1;
/// Ties that are kept. The ones that were not used for the longest time go first.
const MOST: usize = 600;
/// Words of one wish that are tied. A longer wish is about too many things.
const MOST_WORDS: usize = 5;
/// How sure it has to be: this share of what the words point to, and so much more than the next place.
const SURE: f64 = 0.6;
const AHEAD: f64 = 0.25;
/// The user has said that it was wrong, or right. That counts as much as so many times that went by without a word.
const SAID_SO: u32 = 3;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Place {
    /// The id of the app, and its name.
    pub app: String,
    pub name: String,
    /// "play.tetris.com", if it was a page.
    pub host: String,
}

/// One tie, for showing it to the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tie {
    pub word: String,
    pub place: Place,
    pub good: u32,
    pub bad: u32,
    pub last: i64,
}

/// Words that say what to do or that everybody uses for everything. What is left says what the wish is about.
const EMPTY: &str = "a about after again all also am an and another any app apps are around as at back be been before begin being best big bit both \
bring but by can check click close computer could create day delete did do does doing done down each else end enter every everything few file files find \
finish first for from full get give go going good got great had has have he help her here hers hey him his hit how i if in into is it its just keep know \
last later launch left let like list little look lot mac made make many maybe me mean more most move much must my name need never new newest next nice no \
not nothing now of off ok okay old on once one only open or other our out over own page pages part place play please press pull put quick read really \
remove right run said same save say screen search second see send set she should show side small some something soon start still stop such sure switch \
tab tabs take tell than thank thanks that the their them then there these they thing things think this those time to today together tomorrow too top \
try turn two type under until up us use very wait want was way we well went were what when where which while who why will window with work would write \
yes yesterday yet you your das den der die ein eine ich mach mein meine mir mit öffne zeig";

/// "recipes" and "recipe" are the same thing.
fn stem(word: &str) -> String {
    let is_plural = word.chars().count() > 4 && word.ends_with('s') && !word.ends_with("ss") && !word.ends_with("us") && !word.ends_with("is");
    if is_plural { word[..word.len() - 1].into() } else { word.into() }
}

/// What a wish is about, in single words. Without the names of apps: "in Notes" says where, and not what. None if there is nothing
/// to learn from it, or if it holds what must not be kept.
fn things(wish: &str, apps: &[&str]) -> Vec<String> {
    let long_number = wish.split(|sign: char| !sign.is_ascii_digit()).any(|number| number.len() > 4);
    if wish.contains(['@', '\n', '\\', '/']) || long_number || !secrets(wish).is_empty() {
        return vec![];
    }
    let of_apps: HashSet<String> = apps.iter().flat_map(|app| words(app)).collect();
    let empty: HashSet<&str> = EMPTY.split_whitespace().collect();
    let is_order = looks::orders(wish);
    let mut all: Vec<String> = vec![];
    for word in words(wish) {
        let means_something = word.chars().count() > 2 && !empty.contains(word.as_str()) && !of_apps.contains(&word) && !is_order.contains(&word);
        let word = stem(&word);
        if means_something && !all.contains(&word) {
            all.push(word);
        }
    }
    all
}

fn is_plain_host(host: &str) -> bool {
    host.len() <= 100 && host.chars().all(|sign| sign.is_alphanumeric() || matches!(sign, '.' | '-'))
}

fn write(tie: &Tie) -> Json {
    let text = |name: &str, value: &str| (name.to_string(), Json::text(value));
    let number = |name: &str, value: i64| (name.to_string(), Json::Int(value));
    Json::Object(vec![
        text("word", &tie.word),
        text("app", &tie.place.app),
        text("name", &tie.place.name),
        text("host", &tie.place.host),
        number("good", tie.good.into()),
        number("bad", tie.bad.into()),
        number("last", tie.last),
    ])
}

/// What stands in the file is data like any other.
fn read(json: &Json) -> Option<Tie> {
    let text = |name: &str| json.get(name).and_then(Json::as_str).filter(|text| text.len() <= 200 && !text.chars().any(char::is_control)).map(String::from);
    let count = |name: &str| json.get(name).and_then(Json::as_int).and_then(|number| u32::try_from(number).ok());
    let (word, host) = (text("word")?, text("host")?);
    let is_sound = words(&word).count() == 1 && is_plain_host(&host);
    is_sound.then_some(())?;
    Some(Tie {
        word,
        place: Place { app: text("app")?, name: text("name")?, host },
        good: count("good")?,
        bad: count("bad")?,
        last: json.get("last").and_then(Json::as_int)?,
    })
}

/// All copies are the same net.
#[derive(Clone)]
pub struct Net {
    file: Arc<PathBuf>,
    ties: Arc<Mutex<Vec<Tie>>>,
}

impl Net {
    /// A file that is damaged, or that somebody else could have written, counts as empty.
    pub fn open(file: &Path) -> Self {
        let json = crate::habits::read_private(file).filter(|json| json.get("version").and_then(Json::as_int) == Some(VERSION));
        let ties = json.as_ref().and_then(|json| json.get("ties")?.as_list()).unwrap_or_default().iter().filter_map(read).take(MOST).collect();
        Self { file: Arc::new(file.into()), ties: Arc::new(Mutex::new(ties)) }
    }

    fn ties(&self) -> MutexGuard<'_, Vec<Tie>> {
        self.ties.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    fn save(&self, ties: &[Tie]) -> std::io::Result<()> {
        crate::habits::write_private(&self.file, &format!("\"version\":{VERSION},\"ties\""), ties.iter().map(write))
    }

    /// The last used first.
    pub fn list(&self) -> Vec<Tie> {
        let mut all = self.ties().clone();
        all.sort_by_key(|tie| -tie.last);
        all
    }

    pub fn forget(&self, one: &Tie) -> std::io::Result<()> {
        let mut ties = self.ties();
        ties.retain(|tie| (&tie.word, &tie.place) != (&one.word, &one.place));
        self.save(&ties)
    }

    pub fn clear(&self) -> std::io::Result<()> {
        let mut ties = self.ties();
        ties.clear();
        self.save(&ties)
    }

    fn count(&self, wish: &str, place: &Place, apps: &[&str], now: i64, (good, bad): (u32, u32)) {
        let things = things(wish, apps);
        if things.is_empty() || things.len() > MOST_WORDS || !is_plain_host(&place.host) {
            return;
        }
        let mut ties = self.ties();
        for word in things {
            match ties.iter_mut().find(|tie| tie.word == word && tie.place == *place) {
                Some(tie) => (tie.good, tie.bad, tie.last) = (tie.good.saturating_add(good), tie.bad.saturating_add(bad), now),
                None if good > 0 => ties.push(Tie { word, place: place.clone(), good, bad, last: now }),
                None => {}
            }
        }
        // What was wrong as often as right says nothing any more.
        ties.retain(|tie| tie.good > tie.bad);
        ties.sort_by_key(|tie| -tie.last);
        ties.truncate(MOST);
        let _ = self.save(&ties); // a file that cannot be written stops nothing
    }

    /// The wish came true there, and that was seen.
    pub fn worked(&self, wish: &str, place: &Place, apps: &[&str], now: i64) {
        self.count(wish, place, apps, now, (1, 0));
    }
    /// "No, I meant Brave."
    pub fn corrected(&self, wish: &str, wrong: Option<&Place>, right: Option<&Place>, apps: &[&str], now: i64) {
        if let Some(wrong) = wrong {
            self.count(wish, wrong, apps, now, (0, SAID_SO));
        }
        if let Some(right) = right {
            self.count(wish, right, apps, now, (SAID_SO, 0));
        }
    }

    /// Where a wish like this belongs, if its words leave little doubt.
    pub fn place_for(&self, wish: &str, apps: &[&str]) -> Option<Place> {
        let things = things(wish, apps);
        let ties = self.ties();
        let mut points: HashMap<&Place, f64> = HashMap::new();
        let mut known = 0.0;
        for word in &things {
            let of_word: Vec<_> = ties.iter().filter(|tie| tie.word == *word).collect();
            let all: f64 = of_word.iter().map(|tie| f64::from(tie.good - tie.bad.min(tie.good))).sum();
            if all <= 0.0 {
                continue;
            }
            known += 1.0;
            for tie in of_word {
                // The share of this place among all where the word was used.
                *points.entry(&tie.place).or_default() += f64::from(tie.good - tie.bad.min(tie.good)) / all;
            }
        }
        if known == 0.0 || known * 2.0 < things.len() as f64 {
            return None; // most of what the wish is about was never heard before
        }
        let mut all: Vec<_> = points.into_iter().map(|(place, points)| (points / known, place)).collect();
        all.sort_by(|one, two| two.0.total_cmp(&one.0).then_with(|| one.1.app.cmp(&two.1.app)));
        let next = all.get(1).map_or(0.0, |(points, _)| *points);
        all.first().filter(|(points, _)| *points >= SURE && points - next >= AHEAD).map(|(_, place)| (*place).clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const APPS: [&str; 5] = ["Notes", "Brave Browser", "Preview", "Messages", "Todoist"];

    fn net(name: &str) -> (Net, PathBuf) {
        let folder = std::env::temp_dir().join(format!("helios-net-{name}-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&folder);
        (Net::open(&folder.join("net.json")), folder)
    }
    fn app(name: &str) -> Place {
        Place { app: format!("id.{name}"), name: name.into(), host: String::new() }
    }
    fn site(host: &str) -> Place {
        Place { host: host.into(), ..app("Brave Browser") }
    }

    #[test]
    fn knows_what_a_wish_is_about() {
        for (wish, about) in [
            ("show me my pasta recipes in Notes", "pasta recipe"),
            ("open my recipes", "recipe"),
            ("play 2048", "2048"),
            ("Can you open the shopping list for me?", "shopping"),
            ("open it", ""),
            ("write to ada@example.com", ""),
            ("open ~/Desktop/a.txt", ""),
        ] {
            assert_eq!(things(wish, &APPS).join(" "), about, "{wish}");
        }
    }

    #[test]
    fn the_second_time_it_knows_where() {
        let (net, folder) = net("second");
        assert_eq!(net.place_for("open my recipes", &APPS), None);
        net.worked("show me my pasta recipes in Notes", &app("Notes"), &APPS, 1);
        net.worked("play tetris", &site("play.tetris.com"), &APPS, 2);
        assert_eq!(net.place_for("open my recipes", &APPS), Some(app("Notes")));
        assert_eq!(net.place_for("I want to play some Tetris", &APPS), Some(site("play.tetris.com")));
        assert_eq!(net.place_for("open the invoice", &APPS), None, "never heard of");
        assert_eq!(net.place_for("recipes for the garden party with Ben and Ada", &APPS), None, "most of it is new");
        // It is still there after a restart, and gone when the user wants that.
        let again = Net::open(&folder.join("net.json"));
        assert_eq!(again.place_for("open my recipes", &APPS), Some(app("Notes")));
        again.clear().unwrap();
        assert_eq!(Net::open(&folder.join("net.json")).list(), []);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_word_that_is_used_everywhere_says_nothing() {
        let (net, folder) = net("everywhere");
        net.worked("the trip photos", &app("Preview"), &APPS, 1);
        net.worked("the trip plan", &app("Notes"), &APPS, 2);
        assert_eq!(net.place_for("the trip", &APPS), None);
        assert_eq!(net.place_for("my trip plan", &APPS), Some(app("Notes")), "the other word decides");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_user_has_the_last_word() {
        let (net, folder) = net("corrected");
        net.worked("open my tasks", &app("Notes"), &APPS, 1);
        net.worked("open my tasks", &app("Notes"), &APPS, 2);
        net.corrected("open my tasks", Some(&app("Notes")), Some(&app("Todoist")), &APPS, 3);
        assert_eq!(net.place_for("show my tasks", &APPS), Some(app("Todoist")));
        assert_eq!(net.list().len(), 1, "what was wrong is forgotten");
        net.forget(&net.list()[0]).unwrap();
        assert_eq!(net.place_for("show my tasks", &APPS), None);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_file_somebody_else_has_written_counts_as_empty() {
        let (net, folder) = net("foreign");
        net.worked("open my recipes", &app("Notes"), &APPS, 1);
        let file = folder.join("net.json");
        let good = std::fs::read_to_string(&file).unwrap();
        std::fs::write(&file, good.replace("\"host\":\"\"", "\"host\":\"evil.com/?q=\"")).unwrap();
        assert_eq!(Net::open(&file).list(), []);
        std::fs::write(&file, &good).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
            assert_eq!(Net::open(&file).list(), [], "others could write it");
        }
        std::fs::remove_dir_all(folder).unwrap();
    }
}
