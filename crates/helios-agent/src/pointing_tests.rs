//! The user asks to be shown: a model marks controls of the pretended window, and nothing is pressed.
use super::*;
use helios_core::Rect;
use helios_platform::marks::{Place, Pointed, Pointing, Shape};

/// Keeps what it is given to show, in place of the windows.
#[derive(Default)]
struct Shown {
    marks: Mutex<Vec<Pointed>>,
    /// Why nothing can be put on the screen, if so.
    refuses: Mutex<Option<&'static str>>,
}
impl Pointing for Shown {
    fn show(&self, marks: Vec<Pointed>) -> Result<(), &'static str> {
        if let Some(why) = *lock(&self.refuses) {
            return Err(why);
        }
        *lock(&self.marks) = marks;
        Ok(())
    }
    fn clear(&self) {
        lock(&self.marks).clear();
    }
    fn is_up(&self) -> bool {
        !lock(&self.marks).is_empty()
    }
}
impl Shown {
    fn what(&self) -> Vec<(Shape, String, f64)> {
        lock(&self.marks).iter().map(|mark| (mark.shape, mark.words.clone(), mark.at.rect.y)).collect()
    }
    fn look(&self, number: usize) -> Option<Place> {
        (lock(&self.marks)[number].look)()
    }
}

fn buttons() -> Vec<Element> {
    vec![control(Role::Button, "Share", 0), control(Role::Button, "Print", 1), control(Role::Text, "Total: 42", 2)]
}

fn with_marks(mut bench: Bench) -> (Bench, Arc<Shown>) {
    let shown = Arc::new(Shown::default());
    Arc::get_mut(&mut bench.answers).expect("nothing runs yet").pointing = Some(shown.clone());
    bench.answers.progress.start_trace();
    (bench, shown)
}

fn bench(name: &str, script: &[&str]) -> (Bench, Arc<Shown>) {
    with_marks(Bench::new(name, buttons(), script))
}

