//! Taking back what was typed over, with a pretended screen.
use super::*;

const OLD: &str = "Dear Kowalski,\nthe  old letter.\n";

fn types(text: &str) -> String {
    format!(r#"{{"say":"","do":"type","on":"e1","text":"{text}","replace":true,"expect":""}}"#)
}
fn body(value: &str) -> Vec<Element> {
    vec![Element { value: Some(value.into()), ..control(Role::TextArea, "Body", 0) }]
}
fn holds(b: &Bench, name: &str) -> String {
    b.screen.world().find(name).unwrap().value.clone().unwrap_or_default()
}
/// Says yes on every card.
fn allows(b: &Bench) {
    let approvals = b.approvals.clone();
    b.approvals.on_change(move || {
        if let Some(card) = approvals.card() {
            let approvals = approvals.clone();
            thread::spawn(move || {
                approvals.shown(card.number);
                thread::sleep(helios_core::tunables::ALLOW_WAITS + Duration::from_millis(50));
                approvals.answer(card.number, approval::Answer::Once);
            });
        }
    });
}
/// A bench on which "write hello" has replaced what stood in the one field.
fn typed_over(name: &str, field: Vec<Element>, more: &[&str]) -> Bench {
    let (first, then) = (types("hello"), says("Written."));
    let b = Bench::new(name, field, &[&[USE, &first, &then], more].concat());
    b.screen.world().cuts = true;
    allows(&b);
    b.ask("write hello");
    b
}
/// The words went to the model, which has answered as often as it was asked.
fn goes_to_the_model(b: &Bench, words: &str) {
    let asked = b.asked().len();
    b.ask(words);
    assert!(b.asked().len() > asked, "{words}");
}
fn says_so(end: &Phase, words: &str) {
    assert!(end.text().contains(words), "{end:?}");
}

#[test]
fn undo_that_puts_the_whole_old_text_back_without_a_model() {
    let long = format!("{OLD}{}", "a  long line with gaps\n".repeat(40));
    let b = typed_over("back", body(&long), &[]);
    assert_eq!(holds(&b, "Body"), "hello");
    let asked = b.asked().len();
    let end = b.last("undo that");
    assert!(matches!(end, Phase::Done(_)), "{end:?}");
    says_so(&end, "what I typed");
    assert_eq!((holds(&b, "Body"), b.asked().len()), (long, asked), "exactly, and no model was asked");
    assert!(!end.text().contains("Kowalski") && !lock(&b.answers.talk).turns.last().unwrap().answer.contains("Kowalski"));
}

#[test]
fn an_empty_field_is_emptied_again() {
    let b = typed_over("empty", body(""), &[]);
    assert!(matches!(b.last("put my text back"), Phase::Done(_)));
    assert_eq!(holds(&b, "Body"), "");
}

#[test]
fn what_the_user_has_changed_since_is_left_alone() {
    let b = typed_over("changed", body(OLD), &[]);
    b.screen.world().find("Body").unwrap().value = Some("hello ".into());
    let end = b.last("take back what you typed");
    says_so(&end, "has changed");
    assert_eq!(holds(&b, "Body"), "hello ");
}

/// The card may be open for minutes, and the user writes on.
#[test]
fn what_changes_while_the_card_is_open_is_left_alone() {
    let b = typed_over("card", body(OLD), &[]);
    b.approvals.ask_always_if(|| true);
    let (approvals, screen) = (b.approvals.clone(), b.screen.clone());
    b.approvals.on_change(move || {
        if let Some(card) = approvals.card() {
            let (approvals, screen) = (approvals.clone(), screen.clone());
            thread::spawn(move || {
                screen.world().find("Body").unwrap().value = Some("hello and more".into());
                approvals.shown(card.number);
                thread::sleep(helios_core::tunables::ALLOW_WAITS + Duration::from_millis(50));
                assert!(approvals.answer(card.number, approval::Answer::Once));
            });
        }
    });
    let end = b.last("undo that");
    assert!(matches!(end, Phase::NotDone(_)), "{end:?}");
    assert_eq!(holds(&b, "Body"), "hello and more");
}

#[test]
fn another_window_has_no_such_field() {
    let b = typed_over("window", body(OLD), &[]);
    b.screen.world().window_mark = 2;
    says_so(&b.last("undo that"), "not there");
    assert_eq!(holds(&b, "Body"), "hello");
}

#[test]
fn what_was_sent_cannot_be_taken_back() {
    let sends = types("hello\\n");
    let field = vec![control(Role::Field, "Message", 0)];
    let b = Bench::new("sent", field, &[USE, &sends, &says("Sent.")]);
    allows(&b);
    b.ask("send hello");
    says_so(&b.last("undo that"), "cannot");
}

/// Nothing of these is remembered, so "undo that" goes to the model like any other sentence.
#[test]
fn secrets_and_very_long_texts_are_not_remembered() {
    let long = "x".repeat(20_001);
    for (name, field) in [
        ("long", body(&long)),
        ("secret-name", vec![Element { value: Some("1234".into()), ..control(Role::Field, "Verification code", 0) }]),
        ("secret-text", body("card 4111 1111 1111 1111")),
    ] {
        let b = typed_over(name, field, &["no", "no", "no", "no", "no", "no"]);
        goes_to_the_model(&b, "undo that");
        goes_to_the_model(&b, "put my text back");
    }
}

#[test]
fn deleting_the_history_and_time_forget_it() {
    let b = typed_over("forgotten", body(OLD), &["no", "no", "no"]);
    b.answers.forget();
    goes_to_the_model(&b, "put my text back");
    assert_eq!(holds(&b, "Body"), "hello");

    let b = Bench::new("expired", body(OLD), &[USE, &types("hello"), &says("Written."), "no", "no", "no"]);
    b.answers.screen.as_ref().unwrap().hand.typed_over.keeps_for(Duration::from_millis(50));
    b.ask("write hello");
    thread::sleep(Duration::from_millis(200));
    assert!(b.answers.screen.as_ref().unwrap().hand.typed_over.is_empty(), "erased, and not only refused");
    goes_to_the_model(&b, "put my text back");
}

/// A bare "undo that" is about what was done last. Who names the text means it also later.
#[test]
fn a_bare_undo_that_is_only_about_the_step_before() {
    let b = typed_over("later", body(OLD), &[&says("Hi."), "no", "no", "no"]);
    b.ask("say hi");
    goes_to_the_model(&b, "undo that");
    assert_eq!(holds(&b, "Body"), "hello");
    assert!(matches!(b.last("put my text back"), Phase::Done(_)));
    assert_eq!(holds(&b, "Body"), OLD);
}

/// Without a way to set a text, it is typed. A line break typed as a key could send it, so that is not done.
#[test]
fn a_restore_never_presses_the_return_key() {
    let b = typed_over("keys", body(OLD), &[]);
    b.screen.world().only_keys = true;
    b.input.log();
    let end = b.last("undo that");
    assert!(matches!(end, Phase::NotDone(_)), "{end:?}");
    assert!(b.input.log().is_empty() && holds(&b, "Body") == "hello");
}

/// A file that was changed after the typing is what "undo that" is about. The text is still there for whoever names it.
#[test]
fn a_newer_change_to_files_comes_first() {
    let b = typed_over("files", body(OLD), &["no", "no", "no"]);
    *lock(&b.answers.changed_at) = Some(Instant::now());
    goes_to_the_model(&b, "undo that");
    assert_eq!(holds(&b, "Body"), "hello");
}

fn is_called(b: &Bench, title: &str) {
    b.screen.world().tree.window.as_mut().unwrap().title = title.into();
}
/// "hello" or a short word is written into the one field of a window with this title, which then has another one.
fn then_titled(name: &str, text: &str, title: &str, now: &str) -> (Bench, Phase) {
    let b = Bench::new(name, body(""), &[USE, &types(text), &says("Written.")]);
    allows(&b);
    is_called(&b, title);
    b.ask("write it");
    is_called(&b, now);
    let end = b.last("undo that");
    (b, end)
}

/// The field is called the same in every conversation, and holds the same in many.
#[test]
fn another_conversation_in_the_same_window_is_left_alone() {
    let (b, end) = then_titled("conversation", "hello", "Anna", "Bert");
    says_so(&end, "changed nothing");
    assert_eq!(holds(&b, "Body"), "hello");
}

#[test]
fn a_clock_or_a_number_of_messages_makes_no_other_conversation() {
    let (b, end) = then_titled("clock", "hi", "(2) Anna 10:41", "(5) Anna 10:42");
    assert!(matches!(end, Phase::Done(_)), "{end:?}");
    assert_eq!(holds(&b, "Body"), "");
}

/// So little text says nothing about where it stands.
#[test]
fn a_short_text_in_an_untitled_window_is_left_alone() {
    let (b, end) = then_titled("untitled", "hi", "", "");
    says_so(&end, "changed nothing");
    assert_eq!(holds(&b, "Body"), "hi");
    let (b, end) = then_titled("untitled-long", "hello", "", "");
    assert!(matches!(end, Phase::Done(_)), "{end:?}");
    assert_eq!(holds(&b, "Body"), "");
}

#[test]
fn a_field_with_other_things_around_it_is_another_one() {
    let b = typed_over("around", body(OLD), &[]);
    b.screen.world().find("Body").unwrap().around = "window/group/group".into();
    says_so(&b.last("undo that"), "not there");
    assert_eq!(holds(&b, "Body"), "hello");
}

#[test]
fn a_window_that_cannot_be_read_well_is_left_alone() {
    let b = typed_over("unsure", body(OLD), &[]);
    b.screen.world().tree.is_unsure = true;
    says_so(&b.last("undo that"), "changed nothing");
    assert_eq!(holds(&b, "Body"), "hello");
}

#[test]
fn another_conversation_opened_while_the_card_is_open_is_left_alone() {
    let b = typed_over("card-conversation", body(OLD), &[]);
    b.approvals.ask_always_if(|| true);
    let (approvals, screen) = (b.approvals.clone(), b.screen.clone());
    b.approvals.on_change(move || {
        if let Some(card) = approvals.card() {
            let (approvals, screen) = (approvals.clone(), screen.clone());
            thread::spawn(move || {
                screen.world().tree.window.as_mut().unwrap().title = "Bert".into();
                approvals.shown(card.number);
                thread::sleep(helios_core::tunables::ALLOW_WAITS + Duration::from_millis(50));
                approvals.answer(card.number, approval::Answer::Once);
            });
        }
    });
    let end = b.last("undo that");
    assert!(matches!(end, Phase::NotDone(_)), "{end:?}");
    assert_eq!(holds(&b, "Body"), "hello");
}

/// Also a field that only `needs_user` holds for a secret's: its window closes once it is filled.
#[test]
fn what_was_typed_into_a_field_for_a_code_is_not_remembered() {
    let b = typed_over("code-field", vec![control(Role::TextArea, "Code", 0)], &["no", "no", "no"]);
    assert_eq!(holds(&b, "Code"), "hello");
    assert!(b.answers.screen.as_ref().unwrap().hand.typed_over.is_empty());
}

/// A page of a browser: what stands there was read by Helios, so writing it somewhere else is asked about. Back into the field it came from it tells nobody
/// anything new.
#[test]
fn the_users_own_text_goes_back_into_its_field_of_a_page_without_a_question() {
    let old = "Kowalski brings the tent and the stove";
    let page = || {
        let of = |label: &str, value: &str, place| Element {
            in_page: true,
            page: "https://trip.example/list".into(),
            value: Some(value.into()),
            ..control(Role::TextArea, label, place)
        };
        vec![of("Packing list", old, 0), of("Comment", "", 1)]
    };
    let b = browser("back-page", "Trip - Brave", page(), &[USE_BRAVE, &types("hello"), &says("Written.")]);
    allows(&b);
    b.screen.takes_keys_of(&b.input);
    b.last("replace the packing list with hello");
    assert_eq!(holds(&b, "Packing list"), "hello");
    let (cards, seen) = (b.approvals.clone(), Arc::new(Mutex::new(vec![])));
    let asked = seen.clone();
    b.approvals.on_change(move || {
        if let Some(card) = cards.card() {
            lock(&asked).push(card.number);
            let cards = cards.clone();
            thread::spawn(move || cards.answer(card.number, approval::Answer::No));
        }
    });
    let end = b.last("undo that");
    assert!(matches!(end, Phase::Done(_)), "{end:?}");
    assert_eq!((holds(&b, "Packing list").as_str(), lock(&seen).len()), (old, 0));
    // Once they are gone from the page, a model that writes them into another field of it is asked about them.
    let write = format!(r#"{{"say":"","do":"type","on":"e2","text":"{}","replace":true,"expect":""}}"#, old);
    let b = browser("back-elsewhere", "Trip - Brave", page(), &[USE_BRAVE, &types("hello"), &says("Written."), USE_BRAVE, &write, &says("No.")]);
    allows(&b);
    b.screen.takes_keys_of(&b.input);
    b.last("replace the packing list with hello");
    let (cards, seen) = (b.approvals.clone(), Arc::new(Mutex::new(vec![])));
    let asked = seen.clone();
    b.approvals.on_change(move || {
        if let Some(card) = cards.card() {
            lock(&asked).push(card.number);
            let cards = cards.clone();
            thread::spawn(move || cards.answer(card.number, approval::Answer::No));
        }
    });
    b.last("fill in the comment");
    assert_eq!((holds(&b, "Comment").as_str(), lock(&seen).is_empty()), ("", false));
}

/// Several lines go back whole as well, each new line with shift+return. The rules cannot know that and ask, as for every line break in a page.
#[test]
fn several_lines_go_back_into_an_editor_of_a_page() {
    let old = "Dear Ada,\n\nthe tent is packed.";
    let field = Element { in_page: true, page: "https://mail.example/new".into(), value: Some(old.into()), ..control(Role::TextArea, "Message", 0) };
    let b = browser("back-lines", "New mail - Brave", vec![field], &[USE_BRAVE, &types("hello"), &says("Written.")]);
    allows(&b);
    b.screen.takes_keys_of(&b.input);
    b.last("replace the message with hello");
    assert_eq!(holds(&b, "Message"), "hello");
    b.input.log();
    let end = b.last("undo that");
    assert!(matches!(end, Phase::Done(_)), "{end:?}");
    assert_eq!(holds(&b, "Message"), old);
    let log = b.input.log();
    let returns: Vec<_> = log.iter().enumerate().filter(|(_, line)| *line == "return down").map(|(at, _)| log[at - 1].as_str()).collect();
    assert_eq!(returns, ["shift down", "shift down"], "never return alone: {log:?}");
}
