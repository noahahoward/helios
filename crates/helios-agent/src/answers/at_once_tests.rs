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

#[test]
fn only_a_bare_button_has_an_opposite() {
    for (label, other) in [
        ("Play", Some("pause")),
        ("Pause (k)", Some("play")),
        ("Unmute", Some("mute")),
        ("Play video", Some("pause")),
        ("Play the cats", None),
        ("Playlist", None),
    ] {
        assert_eq!(opposite(label), other, "{label}");
    }
}

/// A server may keep to the schema or not. What goes beyond the local form counts for nothing either.
#[test]
fn takes_no_plan_that_goes_beyond_the_form() {
    let with = |steps: &str, then: &str| format!(r#"{{"kind":"use","say":"x","steps":[{steps}],"then":"{then}"}}"#);
    let click = |label: &str| format!(r#"{{"do":"click","label":"{label}"}}"#);
    assert!(read(&with(&vec![click("A"); 10].join(","), "ask")).is_some());
    let long = "a".repeat(201);
    for wrong in [
        with(&vec![click("A"); 11].join(","), "done"),
        with(&click("A"), "whatever"),
        with(&click(&long), "done"),
        with(&click(""), "done"),
        with(&click("a\\nb"), "done"),
        with(r#"{"do":"type","into":"","text":"a\tb"}"#, "done"),
        with(r#"{"do":"type","into":"","text":""}"#, "done"),
        with(r#"{"do":"scroll","to":"sideways","pages":1}"#, "done"),
        with(r#"{"do":"open_url","url":"file:///etc"}"#, "done"),
        with(r#"{"do":"open_app","name":"Mail","force":true}"#, "done"),
        with(r#"{"do":"menu","path":""}"#, "done"),
        with(r#"{"do":"menu","path":"File > Save","label":"x"}"#, "done"),
        format!(r#"{{"kind":"use","say":"{long}","steps":[],"then":"done"}}"#),
    ] {
        assert_eq!(read(&wrong), None, "{wrong}");
    }
}

#[test]
fn the_schema_says_what_a_step_is() {
    let schema = Json::parse(SCHEMA.as_bytes()).expect("it is JSON").to_string();
    for word in ["click", "type", "press", "open_app", "open_url", "scroll", "talk", "game", "maxItems", "^https://", "\"then\""] {
        assert!(schema.contains(word), "{word}");
    }
}

/// Seen on the real screen: two times three seconds for a "German" that was nowhere.
#[test]
fn does_not_wait_for_what_does_not_come() {
    let ms = Duration::from_millis;
    assert!(!is_in_vain(APPEARS - ms(1), None, false) && is_in_vain(APPEARS + ms(1), None, false));
    assert!(is_in_vain(QUIET + ms(10), Some(QUIET + ms(1)), false), "nothing moves any more");
    assert!(!is_in_vain(QUIET + ms(10), Some(ms(5)), false), "something has just moved");
    assert!(is_in_vain(ONCE_MORE + ms(1), None, true) && !is_in_vain(ONCE_MORE + ms(1), None, false), "looked for in vain before");
}

/// Without a list of menus nothing is said of them, or the model would choose from some that it has made up.
#[test]
fn a_step_for_the_menus_is_offered_only_where_they_are_known() {
    let (with, without) = (form("File: New (cmd+n)\n"), form(""));
    let schema = |form: &Form| Json::parse(form.schema.as_bytes()).expect("it is JSON").to_string();
    assert!(with.rules.contains("click | menu | type") && with.rules.contains("\nmenu ::=") && schema(&with).contains("\"path\""));
    assert!(!without.rules.contains("menu") && !schema(&without).contains("\"path\""));
    let words = |offers: &str| match &shown("Notes", &[], ("window \"A\"\n", offers), "task_a")[1].parts[..] {
        [helios_engine::Part::Text(text)] => text.clone(),
        _ => String::new(),
    };
    assert!(words("File: New (cmd+n)\n").contains("[task_a ends: the screen]\nThis app says in its menus") && !words("").contains("menus"));
}

/// The first step can begin while the model still writes the second. Only what is complete counts, and nothing if it is for something else.
#[test]
fn steps_are_known_as_soon_as_they_are_complete() {
    let whole =
        r#"{"kind":"use","say":"Paused \"it\".","steps":[{"do":"click","label":"Pause }] (k)"},{"do":"press","keys":"cmd+t","times":1}],"then":"done"}"#;
    let (mut last, mut seen) = (0, vec![]);
    for end in (0..=whole.len()).filter(|end| whole.is_char_boundary(*end)) {
        let steps = begun(&whole[..end]).expect("nothing in it is wrong");
        assert!(steps.len() >= last, "a step never goes away again");
        if steps.len() > last {
            seen.push(whole[..end].chars().last().unwrap());
        }
        last = steps.len();
    }
    assert_eq!(seen, ['}', '}'], "each in the moment in which it is complete");
    assert_eq!(begun(whole).unwrap(), read(whole).unwrap().steps);
    for none in ["", r#"{"kind":"talk"}"#, r#"{"kind":"us"#, r#"{"kind":"game","steps":[{"do":"click","label":"A"}]"#] {
        assert_eq!(begun(none).unwrap(), vec![], "{none}");
    }
    assert_eq!(begun(r#"{"kind":"use","say":"x","steps":[{"do":"delete_all"}"#), None, "what makes no sense ends it");
}

/// Dragging is a step that can be said in every form, whatever the menus offer.
#[test]
fn a_drag_can_be_said_in_a_plan() {
    let plan = r#"{"kind":"use","say":"x","steps":[{"do":"drag","what":"the clip","to":"bar 5"}],"then":"done"}"#;
    assert_eq!(read(plan).map(|plan| plan.steps), Some(vec![Planned::Drag { what: "the clip".into(), to: "bar 5".into() }]));
    for offers in ["", "File: New (cmd+n)\n"] {
        let form = form(offers);
        assert!(form.rules.contains("scroll | drag\n") && form.rules.contains("\ndrag ::=") && form.schema.contains(r#"["drag"]"#), "{offers}");
    }
}