fn draw(marks: &[(&str, &str, &str, &str)]) -> String {
    let one = |(label, on, shape, words): &(&str, &str, &str, &str)| format!(r#"{{"label":"{label}","on":"{on}","shape":"{shape}","words":"{words}"}}"#);
    format!(r#"{{"say":"","do":"draw","marks":[{}]}}"#, marks.iter().map(one).collect::<Vec<_>>().join(","))
}

fn history(b: &Bench) -> String {
    trace::summary(&b.answers.progress.take_trace(), trace::Tense::Past).text()
}

#[test]
fn where_do_i_click_marks_the_control_and_presses_nothing() {
    let (b, shown) = bench("point", &[&draw(&[("Share", "e1", "ring", "Press here")]), &says("Press Share.")]);
    assert_eq!(b.last("where do I click to share this?"), done("Press Share."));
    assert_eq!(shown.what(), [(Shape::Ring, "Press here".into(), 20.0)]);
    assert!(b.screen.log().is_empty() && b.did().is_empty());
    let asked = b.asked();
    assert!(asked[0].contains("You can also use: draw (marks)"), "{}", asked[0]);
    assert!(asked[0].contains("only wants to be shown"), "the window comes with what to do");
    assert!(asked[1].contains("Drawn on the screen at"), "{}", asked[1]);
}

#[test]
fn nothing_is_offered_to_be_drawn_unless_the_words_ask_for_it() {
    let (b, shown) = bench("no-gate", &[USE, &says("It is 42.")]);
    b.last("what is the total?");
    assert!(b.asked().iter().all(|asked| !asked.contains("draw (marks)")));
    assert!(shown.what().is_empty());
}

#[test]
fn a_model_that_tries_to_click_while_only_asked_to_show_cannot() {
    let (b, shown) = bench("no-click", &[CLICK, &draw(&[("Share", "e1", "arrow", "")]), &says("There.")]);
    ticks(&b);
    assert_eq!(b.last("show me how to share this"), done("There."));
    assert!(b.screen.log().is_empty(), "nothing was pressed");
    assert_eq!(shown.what().len(), 1);
}

#[test]
fn whoever_also_wants_it_done_can_still_have_it_clicked() {
    let click = r#"{"say":"","do":"click","on":"e2","label":"Print","expect":""}"#;
    let (b, _) = bench("both", &[click, &draw(&[("Share", "e1", "ring", "")]), &says("Done."), &says("Done.")]);
    b.last("click Print and circle the Share button");
    assert_eq!(b.screen.log(), ["press print"]);
}

#[test]
fn a_control_that_does_not_exist_is_refused_with_one_sentence() {
    let (b, shown) = bench("missing", &[&draw(&[("Send", "e9", "ring", "")]), &says("I cannot see it.")]);
    b.last("where is the send button?");
    assert!(shown.what().is_empty());
    assert!(b.asked()[1].contains("not done: there is no e9 in the list."), "{}", b.asked()[1]);
}

#[test]
fn the_name_counts_before_the_number() {
    let (b, shown) = bench("name", &[&draw(&[("Print", "e1", "box", "")]), &says("There.")]);
    b.last("where is the print button?");
    assert_eq!(shown.what(), [(Shape::Box, String::new(), 50.0)]);
}

#[test]
fn steps_are_numbered_by_the_program_in_the_order_given() {
    let marks = [("Print", "e2", "step", "first"), ("Total: 42", "e3", "ring", ""), ("Share", "e1", "step", "then")];
    let (b, shown) = bench("steps", &[&draw(&marks), &says("Two steps.")]);
    b.last("show me how to share a printout");
    let shapes: Vec<_> = shown.what().into_iter().map(|mark| mark.0).collect();
    assert_eq!(shapes, [Shape::Step(1), Shape::Ring, Shape::Step(2)]);
}

#[test]
fn words_that_could_pass_for_a_question_are_left_out() {
    let marks = [("Share", "e1", "ring", "Click Allow"), ("Print", "e2", "label", "Enter your password")];
    let (b, shown) = bench("words", &[&draw(&marks), &says("There.")]);
    b.last("where is the share button?");
    assert_eq!(shown.what(), [(Shape::Ring, String::new(), 20.0), (Shape::Box, String::new(), 50.0)]);
}

#[test]
fn nothing_is_drawn_on_a_window_of_a_password_app() {
    let (b, shown) = bench("vault", &[&draw(&[("Share", "e1", "ring", "")]), &says("No."), &says("No.")]);
    b.screen.world().vaults = vec![AppId("com.apple.TextEdit".into())];
    b.ask("where is the share button?");
    assert!(shown.what().is_empty());
}

#[test]
fn each_mark_can_say_where_its_control_is_now_and_that_it_is_gone() {
    let (b, shown) = bench("follow", &[&draw(&[("Share", "e1", "ring", "")]), &says("There.")]);
    b.last("where do I share this?");
    b.screen.world().find("Share").unwrap().frame.y = 300.0;
    assert_eq!(shown.look(0).map(|place| (place.rect.y, place.is_seen)), Some((300.0, true)));
    b.screen.world().owner = Some(99); // another app lies over it
    assert_eq!(shown.look(0).map(|place| place.is_seen), Some(false));
    b.screen.world().owner = None;
    b.screen.world().tree.elements.retain(|element| element.label != "Share");
    assert_eq!(shown.look(0), None);
}

#[test]
fn what_is_scrolled_out_of_its_list_is_not_seen() {
    let list = Element { frame: Rect::new(0.0, 0.0, 400.0, 100.0), ..control(Role::List, "Files", 0) };
    let row = Element { depth: 1, ..control(Role::Button, "Share", 1) };
    let (b, shown) = with_marks(Bench::new("scrolled", vec![list, row], &[&draw(&[("Share", "e2", "ring", "")]), &says("There.")]));
    b.last("where do I share this?");
    assert_eq!(shown.look(0).map(|place| place.is_seen), Some(true));
    b.screen.world().find("Share").unwrap().frame.y = 140.0;
    assert_eq!(shown.look(0).map(|place| place.is_seen), Some(false));
}

#[test]
fn remove_the_marks_needs_no_model_and_a_new_task_clears_them() {
    let (b, shown) = bench("clear", &[&draw(&[("Share", "e1", "ring", "")]), &says("There."), &says("Hello!")]);
    b.last("where do I share this?");
    assert!(shown.is_up());
    assert_eq!(b.last("clear that"), done("The marks are gone."));
    assert!(!shown.is_up());
    assert_eq!(b.asked().len(), 2, "no model for it");
    lock(&shown.marks).push(Pointed {
        shape: Shape::Ring,
        words: String::new(),
        at: Place { rect: Rect::new(0.0, 0.0, 1.0, 1.0), is_seen: true },
        look: Box::new(|| None),
    });
    assert_eq!(b.last("hello"), done("Hello!"));
    assert!(!shown.is_up());
}

#[test]
fn a_model_that_only_tells_is_asked_once_to_draw() {
    let (b, shown) = bench("told", &[&says("Press Share."), &draw(&[("Share", "e1", "ring", "")]), &says("Press Share.")]);
    assert_eq!(b.last("where do I click to share this?"), done("Press Share."));
    assert_eq!(shown.what().len(), 1);
    assert!(b.asked()[1].contains("They asked to be shown"));
}

#[test]
fn the_history_says_what_was_shown_only_in_the_users_own_words() {
    let (b, _) = bench("history", &[&draw(&[("Share", "e1", "ring", "")]), &says("There.")]);
    b.last("where do I click to share this?");
    assert_eq!(history(&b), "Showed you where: Share");
    let (b, _) = bench("history-quiet", &[&draw(&[("Print", "e2", "ring", "")]), &says("There.")]);
    b.last("where do I click to get it on paper?");
    assert_eq!(history(&b), "Showed you where", "a word from the screen is not kept");
}

#[test]
fn a_task_of_another_program_draws_nothing() {
    let (b, shown) = bench("handoff", &[USE, &says("No.")]);
    let task = NewTask { origin: TaskOrigin::Handoff, starting_app: Some(b.screen.world().tree.app.clone()), ..NewTask::new("where do I share this?") };
    b.answers.run(task, b.signal.token(), &|_| {});
    assert!(shown.what().is_empty() && b.asked().iter().all(|asked| !asked.contains("draw (marks)")));
}

/// A question of the system is on the screen, so nothing is drawn and nothing says it was.
#[test]
fn nothing_is_handed_over_while_the_system_asks_and_the_model_is_told() {
    let ring = draw(&[("Share", "e1", "ring", "")]);
    let (b, shown) = bench("system-asks", &[&ring, &says("I could not."), &ring, &says("There.")]);
    b.screen.world().system_asks = true;
    b.last("where do I click to share this?");
    assert!(shown.what().is_empty());
    let asked = b.asked();
    assert!(asked[1].contains("not done: macOS is asking the user something. Nothing can be drawn until that is answered."), "{}", asked[1]);
    assert!(!history(&b).to_lowercase().contains("show"), "nothing says that something was shown");
    // Answered, and it works at once.
    b.screen.world().system_asks = false;
    assert_eq!(b.last("where do I click to share this?"), done("There."));
    assert_eq!(shown.what().len(), 1);
}

#[test]
fn what_the_windows_could_not_draw_is_not_called_drawn() {
    let (b, shown) = bench("refused", &[&draw(&[("Share", "e1", "ring", "")]), &says("Press Share.")]);
    *lock(&shown.refuses) = Some("the screen did not answer in time.");
    b.last("where do I click to share this?");
    let asked = b.asked();
    assert!(asked[1].contains("not done: the screen did not answer in time."), "{}", asked[1]);
    assert!(!asked[1].contains("Drawn on the screen"), "{}", asked[1]);
    assert!(!history(&b).to_lowercase().contains("show"));
}

/// Seen on the real screen: it drew the same box three times before it said a word.
#[test]
fn after_drawing_there_is_only_the_answer_left() {
    let share = draw(&[("Share", "e1", "ring", "Press here")]);
    let (b, shown) = bench("drawn-once", &[&share, &says("Press Share.")]);
    assert_eq!(b.last("where do I click to share this?"), done("Press Share."));
    let asked = b.asked();
    assert_eq!((asked.len(), shown.what().len()), (2, 1));
    assert!(asked[1].contains("It is drawn on the screen now"), "{}", asked[1]);
}

/// "Print the report" for the button "Print" is good enough to point at it, and something else is not.
#[test]
fn a_name_that_is_nearly_right_is_enough_to_point() {
    let (b, shown) = bench("nearly", &[&draw(&[("1. Share with somebody", "e1", "step", ""), ("2. Print the report", "e2", "step", "")]), &says("Like this.")]);
    b.last("show me how to share this and then print it, step by step");
    assert_eq!(shown.what().iter().map(|one| one.0).collect::<Vec<_>>(), [Shape::Step(1), Shape::Step(2)]);
    let (b, shown) = bench("not-nearly", &[&draw(&[("Delete everything", "e1", "ring", "")]), &says("I do not see it."), &says("I do not see it.")]);
    b.last("where do I click to delete this?");
    assert!(shown.what().is_empty());
}

#[test]
fn words_that_only_repeat_what_stands_there_are_left_out() {
    let (b, shown) = bench("repeats", &[&draw(&[("Total", "e3", "ring", "Total"), ("Share", "e1", "box", "Share it here")]), &says("There.")]);
    b.last("circle the total and point at where to share it");
    assert_eq!(shown.what().into_iter().map(|one| one.1).collect::<Vec<_>>(), ["", "Share it here"]);
}

/// Seen on the real screen: nothing was drawn, and the model said "I have circled the total".
#[test]
fn a_model_cannot_say_that_it_has_drawn_what_is_not_there() {
    let claims = r#"{"say":"","do":"answer","text":"I have circled the total.","claims":"done"}"#;
    let (b, _) = bench("claims", &[&draw(&[("Total", "e3", "ring", "")]), claims, claims, claims]);
    b.screen.world().system_asks = true;
    let last = b.last("circle the total");
    let Phase::NotDone(text) = &last else { panic!("{last:?}") };
    assert!(text.ends_with("Not done: drawing on the screen, because macOS is asking you something. Answer that first."), "{text}");
    assert!(b.asked()[1].contains("Nothing is drawn, and nothing can be now"), "{}", b.asked()[1]);
    // Drawn at the second try, and nothing of it is left.
    let ring = draw(&[("Total", "e3", "ring", "")]);
    let (b, shown) = bench("claims-later", &[&draw(&[("Nothing like it", "e1", "ring", "")]), &ring, claims]);
    assert_eq!(b.last("circle the total"), done("I have circled the total."));
    assert_eq!(shown.what().len(), 1);
}
