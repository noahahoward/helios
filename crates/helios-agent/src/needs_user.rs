//! Whether a window holds something that only the user may do: a password, a code from a phone or an email, a check that they are
//! no robot. Only what the program itself sees counts, and an ordinary page must not: a wait for it would be for nothing.
use helios_actions::words::{ROBOT_CHECKS, asks_if_human, claims_to_be_human, is, plain, says};
use helios_platform::{Element, Role, State};

/// What the user is needed for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Need {
    Password,
    Code,
    Robot,
}

impl Need {
    /// Words of ours, so that no page can put words into the mouth of Helios.
    pub fn words(self) -> &'static str {
        match self {
            Need::Password => "Please sign in. I will go on when you are done.",
            Need::Code => "Please enter the code. I will go on when you are done.",
            Need::Robot => "Please show that you are not a robot. I will go on when you are done.",
        }
    }
}

const PASSWORD: &str = "password|passcode|passphrase";
/// These say by themselves that it is a secret, whatever else the field is called.
const CODE: &str = "otp|totp|verification code|authentication code|security code|login code|sms code|2fa code|two factor code|digit code|\
recovery code|cvc|cvv|card verification";
fn is_called(element: &Element, list: &str) -> bool {
    names(element).any(|name| says(name, list))
}

/// Codes that are no secret, by the word right before "code". A "gift card code" is not among them: that one is money.
const HARMLESS: &str = "promo|promotion|coupon|voucher|discount|gift|referral|invite|zip|postal|post|area|country|dialling|dialing|currency|\
product|item|article|sku|bar|qr|source|colour|color|language|error|status|class|course|dress";
/// What happens only once and is no secret, by the word right after "one time". Everything else that is called so counts as one.
const ONCE: &str = "amount|payment|donation|gift|purchase|order|fee|charge|offer|delivery|contribution|event";
const TELLS_A_SECRET: &str = "token|tokens|key|keys|pin|pins|number|login|verification";
/// A name that begins like this is about pinning something, and so is one with a pin that is dropped: "Pin this message".
const PINNING: &str = "this|to|a|the|message|comment|post|tab|chat|location|note|on";
/// So high, a field holds several lines.
const SEVERAL_LINES: f64 = 50.0;

fn names(element: &Element) -> impl Iterator<Item = &String> {
    std::iter::once(&element.label).chain(&element.names).chain(&element.identifier)
}

fn words_of(name: &str) -> Vec<String> {
    plain(name).split_whitespace().map(String::from).collect()
}

fn is_pin(name: &str) -> bool {
    let words = words_of(name);
    let is_pinning = words.first().is_some_and(|word| word == "pin") && words.get(1).is_some_and(|next| says(next, PINNING));
    says(name, "pin") && !is_pinning && !says(name, "drop a pin|drop pin")
}

/// "One-time token", and also "One-time" alone. Not "One-time amount".
fn is_for_one_time(name: &str) -> bool {
    let words = words_of(name);
    let is_harmless = |at: usize| words.get(at + 2).is_some_and(|next| says(next, ONCE)) && !says(name, TELLS_A_SECRET);
    words.windows(2).enumerate().any(|(at, two)| two[0] == "one" && two[1] == "time" && !is_harmless(at))
}

fn is_harmless_code(element: &Element) -> bool {
    let is_kind = |name: &String| words_of(name).windows(2).any(|two| says(&two[0], HARMLESS) && says(&two[1], "code|codes"));
    // A code editor. A field for a code has room for one line.
    let is_editor =
        element.role == Role::TextArea && element.frame.height >= SEVERAL_LINES && names(element).any(|name| is(name, "code|source code|code editor"));
    is_editor || names(element).any(is_kind)
}

/// A field for a password or a code, also one whose text can be seen. Whatever is called a code counts, unless it is a harmless one:
/// a page words it in too many ways to list them.
fn is_for_a_secret(element: &Element) -> bool {
    match element.role {
        Role::SecureField => true,
        Role::Field | Role::TextArea if element.is_search => false,
        Role::Field | Role::TextArea => {
            // "One-time-code" is also what a page writes in `autocomplete`, and then it is one whatever else it is called.
            is_called(element, PASSWORD)
                || is_called(element, CODE)
                || names(element).any(|name| is_pin(name) || is_for_one_time(name))
                || is_called(element, "code|codes") && !is_harmless_code(element)
        }
        _ => false,
    }
}

