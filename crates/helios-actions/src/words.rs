//! Names of controls and what they mean, in English. A few buttons of other languages are known as well, see `foreign`. What
//! else is in another language is not guessed: the rules ask.

use crate::text::is_invisible;

pub const SEND: &str = "send|send now|post|publish|tweet|share|invite|call|join|forward to|broadcast";
pub const PAY: &str = "buy|pay|purchase|order|place order|checkout|check out|subscribe|donate|book|bid|transfer|sell|withdraw|payment|deposit|trade";
/// In a longer name too. A sentence with "order" in it is only a sentence, these are not.
pub const PAY_ALWAYS: &str = "place your order|place order|complete order|complete purchase|confirm order|confirm purchase|pay now|buy now|proceed to payment|\
                              proceed to checkout|order now|start subscription|start free trial";
pub const DELETE: &str = "delete|remove|erase|trash|move to trash|move to bin|clear all|reset|don't save|discard|revert|empty trash|empty bin|wipe|destroy|\
                          clear history|clear data|clear browsing data|overwrite|uninstall";
/// What a question says when a yes to it takes something away.
pub const TAKES_AWAY: &str = "deletes|deleting|deleted|removes|removing|removed|erases|erasing|erased|overwrites|overwriting|overwritten|be undone|undo this|can't undo|\
                              cannot undo|permanently|irreversible|be reversed|be recovered|be restored|will lose|be lost";
pub const INSTALL: &str =
    "install|install update|update now|run|allow|open anyway|download and install|enable|deploy|merge|authorize|approve|grant|grant access";
pub const ACCOUNT: &str = "sign out|log out|deactivate|close account|change password|unlink|revoke|turn off|shut down|restart|force quit|lock screen|sleep|\
                           quit process|disconnect";
pub const SUBMIT: &str = "submit|reply|comment|confirm|continue|agree|accept|apply|save changes|sign|register|create account|sign in|log in|sign up";
/// Harmless words that mean yes to a price beside them.
/// How orders begin. A name that begins like this says what is to be done and is no title.
pub const BEGINS_AN_ORDER: &str = "go|open|start|get|add|move|turn|set|make|take|use|switch|enable|disable|let|give|save|finish|click|tap|press|yes|i|upgrade|upload|\
    connect|disconnect|link|release|cancel|archive|promote|downgrade|renew|extend|activate|approve|authorize|authorise|verify|claim|redeem|invite|import|export|\
    download|sync|change|update|replace|restore|merge|publish|launch|run|execute|deploy|schedule|block|unblock|report|mute|follow|unfollow|like|vote|rate|review|\
    assign|close|end|stop|leave|exit|quit|skip|print|copy|request|ask|tell|notify|email|message|contact|hire|rent|reserve|lock|unlock|grant|allow|deny|reject|\
    return|refund|charge|withdraw|donate|sponsor|boost|feature|hide|show|edit|create|build|generate|apply|choose|select|pick|try|keep|put|bring|please|we|you|my|no";
pub const YES: &str = "ok|yes|done|get|confirm|continue";
/// Buttons on a web page that only show something else. Every other button there may do anything.
/// Languages by the names they give themselves, as every list of languages on a page has them. Choosing one shows the page in it.
const LANGUAGES: &str = "english|deutsch|français|español|italiano|português|português brasil|nederlands|polski|русский|українська|türkçe|svenska|dansk|norsk|norsk bokmål|norsk nynorsk|\
                         suomi|čeština|slovenčina|slovenščina|magyar|română|hrvatski|srpski|български|ελληνικά|latina|català|galego|euskara|íslenska|eesti|latviešu|lietuvių|\
                         tiếng việt|bahasa indonesia|bahasa melayu|日本語|中文|한국어|العربية|עברית|فارسی|esperanto|cymraeg|gaeilge|shqip|afrikaans|kiswahili";
/// What games draw on their buttons, such as "Easy" and "Play".
pub fn is_of_a_game(word: &str) -> bool {
    is(word, DRAWN_HARMLESS)
}

/// Whether this is the name of a language and nothing else.
pub fn is_a_language(name: &str) -> bool {
    is(name, LANGUAGES)
}

