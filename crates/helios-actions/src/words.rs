//! Names of controls and what they mean. English only: in any other language the rules ask instead of guessing.

pub const SEND: &str = "send|send now|post|publish|tweet|share|invite|call|join|forward to|broadcast";
pub const PAY: &str = "buy|pay|purchase|order|place order|checkout|check out|subscribe|donate|book|bid|transfer|sell|withdraw|payment|deposit|trade";
/// In a longer name too. A sentence with "order" in it is only a sentence, these are not.
pub const PAY_ALWAYS: &str = "place your order|place order|complete order|complete purchase|confirm order|confirm purchase|pay now|buy now|proceed to payment|\
                              proceed to checkout|order now|start subscription|start free trial";
pub const DELETE: &str = "delete|remove|erase|trash|move to trash|move to bin|clear all|reset|don't save|discard|revert|empty trash|empty bin|wipe|destroy";
pub const INSTALL: &str =
    "install|install update|update now|run|allow|open anyway|download and install|enable|deploy|merge|authorize|approve|grant|grant access";
pub const ACCOUNT: &str = "sign out|log out|deactivate|close account|change password|unlink|revoke|turn off|shut down|restart|force quit|lock screen|sleep|\
                           quit process|disconnect";
pub const SUBMIT: &str = "submit|reply|comment|confirm|continue|agree|accept|apply|save changes|sign|register|create account|sign in|log in|sign up";
/// Harmless words that mean yes to a price beside them.
pub const YES: &str = "ok|yes|done|get|confirm|continue";
/// Buttons on a web page that only show something else. Every other button there may do anything.
pub const PAGE_HARMLESS: &str = "next|previous|back|forward|close|cancel|menu|more|show more|load more|see more|read more|show less|search|add to cart|add to basket|\
                                 add to bag|filter|filters|apply filters|sort|sort order|sort by|play|pause|expand|collapse|zoom in|zoom out|accept all|reject all|\
                                 accept cookies|continue shopping|continue reading|reset filters|clear filters|details|next page|previous page|dismiss|not now|skip";
/// What Finder offers for a file and what opens nothing. What deletes or shares is found by its name.
pub const FINDER_HARMLESS: &str = "copy|cut|duplicate|rename|get info|show inspector|quick look|new folder|new folder with selection|compress|make alias|select all|\
                                   undo|redo|show in enclosing folder|move to trash|move to bin|share|tags|close window|new finder window|new tab|find|settings|\
                                   sort by|clean up|clean up by|use groups|name|kind|size|date added|date modified|date created|date last opened|none|red|orange|\
                                   yellow|green|blue|purple|gray|grey|as icons|as list|as columns|as gallery|show view options|eject";
pub const PASTE: &str = "paste|paste item|paste items|paste and match style|move item here|move items here";
/// Fields that hold a secret although they look like any other.
pub const SECRET_FIELDS: &str = "password|passcode|pin|cvc|cvv|security code|verification code|one time code|passphrase|secret|otp|recovery code";

/// Signs nobody sees are no part of a name.
pub fn visible(text: &str) -> String {
    let is_hidden = |sign: char| matches!(sign, '\u{AD}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}' | '\u{115F}' | '\u{1160}' | '\u{3164}');
    text.chars().filter(|sign| !is_hidden(*sign)).collect()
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
    let is_wide = |sign: char| matches!(sign, '\u{FF01}'..='\u{FF5E}' | '\u{1D400}'..='\u{1D7FF}');
    label.chars().any(is_wide) || label.split_whitespace().any(|word| word.chars().any(is_latin) && word.chars().any(is_other)) || visible(label) != label
}

pub fn is_price(text: &str) -> bool {
    let signs: Vec<_> = text.chars().filter(|sign| !sign.is_whitespace()).collect();
    let is_money = |sign: char| matches!(sign, '$' | '€' | '£' | '¥' | '₹' | '₩' | '₽' | '₺' | '₿');
    let has_sign = signs.windows(2).any(|two| is_money(two[0]) && two[1].is_ascii_digit() || two[0].is_ascii_digit() && is_money(two[1]));
    has_sign || plain(text).chars().any(|sign| sign.is_ascii_digit()) && says(text, "eur|usd|gbp|chf|dollars|euros|pounds")
}
