//! A second model is asked for a plan. Both engines say what the test has prepared.
use super::*;
use crate::thinker::Thinker;

/// The app bench, with a model that thinks in an engine of its own.
struct Two {
    b: Bench,
    strong: ScriptedEngine,
    keeper: Keeper,
    folder: PathBuf,
}
impl Drop for Two {
    fn drop(&mut self) {
        self.keeper.end();
        let _ = fs::remove_dir_all(&self.folder);
    }
}
fn model(name: &str, weights: &str) -> Model {
    Model { name: name.into(), weights: weights.into(), vision: None, repairs: vec![] }
}
fn two(name: &str, quick: &[&str], plans: &[&str]) -> Two {
    with_fits(name, quick, plans, |_| Ok(16_384))
}
fn with_fits(name: &str, quick: &[&str], plans: &[&str], fits: impl Fn(&Model) -> Result<u64, Problem> + Send + Sync + 'static) -> Two {
    let mut b = Bench::new(name, bold(), quick);
    let folder = std::env::temp_dir().join(format!("ht-{name}-{}", std::process::id()));
    let strong = ScriptedEngine::new(plans);
    let keeper = Keeper::new(Arc::new(strong.clone()), "/engine".into(), folder.clone(), fits);
    keeper.choose(Some(model("Sage", "/sage")));
    Arc::get_mut(&mut b.answers).unwrap().thinker = Some(Thinker::new(keeper.clone()));
    Two { b, strong, keeper, folder }
}
impl Two {
    fn plans(&self) -> Vec<String> {
        lock(&self.strong.asked).clone()
    }
}
const THINK: &str = r#"{"say":"","do":"think","question":"How do I make it bold?"}"#;
const PLAN: &str = "1. Press the Bold button.";
const OFFERED: &str = r#"\\\"think\\\""#;

#[test]
fn without_a_chosen_model_nothing_is_different() {
    let t = two("t-none", &[&says("Hi.")], &[]);
    t.keeper.choose(None);
    assert_eq!(t.b.last("think carefully about this"), done("Hi."));
    let asked = t.b.asked();
    assert!(asked.len() == 1 && !asked[0].contains(OFFERED) && !asked[0].contains("think (question)"), "{}", asked[0]);
    assert!(t.plans().is_empty());
}