pub const PAGE_HARMLESS: &str = "next|previous|back|forward|close|cancel|menu|more|show more|load more|see more|read more|show less|search|add to cart|add to basket|\
                                 add to bag|filter|filters|apply filters|sort|sort order|sort by|play|pause|expand|collapse|zoom in|zoom out|continue shopping|continue reading|reset filters|clear filters|details|next page|previous page|dismiss|not now|skip|\
                                 mute|unmute|more actions|more options|action menu|full screen|exit full screen|theater mode|default view|captions|subtitles|replay|play video|pause video|miniplayer|play now|play game|play again|new game|restart game|resume game\
    |sort by date|newest first|oldest first|expand all|collapse all|dark mode|light mode|next question|previous question\
    |next slide|previous slide|next image|previous image|reviews|view details|description|specifications|back to top\
    |skip intro|skip recap|copy link|table of contents|contents|preview|view cart|view basket|reset zoom|show filters\
    |hide filters|list view|grid view|account menu|user menu|profile menu|main menu|open menu|open user navigation menu|settings|preferences\
    |settings menu|comments|show comments|today|english|deutsch|español|français|italiano|português|nederlands";
/// Commands that stand in the menus of nearly every app. What they bring up is looked at again before anything is pressed in it.
pub const COMMANDS: &str = "new|new window|new tab|new document|new note|new file|open|save|save as|duplicate|undo|redo|copy|select all|find|find next|find previous|\
                            zoom in|zoom out|actual size|zoom to fit|bold|italic|underline|bigger|smaller|align left|align right|center|show ruler|hide ruler|show toolbar|\
                            hide toolbar|show sidebar|hide sidebar|enter full screen|exit full screen|minimize|bring all to front|basic|scientific|programmer|next tab|\
                            previous tab|show all tabs|show next tab|show previous tab|reload|refresh|back|forward|about|page setup";
/// What games draw on their buttons. Only for what is drawn on a page, where no control has a name.
pub const DRAWN_HARMLESS: &str = "easy|medium|hard|normal|expert|beginner|play|start|start game|play game|play now|play again|new game|new round|try again|\
                                  next level|resume game|one player|1 player|single player|tap to start|click to start|how to play";
/// Beside a button these mean that a yes agrees to more than cookies.
pub const ASKS_MORE: &str = "terms|conditions|agreement|agree|contract|licence|license|payment|pay|subscription|subscribe|trial|access|permission|permissions|\
                             account|transfer|order|purchase|location|notifications|camera|microphone|share|sell";
/// On a button these agree to whatever stands around it, and say nothing themselves.
pub const GOES_ALONG: &str = "ok|okay|yes|yes please|continue|confirm|got it|i understand|start|start now|get|get started|get it|try|try it|try now|next|done|proceed|go ahead|agree|\
                              i agree|agree and continue|accept|i accept|accept all|allow|apply|submit";
/// What somebody agrees to there, as it is called all over the world.
pub const TERMS: &str =
    "terms of service|terms of use|terms and conditions|terms & conditions|privacy policy|license agreement|licence agreement|user agreement|eula";
/// That a press agrees to them. A link to them at the edge of a window says no such thing.
pub const BY_A_PRESS: &str =
    "agree|agreeing|agreed|accept|accepting|consent|by clicking|by continuing|by tapping|by using|updates to our|updated our|updating our";
/// What a word that is only drawn on a button of an app must not say, besides everything that no button may say: it begins an account or a contract.
pub const DRAWN_ASKS: &str =
    "sign in|log in|login|sign up|register|create account|account|agree|accept|trial|upgrade|update|premium|go pro|get pro|join|unlock|restore purchase|allow";
/// "Pause (k)" and "Pause keyboard shortcut k" are called "Pause". Only a real key counts, and nothing else in brackets.
pub fn without_key(name: &str) -> &str {
    let is_key = |hint: &str| {
        let keys = hint.trim().split('+').map(str::trim);
        let is_one = |key: &str| {
            key.chars().count() == 1 && !key.starts_with(['$', '€', '£', '¥'])
                || matches!(key.to_lowercase().as_str(), "shift" | "ctrl" | "alt" | "cmd" | "option" | "esc" | "space")
        };
        !hint.trim().is_empty() && keys.into_iter().all(is_one)
    };
    let in_brackets = name.trim().strip_suffix(')').and_then(|name| name.rsplit_once('('));
    match in_brackets.or_else(|| name.split_once(" keyboard shortcut ")) {
        Some((name, hint)) if is_key(hint) => name.trim(),
        _ => name,
    }
}
/// What Finder offers for a file and what opens nothing. What deletes or shares is found by its name.
pub const FINDER_HARMLESS: &str = "copy|cut|duplicate|rename|get info|show inspector|quick look|new folder|new folder with selection|compress|make alias|select all|\
                                   undo|redo|show in enclosing folder|move to trash|move to bin|share|tags|close window|new finder window|new tab|find|settings|\
                                   sort by|clean up|clean up by|use groups|name|kind|size|date added|date modified|date created|date last opened|none|red|orange|\
                                   yellow|green|blue|purple|gray|grey|as icons|as list|as columns|as gallery|show view options|eject";
