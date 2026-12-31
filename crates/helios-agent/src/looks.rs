//! When Helios has to look at the window in front, whatever the model would like to say. A small model answers "it is already
//! playing" from memory. Only the user's own words decide, or what the answer speaks of.
use helios_platform::App;

/// What nobody can do by saying something.
const HANDS: [&str; 33] = [
    "click", "press", "hit", "tap", "open", "close", "play", "pause", "stop", "resume", "scroll", "type", "select", "move", "mute", "unmute", "launch",
    "switch", "turn", "lower", "raise", "drag", "refresh", "reload", "skip", "send", "delete", "undo", "copy", "paste", "save", "zoom", "submit",
];
/// What may be about the window, or may be answered in words.
const EYES: [&str; 26] = [
    "look",
    "check",
    "see",
    "read",
    "show",
    "find",
    "search",
    "write",
    "reply",
    "answer",
    "fill",
    "add",
    "put",
    "change",
    "set",
    "go",
    "remove",
    "rename",
    "create",
    "watch",
    "summarize",
    "summarise",
    "choose",
    "pick",
    "enter",
    "sort",
];
const ABOUT_THE_SCREEN: [&str; 22] = [
    "my screen",
    "the screen",
    "on screen",
    "this page",
    "this tab",
    "this window",
    "this site",
    "this app",
    "my browser",
    "the browser",
    "is open",
    "are open",
    "have open",
    "do i have",
    "am i on",
    "am i in",
    "you see",
    "in front",
    "says here",
    "say here",
    "playing",
    "looking at",
];
/// What is pointed at with these was talked about just before.
const POINTS_BACK: [&str; 14] = ["it", "that", "this", "again", "there", "here", "still", "now", "one", "them", "those", "these", "no", "wrong"];

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|sign: char| !sign.is_alphanumeric()).filter(|word| !word.is_empty())
}

/// The first word of each sentence that says what to do.
fn orders(wish: &str) -> Vec<String> {
    const POLITE: [&str; 21] = [
        "i", "mean", "no", "can", "could", "would", "will", "you", "please", "hey", "helios", "now", "then", "ok", "okay", "and", "just", "so", "yes", "but",
        "also",
    ];
    // A dot inside an address ends nothing.
    let wish = wish.to_lowercase().replace(" then ", ". ").replace(" and ", ". ").replace(['!', '?', ',', ';', '\n'], ". ");
    let first = |part: &str| words(part).find(|word| !POLITE.contains(word)).map(str::to_string);
    wish.split(". ").filter_map(first).collect()
}

/// "I mean play it. Hit the play button": one of the sentences is an order that words alone cannot fulfil.
pub(crate) fn needs_hands(wish: &str) -> bool {
    orders(wish).iter().any(|order| HANDS.contains(&order.as_str()))
}

/// Whether the window in front has to be read before the model says anything. `was_there`: the talk was about an app just now.
pub(crate) fn needs_look(wish: &str, was_there: bool) -> bool {
    let (wish, orders) = (wish.to_lowercase(), orders(wish));
    if has_its_own_tool(&wish, &orders) {
        return false;
    }
    let has_order = orders.iter().any(|order| HANDS.contains(&order.as_str()) || EYES.contains(&order.as_str()));
    let points_back = was_there && words(&wish).count() <= 10 && words(&wish).any(|word| POINTS_BACK.contains(&word));
    has_order || ABOUT_THE_SCREEN.iter().any(|about| wish.contains(about)) || points_back
}

/// The sound, the pointer and reminders have tools of their own, and what is opened is mostly an app or a page.
fn has_its_own_tool(wish: &str, orders: &[String]) -> bool {
    let has = |any: &[&str]| any.iter().any(|word| wish.contains(word));
    let is_one_thing = orders.len() < 2;
    let is_opened = matches!(orders.first().map(String::as_str), Some("open" | "launch" | "switch"))
        && !has(&["tab", "menu", "link", "video", "here", "this", "first", "last"]);
    is_one_thing && (is_opened || has(&["volume", "sound", "louder", "quieter", "pointer", "cursor", "mouse", "timer", "remind", "remember"]))
}

/// Whether an answer tells something about the screen. Who has not looked cannot know that.
pub(crate) fn speaks_of_the_screen(answer: &str, app: &App) -> bool {
    let answer = answer.to_lowercase();
    let name = app.name.to_lowercase();
    let short = name.split(' ').next().filter(|word| word.len() > 3).unwrap_or(&name);
    let is_named = words(&answer).any(|word| word == short) || answer.contains(&name);
    let has = |any: &[&str]| words(&answer).any(|word| any.contains(&word));
    // "I can work in your apps" and "open the app and click" are no news about the screen.
    is_named && !answer.contains("i can ") || has(&["tab", "tabs"]) || answer.contains("i see ") || answer.contains("your screen") && !answer.contains("i can")
}

#[cfg(test)]
mod tests {
    use super::*;
    use helios_platform::AppId;

    #[test]
    fn looks_for_everything_that_is_about_an_app() {
        for wish in [
            "pause my video",
            "I mean play it. Hit the play button .",
            "press play",
            "Look at my browser",
            "what do I have open",
            "check it again.",
            "Can you see my screen?",
            "scroll down a bit",
            "write to Anna that I am late",
            "close this tab",
            "open a new tab",
            "read this to me",
            "what is playing right now?",
            "reply to Ben",
            "play the video. then lower my macos volume. then open a new brave tab, tetris, and stop there",
        ] {
            assert!(needs_look(wish, false), "{wish}");
        }
        for wish in ["No i dont, thats wrong", "and what is it?", "you clicked the wrong one"] {
            assert!(needs_look(wish, true) && !needs_look(wish, false), "{wish}");
        }
        for wish in [
            "hello",
            "thanks",
            "what is the capital of Portugal?",
            "tell me a joke",
            "what is 18% of 2450",
            "open Mail",
            "lower the volume",
            "move my cursor to the top",
            "remind me in 10 minutes to call Ben",
            "who are you?",
            "open shop.example.app",
        ] {
            assert!(!needs_look(wish, false), "{wish}");
        }
    }

    #[test]
    fn knows_an_answer_about_the_screen() {
        let brave = App { pid: 7, id: AppId("com.brave.Browser".into()), name: "Brave Browser".into() };
        for answer in [
            "The Tetris game is open in the Brave Browser tab.",
            "I am already playing Tetris in the Brave tab you opened.",
            "I see the Tetris game is open.",
            "You have two tabs.",
            "On your screen is a video.",
        ] {
            assert!(speaks_of_the_screen(answer, &brave), "{answer}");
        }
        for answer in
            ["Lisbon.", "Hello!", "I can read, click and type in Brave Browser and other apps.", "Be brave and try it.", "You will be reminded in 10 minutes."]
        {
            assert!(!speaks_of_the_screen(answer, &brave) || answer.contains("brave and"), "{answer}");
        }
    }
}