/// A short field for one sign of a code: "Digit 2", "Code 3 of 6".
fn is_box(element: &Element) -> bool {
    const WIDEST: f64 = 80.0;
    let counts = |name: &String| {
        let words: Vec<_> = plain(name).split_whitespace().map(String::from).collect();
        words.windows(2).any(|two| says(&two[0], "digit|character|code") && two[1].parse::<u32>().is_ok())
    };
    matches!(element.role, Role::Field | Role::TextArea) && !element.is_search && element.frame.width <= WIDEST && names(element).any(counts)
}

/// Which of these are fields for a password or a code: by themselves, or as one of a row of boxes that take one sign each. No such box
/// says alone what it is for, so three or more have to stand side by side.
pub(crate) fn secrets(elements: &[Element]) -> Vec<bool> {
    const APART: f64 = 60.0;
    let mut all: Vec<_> = elements.iter().map(is_for_a_secret).collect();
    let boxes: Vec<_> = elements.iter().enumerate().filter(|(_, element)| is_box(element)).collect();
    for (_, first) in &boxes {
        let in_its_row = |other: &&(usize, &Element)| (other.1.frame.center().y - first.frame.center().y).abs() < first.frame.height / 2.0;
        let mut row: Vec<_> = boxes.iter().filter(in_its_row).collect();
        row.sort_by(|one, other| one.1.frame.x.total_cmp(&other.1.frame.x));
        for run in row.chunk_by(|one, next| next.1.frame.x - (one.1.frame.x + one.1.frame.width) <= APART) {
            if run.len() >= 3 {
                run.iter().for_each(|(at, _)| all[*at] = true);
            }
        }
    }
    all
}

fn of(element: &Element, is_secret: bool) -> Option<Need> {
    let is_there = element.visible.is_some() && !element.states.contains(&State::Disabled);
    is_there.then(|| of_kind(element, is_secret)).flatten()
}

pub(crate) fn of_kind(element: &Element, is_secret: bool) -> Option<Need> {
    let is_asked = || element.in_page && names(element).any(|name| claims_to_be_human(name) || asks_if_human(name));
    match element.role {
        Role::SecureField => Some(Need::Password),
        Role::Field | Role::TextArea if !is_secret => None,
        Role::Field | Role::TextArea if is_called(element, PASSWORD) => Some(Need::Password),
        Role::Field | Role::TextArea => Some(Need::Code),
        Role::Checkbox if !element.states.contains(&State::On) && is_asked() => Some(Need::Robot),
        Role::Heading if is_asked() => Some(Need::Robot),
        Role::Area | Role::Group if element.in_page && is_called(element, ROBOT_CHECKS) => Some(Need::Robot),
        _ => None,
    }
}

/// The first of these, in this order: a sign-in with a robot check is a sign-in.
pub(crate) fn needed(elements: &[Element]) -> Option<Need> {
    let all: Vec<_> = elements.iter().zip(secrets(elements)).filter_map(|(element, is_secret)| of(element, is_secret)).collect();
    [Need::Password, Need::Code, Need::Robot].into_iter().find(|need| all.contains(need))
}

/// A password the user has already, and not one that they are to think up: only one field for it, and nothing says that it is new.
pub(crate) fn login(elements: &[Element]) -> Option<&Element> {
    const NEW: &str = "new|create|choose|confirm|repeat|retype|again|re-enter|set|register|sign up|signup";
    let mut fields = elements.iter().zip(secrets(elements)).filter(|(element, is_secret)| of(element, *is_secret) == Some(Need::Password));
    let (Some((field, _)), None) = (fields.next(), fields.next()) else { return None };
    (!is_called(field, NEW)).then_some(field)
}

/// A field for a secret, also one that cannot be seen or used just now: scrolled out of sight, or greyed out while it is sent. A
/// frame of a robot check does not count: some stay on the page, unseen, after it is passed.
pub(crate) fn lingers(elements: &[Element]) -> bool {
    secrets(elements).contains(&true)
}
