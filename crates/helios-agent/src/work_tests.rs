//! What a plan has to go by: what stood on other pages, notes before a choice, and no number that stands nowhere.
use super::*;

const INBOX: &str = "https://mail.example/inbox";
const FORM: &str = "https://books.example/expense";

fn on(page: &str, elements: Vec<Element>) -> Vec<Element> {
    elements.into_iter().map(|element| Element { in_page: true, page: page.into(), ..element }).collect()
}
fn inbox() -> Vec<Element> {
    on(INBOX, vec![control(Role::Button, "Your invoice 2304", 0), control(Role::Button, "Expense", 1)])
}
fn form() -> Vec<Element> {
    on(FORM, vec![control(Role::Field, "Number", 0), control(Role::Field, "Total", 1), control(Role::Button, "Keep", 2), control(Role::Field, "Notes", 3)])
}
/// The invoice opens below its line, and the form is another page.
fn mail(name: &str, script: &[&str]) -> Bench {
    let b = plans(name, inbox(), script);
    b.screen.on_press("Your invoice 2304", |world| world.tree.elements.extend(on(INBOX, vec![control(Role::Text, "Paper and ink. Total: $254.50", 5)])));
    b.screen.on_press("Expense", |world| {
        world.tree.window.as_mut().unwrap().title = "Expense".into();
        world.tree.elements = form();
    });
    b
}
const OPENS: [&str; 2] = [r#"{"do":"click","label":"Your invoice 2304"}"#, r#"{"do":"click","label":"Expense"}"#];
fn total(text: &str) -> String {
    in_one_go("Filled it in.", &[&format!(r#"{{"do":"type","into":"Total","text":"{text}"}}"#)], "done")
}
fn holds(b: &Bench) -> String {
    b.screen.world().find("Total").and_then(|field| field.value.clone()).unwrap_or_default()
}

/// Seen with two large models: they opened the invoice, went on to the form, and made up the amount there.
#[test]
fn what_stood_on_another_page_is_still_known_in_the_next_round() {
    let b = mail("work-memory", &[&in_one_go("Opened it.", &OPENS, "look"), &total("254.50")]);
    agrees(&b, crate::Answer::Once);
    let end = from_here(&b, "enter the invoice into the expense form");
    let asked = b.asked();
    assert!(!asked[0].contains("other pages"), "nothing was looked at before: {}", asked[0]);
    assert_eq!((holds(&b).as_str(), end), ("254.50", done("Opened it. Filled it in.")));
}

#[test]
fn a_number_that_stands_nowhere_is_not_typed_and_the_second_time_the_user_decides() {
    let opens = in_one_go("Opened it.", &OPENS, "look");
    for (name, answer, kept) in [("work-no", crate::Answer::No, ""), ("work-yes", crate::Answer::Once, "150.00")] {
        let b = mail(name, &[&opens, &total("150.00"), &total("150.00"), &claims("I could not find the amount.", "not done")]);
        let seen = agrees(&b, answer);
        from_here(&b, "enter the invoice into the expense form");
        let asked = b.asked();
        assert!(asked[2].contains("150.00") && asked[2].contains("stands nowhere"), "{name}: {}", asked[2]);
        assert_eq!(holds(&b), kept, "{name}");
        let seen = lock(&seen);
        let card = seen.iter().find(|card| card.assessment.rule == crate::screen::UNSEEN_NUMBER).expect("a card");
        assert!(card.reason().contains("has not seen") && card.typed.as_deref() == Some("150.00"), "{card:?}");
    }
}

/// What the user says, what follows from two numbers that stand there, small counts, and words of any kind are fine, and so is a text of several lines.
#[test]
fn numbers_with_a_source_are_typed_at_once() {
    for (wish, text) in [
        ("enter 150 dollars as the total of the invoice", "150.00"),
        ("enter the invoice into the expense form", "$254.50"),
        ("enter the invoice into the expense form", "254.50 for 3 things"),
        ("enter twice the amount of the invoice", "509"),
        ("enter the invoice into the expense form", "paid in full"),
    ] {
        let b = mail("work-source", &[&in_one_go("Opened it.", &OPENS, "look"), &total(text), &claims("Done.", "done")]);
        let seen = agrees(&b, crate::Answer::Once);
        from_here(&b, wish);
        assert_eq!(holds(&b), text, "{wish}");
        assert!(lock(&seen).iter().all(|card| card.assessment.rule != crate::screen::UNSEEN_NUMBER), "{wish}");
    }
}

/// Which one is the cheapest is not seen at a glance. So the model writes down the numbers before it plans, and only where something has to be compared.
#[test]
fn a_choice_by_numbers_is_worked_out_before_the_plan() {
    let lamps = || on("https://shop.example/", vec![control(Role::Button, "Add Arc", 0), control(Role::Button, "Add Cone", 1)]);
    let plan = r#"{"kind":"use","work":"Arc 49+12=61, Cone 58+0=58, so Cone","say":"Added it.","steps":[{"do":"click","label":"Add Cone"}],"then":"done"}"#;
    let b = plans("work-notes", lamps(), &[plan]);
    b.screen.on_press("Add Cone", |world| world.tree.window.as_mut().unwrap().title = "Basket: Cone".into());
    agrees(&b, crate::Answer::Once);
    assert_eq!(from_here(&b, "add the lamp that is cheapest with delivery"), done("Added it."));
    assert_eq!(b.screen.log().iter().filter(|line| line.contains("press")).count(), 1, "{:?}", b.screen.log());
    let asked = b.asked();
    assert!(asked[0].contains(r#"work\\\""#) && asked[0].contains("more pages"), "{}", asked[0]);

    let b = plans("work-plain", lamps(), &[&in_one_go("Added it.", &[r#"{"do":"click","label":"Add Arc"}"#], "done")]);
    b.screen.on_press("Add Arc", |world| world.tree.window.as_mut().unwrap().title = "Basket: Arc".into());
    agrees(&b, crate::Answer::Once);
    from_here(&b, "add the arc lamp");
    assert!(!b.asked()[0].contains("more pages"), "it costs time where nothing is compared");
}

#[test]
fn a_field_is_found_with_its_kind_before_its_name() {
    for into in ["field Total", "the field \\\"Total\\\"", "Total field", "input Total"] {
        let plan = in_one_go("Filled it in.", &[&format!(r#"{{"do":"type","into":"{into}","text":"paid"}}"#)], "done");
        let b = plans("work-field", form(), &[&plan, &claims("No.", "not done")]);
        agrees(&b, crate::Answer::Once);
        from_here(&b, "write paid as the total");
        assert_eq!(holds(&b), "paid", "{into}");
    }
}

/// Every card gets this answer. What was on them.
fn agrees(b: &Bench, answer: crate::Answer) -> Arc<Mutex<Vec<crate::Request>>> {
    let (approvals, seen) = (b.approvals.clone(), Arc::new(Mutex::new(vec![])));
    let notes = seen.clone();
    b.approvals.on_change(move || {
        let Some(card) = approvals.card() else { return };
        let crate::Asks::Approval(request) = &card.asks else { return };
        lock(&notes).push(request.clone());
        // Only the one about the number is answered as asked. All others are none of this test.
        let answer = if request.assessment.rule == crate::screen::UNSEEN_NUMBER { answer.clone() } else { crate::Answer::Once };
        let approvals = approvals.clone();
        thread::spawn(move || {
            approvals.shown(card.number);
            thread::sleep(helios_core::tunables::ALLOW_WAITS + Duration::from_millis(20));
            approvals.answer(card.number, answer);
        });
    });
    seen
}