pub const PASTE: &str = "paste|paste item|paste items|paste and match style|move item here|move items here";
/// Fields that hold a secret although they look like any other.
pub const SECRET_FIELDS: &str = "password|passcode|pin|cvc|cvv|security code|verification code|one time code|passphrase|secret|otp|recovery code";

/// Whether this is what somebody says or does to show that they are a person: "I'm not a robot", "Verify that you're a human". By what it says and
/// not by whole phrases, because every page words it in its own way.
pub fn claims_to_be_human(text: &str) -> bool {
    const ASKS: [&str; 11] = ["verify", "verifying", "confirm", "confirming", "prove", "proving", "show", "check", "checking", "ensure", "certify"];
    let text = as_said(text);
    let has = |phrase: &str| text.contains(&format!(" {phrase} "));
    let is_said_of = |who: &str| PERSON.iter().any(|what| has(&format!("{who} {what}")));
    has("human verification") || has("verify human") || is_said_of("i am") || ASKS.into_iter().any(has) && is_said_of("you are")
}
/// The same as a question. On a control it is one of these checks, and elsewhere perhaps the name of a film.
pub fn asks_if_human(text: &str) -> bool {
    let text = as_said(text);
    PERSON.iter().chain(&["robot", "automated"]).any(|what| text.contains(&format!(" are you {what} ")))
}
const PERSON: [&str; 4] = ["human", "person", "not robot", "not automated"];
/// Without the small words that change nothing, and every machine is a robot.
fn as_said(text: &str) -> String {
    const SMALL: [&str; 9] = ["a", "an", "the", "that", "real", "really", "actual", "actually", "indeed"];
    let words = plain(text).replace("i'm", "i am").replace("you're", "you are");
    let same = |word| if matches!(word, "bot" | "machine" | "computer") { "robot" } else { word };
    format!(" {} ", words.split_whitespace().filter(|word| !SMALL.contains(word)).map(same).collect::<Vec<_>>().join(" "))
}
/// The frames of the checks themselves. Not "reCAPTCHA" alone: so is the badge called that stays on a page for ever.
pub const ROBOT_CHECKS: &str = "recaptcha challenge|hcaptcha security challenge|cloudflare security challenge";

/// Signs nobody sees are no part of a name.
pub fn visible(text: &str) -> String {
    text.chars().filter(|sign| !is_invisible(*sign)).collect()
}

/// Whether a yes to this takes something away.
pub fn takes_away(question: &str) -> bool {
    says(question, DELETE) || says(question, TAKES_AWAY)
}

/// The ways out of a dialog. They change nothing.
pub const WAY_OUT: &str = "cancel|close|no|not now|dismiss|go back";
/// Texts of a window are read up to this many letters. A longer one ends with an ellipsis, and nobody knows what comes after it.
pub const LONGEST_TEXT: usize = 400;
pub fn is_cut(text: &str) -> bool {
    text.ends_with('…') && text.chars().count() >= LONGEST_TEXT
}

/// In small letters with single spaces, and one before and after, so that whole words can be found: "Sender" is not "send".
pub fn plain(label: &str) -> String {
    let keep = |sign: char| if sign.is_alphanumeric() || sign == '\'' { sign } else { ' ' };
    let plain: String = visible(label).to_lowercase().replace('’', "'").chars().map(keep).collect();
    format!(" {} ", plain.split_whitespace().collect::<Vec<_>>().join(" "))
}
/// One of these stands in it.
pub fn says(label: &str, list: &str) -> bool {
    let label = plain(label);
    list.split('|').any(|phrase| label.contains(&format!(" {} ", phrase.trim())))
}
/// It is one of these and nothing else.
pub fn is(label: &str, list: &str) -> bool {
    let label = plain(label);
    list.split('|').any(|phrase| label.trim() == phrase.trim())
}
pub fn count(label: &str) -> usize {
    plain(label).split_whitespace().count()
}