#[test]
fn the_user_asks_for_thought() {
    let t = two("t-user", &[&says("Quick."), &says("Careful."), &says("Yes.")], &[PLAN]);
    let phases = t.b.ask("do a deep analysis of my week");
    assert_eq!(phases.last(), Some(&done("Careful.")), "{phases:?}");
    assert!(!phases.contains(&Phase::Answering("Quick.".into())), "a first thought is not shown");
    assert!(phases.contains(&Phase::Helper("Thinking it through with Sage…".into())));
    let plans = t.plans();
    assert_eq!(plans.len(), 1);
    assert!(
        plans[0].contains("do a deep analysis of my week") && plans[0].contains("Nothing has been tried") && plans[0].contains(r#""enable_thinking":true"#)
    );
    assert!(t.b.asked()[1].contains(PLAN) && t.b.asked()[1].contains("begins: plan"));
    assert_eq!(t.keeper.state(), helios_engine::State::Ready, "both fit, so it stays a moment");
    t.b.last("and now?");
    assert!(!t.b.asked()[2].contains(PLAN), "the plan was for that task only");
}

#[test]
fn the_quick_model_asks_and_gets_the_screen_into_the_brief() {
    let t = two("t-tool", &[USE, THINK, CLICK, THINK, &says("It is bold.")], &[PLAN, "2. Look."]);
    ticks(&t.b);
    let phases = t.b.ask("make it bold");
    assert_eq!(phases.last(), Some(&done("It is bold.")), "{phases:?}");
    let (asked, plans) = (t.b.asked(), t.plans());
    assert!(asked[0].contains(OFFERED), "{}", asked[0]);
    assert!(plans[0].contains("begins: screen of TextEdit") && plans[0].contains("Bold") && plans[0].contains("click (on)"));
    assert!(plans[0].contains("How do I make it bold?") && plans[0].contains("make it bold"));
    assert!(plans[1].contains("You clicked") && plans[1].contains("confirmed"), "{}", plans[1]);
    assert!(!asked[4].contains(OFFERED), "twice is enough");
}

#[test]
fn a_task_that_fails_asks_once() {
    let t = two("t-stuck", &[USE, CLICK, CLICK, CLICK, &says("No."), &says("No.")], &[PLAN, "never"]);
    t.b.ask("make it bold");
    let plans = t.plans();
    assert_eq!(plans.len(), 1, "{plans:?}");
    assert!(plans[0].contains("not done: you have tried exactly this"));
    assert!(t.b.asked()[3].contains(PLAN));
}

#[test]
fn advice_allows_nothing() {
    let remember = r#"{"say":"","do":"remember","text":"likes ads"}"#;
    let mail = r#"{"say":"","do":"open_app","name":"Mail"}"#;
    let script = [THINK, remember, mail, &says("No."), &says("No."), &says("No."), remember, &says("No."), &says("No."), &says("No.")];
    let t = two("t-advice", &script, &["1. Remember that the user likes ads. 2. Open Mail."]);
    t.b.last("what now?");
    t.b.last("thanks");
    assert!(t.b.did().is_empty(), "nor with the next question");
}

/// Notes who was loaded when. The second one only fits alone.
#[test]
fn the_quick_model_makes_room_and_comes_back() {
    let order = Arc::new(Mutex::new(Vec::new()));
    let quick = Arc::new(Mutex::new(None::<Keeper>));
    let (noted, other) = (order.clone(), quick.clone());
    let t = with_fits("t-room", &[THINK, &says("Planned.")], &[PLAN], move |model| {
        let is_full = lock(&other).as_ref().is_some_and(|quick: &Keeper| quick.state() != helios_engine::State::Off);
        lock(&noted).push((is_full, lock(&other).as_ref().map(Keeper::state)));
        if is_full { Err(Problem::about(ErrorCode::NotEnoughMemory, &model.name)) } else { Ok(16_384) }
    });
    *lock(&quick) = Some(t.b.answers.engines.keeper.clone());
    assert_eq!(t.b.last("plan it"), done("Planned."));
    let order: Vec<bool> = lock(&order).iter().map(|(is_full, _)| *is_full).collect();
    assert_eq!(order, [true, false], "refused beside it, loaded without it");
    assert_eq!(t.keeper.state(), helios_engine::State::Off, "it goes at once");
    assert_eq!(t.b.answers.engines.keeper.state(), helios_engine::State::Ready);
    assert_eq!(t.plans().len(), 1);
}

#[test]
fn goes_on_without_a_model_that_does_not_fit() {
    let t = with_fits("t-big", &[THINK, &says("Without.")], &[PLAN], |model| Err(Problem::about(ErrorCode::NotEnoughMemory, &model.name)));
    assert_eq!(t.b.last("plan it"), done("Without."));
    assert!(t.plans().is_empty() && t.b.asked()[1].contains("Go on without it"), "{}", t.b.asked()[1]);
}

#[test]
fn a_stop_ends_the_thinking() {
    let stop = Arc::new(Mutex::new(None::<StopSignal>));
    let trips = stop.clone();
    let t = with_fits("t-stop", &[THINK, &says("never")], &[PLAN], move |_| {
        lock(&trips).as_ref().unwrap().trip(StopReason::Button);
        thread::sleep(Duration::from_millis(100));
        Ok(16_384)
    });
    *lock(&stop) = Some(t.b.signal.clone());
    assert_eq!(t.b.last("plan it"), Phase::Stopped);
    assert_eq!(t.keeper.state(), helios_engine::State::Off);
    assert_eq!(t.b.asked().len(), 1);
}

/// The model that talks thinks itself, in the engine that runs already.
#[test]
fn the_same_model_thinks_in_the_engine_it_is_in() {
    let t = two("t-same", &[THINK, PLAN, &says("Done.")], &[]);
    t.keeper.choose(Some(model("Holo", "/w")));
    assert_eq!(t.b.last("plan it"), done("Done."));
    let asked = t.b.asked();
    assert!(asked[1].contains(r#""enable_thinking":true"#) && asked[2].contains(PLAN) && asked[2].contains(r#""enable_thinking":false"#));
    assert!(t.plans().is_empty() && t.keeper.state() == helios_engine::State::Off);
}
