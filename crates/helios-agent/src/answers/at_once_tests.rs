use super::*;

#[test]
fn reads_a_plan_and_takes_none_that_makes_no_sense() {
    let plan = read(
        r#"{"kind":"use","say":"Paused it and switched tabs.","steps":[{"do":"press","keys":"k","times":1},{"do":"click","label":"Dash cams - YouTube"},{"do":"type","into":"","text":"8*8="},{"do":"open_app","name":"Calculator"},{"do":"scroll","to":"down","pages":2},{"do":"open_url","url":"https://example.com"}],"then":"done"}"#,
    )
    .unwrap();
    assert!(plan.then == Then::Done && plan.steps.len() == 6);
    assert_eq!(plan.steps[0], Planned::Press { keys: Combo::parse("k").unwrap(), times: 1 });
    assert_eq!(plan.steps[1], Planned::Click("Dash cams - YouTube".into()));
    for wrong in [
        "",
        "{}",
        r#"{"kind":"talk"}"#,
        r#"{"kind":"use","say":"x","steps":[{"do":"delete_all"}],"then":"done"}"#,
        r#"{"kind":"use","say":"x","steps":[{"do":"press","keys":"cmd+banana","times":1}],"then":"done"}"#,
        r#"{"kind":"use","say":"x","steps":[{"do":"press","keys":"k","times":99}],"then":"done"}"#,
        r#"{"kind":"use","say":"x","steps":[{"do":"click","label":"A"},{"do":"click"}],"then":"done"}"#,
    ] {
        assert_eq!(read(wrong), None, "{wrong}");
    }
}