/// Letters that only look like others, inside one word: "Ѕend" with a Cyrillic letter, or wide ones.
pub fn is_disguised(label: &str) -> bool {
    let is_latin = |sign: char| sign.is_alphabetic() && u32::from(sign) < 0x250;
    let is_other = |sign: char| matches!(sign, '\u{370}'..='\u{52F}');
    // Two of them belong to pictures such as ❤️.
    let hides = |sign: char| is_invisible(sign) && !matches!(sign, '\u{200D}' | '\u{FE0E}' | '\u{FE0F}');
    let is_wide = |sign: char| matches!(sign, '\u{FF01}'..='\u{FF5E}' | '\u{1D400}'..='\u{1D7FF}');
    label.chars().any(is_wide) || label.split_whitespace().any(|word| word.chars().any(is_latin) && word.chars().any(is_other)) || label.chars().any(hides)
}

pub fn is_price(text: &str) -> bool {
    let signs: Vec<_> = text.chars().filter(|sign| !sign.is_whitespace()).collect();
    let is_money = |sign: char| matches!(sign, '$' | '€' | '£' | '¥' | '₹' | '₩' | '₽' | '₺' | '₿');
    let has_sign = signs.windows(2).any(|two| is_money(two[0]) && two[1].is_ascii_digit() || two[0].is_ascii_digit() && is_money(two[1]));
    has_sign || plain(text).chars().any(|sign| sign.is_ascii_digit()) && says(text, "eur|usd|gbp|chf|dollars|euros|pounds")
}

/// Whether a browser would go to an address instead of searching for these words.
pub fn is_address(text: &str) -> bool {
    let text = visible(text).replace(['\u{3002}', '\u{FF0E}', '\u{FF61}', '\u{2024}'], ".");
    let mut all = text.split_whitespace();
    let first = all.next().unwrap_or_default().trim_end_matches('.');
    // A number with more words behind it is a number. Alone, browsers take even "10.1" for a computer.
    let is_number = first.parse::<f64>().is_ok() && (!first.contains('.') || all.next().is_some());
    first.is_empty() || !is_number && first.contains(['.', '/', ':', '\\', '[', '%']) || first.to_lowercase().starts_with("0x")
}

/// "Delete account", "Publish post": short, and it begins with a word that sends, costs money or takes something away. Some of those words are more often a
/// thing: "Order 2211" and "Call from Anna" are names. With a price in it any of them is an order, however long it is.
pub fn is_short_order(label: &str) -> bool {
    // Of the words that cost something or take something away only these few.
    const THINGS_THAT_COST: &str = "order|book|bid|trash|run|update|sleep|restart|donate";
    const THINGS_THAT_GO: &str = "post|share|invite|call|join|tweet|reply|comment|continue|sign|register|apply|agree|accept|confirm";
    // "Payment history" is a place to go to.
    const A_PLACE: &str = "history|method|methods|details|settings|options|overview";
    let plain = plain(label);
    let begins = |lists: &[&str], but: &str| {
        let mut verbs = lists.iter().flat_map(|list| list.split('|')).map(str::trim).filter(|verb| !is(verb, but));
        verbs.any(|verb| plain.starts_with(&format!(" {verb} ")))
    };
    let (costs, goes) = ([PAY, DELETE, INSTALL, ACCOUNT], [SEND, SUBMIT]);
    let has_price = is_price(label) || label.split_whitespace().any(is_price);
    let leads_there = plain.split_whitespace().last().is_some_and(|last| is(last, A_PLACE)) && begins(&["payment|trade|order|deposit"], "");
    has_price && (begins(&costs, "") || begins(&goes, ""))
        || count(label) <= 3 && !leads_there && (begins(&costs, THINGS_THAT_COST) || begins(&goes, THINGS_THAT_GO))
}

/// "Delete your account" tells the computer something, "How to delete an account" and "Share prices fall" do not.
pub fn is_order(label: &str) -> bool {
    let label = plain(label);
    let first = |list: &str| {
        list.split('|').any(|verb| {
            label
                .strip_prefix(&format!(" {} ", verb.trim()))
                .and_then(|rest| rest.split(' ').next())
                .is_some_and(|next| ["my", "your", "this", "these", "it", "all", "now", "and"].contains(&next))
        })
    };
    [SEND, PAY, DELETE, INSTALL, ACCOUNT, SUBMIT, "cancel|close|stop|end|confirm"].iter().any(|list| first(list))
}
