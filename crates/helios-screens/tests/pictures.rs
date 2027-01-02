//! Draws every screen into target/pictures, in light and dark, for a person to look at. No window appears. The tests only make
//! sure that something is drawn.
use helios_screens::*;
use slint::{
    ComponentHandle, ModelRc, PhysicalSize, PlatformError, Rgb8Pixel, SharedPixelBuffer, VecModel,
    platform::{
        Platform, WindowAdapter,
        software_renderer::{MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType},
    },
};
use std::{cell::RefCell, fs, path::Path, rc::Rc};

#[path = "pictures/lines.rs"]
mod lines;

thread_local!(static LAST: RefCell<Option<Rc<MinimalSoftwareWindow>>> = const { RefCell::new(None) });

struct Paper;
impl Platform for Paper {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        LAST.with(|last| *last.borrow_mut() = Some(window.clone()));
        Ok(window)
    }
}

fn draw<T: ComponentHandle>(name: &str, dark: bool, height: u32, width: u32, screen: &T) {
    draw_over(name, dark, height, width, screen, |_, _| Rgb8Pixel::default());
}

/// A click into a window nobody sees. The pointer of this computer stays where it is.
fn click<T: ComponentHandle>(screen: &T, x: f32, y: f32) {
    use slint::platform::{PointerEventButton::Left, WindowEvent};
    let position = slint::LogicalPosition::new(x, y);
    screen.window().dispatch_event(WindowEvent::PointerMoved { position });
    screen.window().dispatch_event(WindowEvent::PointerPressed { position, button: Left });
    screen.window().dispatch_event(WindowEvent::PointerReleased { position, button: Left });
    slint::platform::update_timers_and_animations();
}

/// `behind` is what a window without a background of its own stands in front of.
fn draw_over<T: ComponentHandle>(name: &str, dark: bool, height: u32, width: u32, screen: &T, behind: impl Fn(u32, u32) -> Rgb8Pixel) {
    let window = LAST.with(|last| last.borrow().clone()).expect("a window");
    screen.show().unwrap();
    screen.window().dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged { scale_factor: 2.0 });
    window.set_size(PhysicalSize::new(width * 2, height * 2));
    let mut drawn = vec![PremultipliedRgbaColor::default(); (width * height * 4) as usize];
    window.request_redraw();
    slint::platform::update_timers_and_animations();
    assert!(window.draw_if_needed(|renderer| {
        renderer.render(&mut drawn, width as usize * 2);
    }));
    let mut picture = SharedPixelBuffer::<Rgb8Pixel>::new(width * 2, height * 2);
    for ((at, pixel), over) in (0..).zip(picture.make_mut_slice()).zip(&drawn) {
        let below = behind(at % (width * 2), at / (width * 2));
        let mix = |below: u8, over: u8, alpha: u8| over.saturating_add((u32::from(below) * u32::from(255 - alpha) / 255) as u8);
        *pixel = Rgb8Pixel::new(mix(below.r, over.red, over.alpha), mix(below.g, over.green, over.alpha), mix(below.b, over.blue, over.alpha));
    }
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/pictures");
    fs::create_dir_all(&folder).unwrap();
    let mut file = format!("P6\n{} {}\n255\n", width * 2, height * 2).into_bytes();
    file.extend(picture.as_bytes());
    fs::write(folder.join(format!("{name}-{}.ppm", if dark { "dark" } else { "light" })), file).unwrap();
    let first = drawn[0];
    let is_same = |one: &PremultipliedRgbaColor| (one.red, one.green, one.blue, one.alpha) == (first.red, first.green, first.blue, first.alpha);
    assert!(!drawn.iter().all(is_same), "{name} is empty");
}

/// Every face of the orb, in front of a page with text and of a dark desktop. The two with `still` are for people who asked for
/// less movement.
fn orbs(dark: bool, scheme: slint::language::ColorScheme) {
    let behind = |x: u32, y: u32| {
        let (shade, line) = ((y / 6) as u8, !dark && y % 44 < 12 && x > 60 && (x * 7 + y / 44 * 131) % 97 > 22);
        if dark {
            Rgb8Pixel::new(24 + shade / 2, 32 + shade / 2, 58 + shade)
        } else if line {
            Rgb8Pixel::new(176, 180, 190)
        } else {
            Rgb8Pixel::new(250, 250, 252)
        }
    };
    let heard = "… and put the invoices from March into the folder on my desktop";
    for (name, face, loudness, still, words, key) in [
        ("orb-opening", OrbFace::Opening, 0.0, false, "One moment…", ""),
        ("orb-listening", OrbFace::Listening, 0.1, false, "Listening", "esc"),
        ("orb-resting", OrbFace::Listening, 0.0, false, "", ""),
        ("orb-hearing-quiet", OrbFace::Hearing, 0.3, false, "Open the", ""),
        ("orb-hearing-loud", OrbFace::Hearing, 1.0, false, heard, ""),
        ("orb-thinking", OrbFace::Thinking, 0.0, false, "", ""),
        ("orb-speaking", OrbFace::Speaking, 0.0, false, "", ""),
        (
            "orb-answer",
            OrbFace::Thinking,
            0.0,
            false,
            "Not yet. I am still going through the photos from March, and I will know how many there are when I have seen the whole folder.",
            "",
        ),
        ("orb-again", OrbFace::Listening, 0.0, false, "Please say that again.", ""),
        ("orb-confirm", OrbFace::Confirm, 0.0, false, "Please confirm on the screen.", ""),
        ("orb-still-listening", OrbFace::Listening, 0.0, true, "", ""),
        ("orb-still-hearing", OrbFace::Hearing, 0.6, true, "Open the report", ""),
        ("orb-still-thinking", OrbFace::Thinking, 0.0, true, "", ""),
        ("orb-still-speaking", OrbFace::Speaking, 0.0, true, "", ""),
    ] {
        let orb = OrbWindow::new().unwrap();
        orb.global::<Palette>().set_color_scheme(scheme);
        orb.global::<Theme>().set_still(still);
        orb.set_face(face);
        orb.set_loudness(loudness);
        orb.set_words(words.into());
        orb.set_ends_with(key.into());
        if !still {
            orb.set_clock(1.3);
            orb.set_turn(200.0);
        }
        draw_over(name, dark, 176, 420, &orb, behind);
    }
}

/// The orb on its way out of the corner. The numbers are those of `helios_ui::pull` at these moments.
fn pulls(dark: bool) {
    for (name, reach, size, band) in [("a", 0.13, 0.61, 0.88), ("b", 0.3, 0.72, 0.6), ("c", 0.44, 0.88, 0.3), ("d", 0.8, 1.05, 0.1), ("e", 1.04, 1.02, 0.0)] {
        let window = PullWindow::new().unwrap();
        window.set_reach(reach);
        window.set_size(size);
        window.set_band(band);
        draw_over(&format!("pull-{name}"), dark, 300, 300, &window, |_, _| if dark { Rgb8Pixel::new(28, 34, 60) } else { Rgb8Pixel::new(250, 250, 252) });
    }
}

/// Everything that tells the user what leaves this computer.
fn outside(dark: bool, scheme: slint::language::ColorScheme) {
    let model = SourceState {
        address: "https://api.example.com/v1".into(),
        name: "some-large-model".into(),
        place: "https://api.example.com".into(),
        has_key: true,
        ..Default::default()
    };
    let search = SourceState { address: "http://192.168.1.5:8080".into(), place: "http://192.168.1.5:8080".into(), ..Default::default() };
    let notice = "Everything you ask goes to https://api.example.com, together with the talk so far, attached files, what Helios found, and your name, \
                  notes and instructions. Pictures stay here.";
    let on = |state: &SourceState| SourceState { on: true, ..state.clone() };
    for (name, open, model, search) in [
        ("settings-advanced", true, SourceState::default(), SourceState::default()),
        (
            "settings-advanced-asks",
            true,
            SourceState { notice: notice.into(), trial: Trial::Good, line: "It works.".into(), ..model.clone() },
            SourceState { trial: Trial::Bad, line: "192.168.1.5 cannot be reached.".into(), ..search.clone() },
        ),
        ("settings-advanced-on", true, SourceState { sees: true, ..on(&model) }, on(&search)),
        ("settings-folded-on", false, on(&model), SourceState::default()),
    ] {
        let settings = SettingsWindow::new().unwrap();
        settings.global::<Palette>().set_color_scheme(scheme);
        settings.global::<Theme>().set_still(true);
        settings.set_menu_bar_name("Keep Helios in the menu bar".into());
        settings.set_search(SearchState::Here);
        settings.set_dictation(
            "Understands you much better than the dictation of this computer, also with noise and other people talking. It runs only here. 2.5 GB.".into(),
        );
        settings.set_dictation_button("Download".into());
        let advanced = settings.global::<Advanced>();
        advanced.set_open(open);
        advanced.set_model(model);
        advanced.set_search(search);
        draw(name, dark, if open { 1360 } else { 800 }, 560, &settings);
    }

    // As the user sees it after unfolding: moved into sight.
    let settings = SettingsWindow::new().unwrap();
    settings.global::<Palette>().set_color_scheme(scheme);
    settings.global::<Theme>().set_still(true);
    draw("settings-unfolded", dark, 700, 560, &settings);
    settings.set_menu_bar_name("Keep Helios in the menu bar".into());
    settings.global::<Advanced>().set_open(true);
    for _ in 0..3 {
        std::thread::sleep(std::time::Duration::from_millis(40));
        draw("settings-unfolded", dark, 700, 560, &settings);
    }

    let main = MainWindow::new().unwrap();
    main.global::<Palette>().set_color_scheme(scheme);
    main.global::<Theme>().set_still(true);
    main.set_page(1);
    main.set_counts(list(vec![1, 0, 0]));
    main.set_models(list(vec![ModelRow {
        name: "Holo 3.1 9B".into(),
        line: "Made for using apps.".into(),
        facts: "6.5 GB, sees pictures, by H Company".into(),
        standing: Standing::On,
        ..Default::default()
    }]));
    main.global::<Advanced>().set_model(on(&model));
    draw("models-outside", dark, 480, 900, &main);
    main.set_page(3);
    draw("account-outside", dark, 600, 900, &main);

    for (name, height, words, long) in [
        ("status-outside", 76, "Thinking…".to_string(), false),
        ("status-outside-long", 320, "Each of the 14 invoices names a customer, an amount and a date. ".repeat(12), true),
    ] {
        let status = StatusWindow::new().unwrap();
        status.global::<Palette>().set_color_scheme(scheme);
        status.global::<Theme>().set_still(true);
        status.global::<Advanced>().set_answering("some-large-model".into());
        status.set_now(Line { words: words.into(), glow: if long { Glow::Done } else { Glow::Working } });
        status.set_running(!long);
        status.set_long(long);
        draw(name, dark, height, 460, &status);
    }
}

/// A made-up frame: a wall, a window and somebody in front of them.
fn frame() -> slint::Image {
    let (width, height) = (256u32, 144u32);
    let mut pixels = SharedPixelBuffer::<Rgb8Pixel>::new(width, height);
    for ((at, pixel), y) in (0u32..).zip(pixels.make_mut_slice()).zip((0..height).flat_map(|y| std::iter::repeat_n(y, width as usize))) {
        let x = at % width;
        let head = (x.abs_diff(128).pow(2) + y.abs_diff(62).pow(2)) < 26 * 26;
        let body = y > 92 && x.abs_diff(128) < 34 + (y - 92) / 2;
        let window = (24..84).contains(&x) && (18..80).contains(&y);
        *pixel = if head || body {
            Rgb8Pixel::new(92, 74, 66)
        } else if window {
            Rgb8Pixel::new(186, 214, 236)
        } else {
            Rgb8Pixel::new(206, 196, 178)
        };
    }
    slint::Image::from_rgb8(pixels)
}

/// Everything that says whether the camera is on.
fn camera(dark: bool, scheme: slint::language::ColorScheme) {
    for (name, height, on, has_picture, words) in [
        ("bar-camera-off", 112, false, false, ""),
        ("bar-camera-starting", 198, true, false, ""),
        ("bar-camera-on", 198, true, true, "What is this plant and does it need water?"),
    ] {
        let bar = BarWindow::new().unwrap();
        bar.global::<Palette>().set_color_scheme(scheme);
        bar.global::<Theme>().set_still(true);
        let state = bar.global::<CameraState>();
        state.set_offered(true);
        state.set_on(on);
        state.set_has_picture(has_picture);
        if has_picture {
            state.set_picture(frame());
        }
        bar.set_words(words.into());
        draw(name, dark, height, 640, &bar);
    }
    let status = StatusWindow::new().unwrap();
    status.global::<Palette>().set_color_scheme(scheme);
    status.global::<Theme>().set_still(true);
    status.global::<CameraState>().set_on(true);
    status.set_now(Line { words: "Thinking…".into(), glow: Glow::Working });
    status.set_running(true);
    draw("status-camera", dark, 76, 460, &status);

    let settings = SettingsWindow::new().unwrap();
    settings.global::<Palette>().set_color_scheme(scheme);
    settings.global::<Theme>().set_still(true);
    settings.set_menu_bar_name("Keep Helios in the menu bar".into());
    let state = settings.global::<CameraState>();
    state.set_devices(list(vec!["System's default".into(), "Built-in camera".into(), "A desk camera with a very long name, the one by the window".into()]));
    state.set_chosen(1);
    draw("settings-camera", dark, 1500, 560, &settings);

    let row = |name: &str, state: &str, good, button: &str, sign| PermissionRow {
        name: name.into(),
        why: "Lets Helios look through the camera, only while you switch it on in the bar. Pictures stay on this computer and are never saved.".into(),
        state: state.into(),
        good,
        button: button.into(),
        help: false,
        sign,
    };
    let main = MainWindow::new().unwrap();
    main.global::<Palette>().set_color_scheme(scheme);
    main.global::<Theme>().set_still(true);
    main.set_page(2);
    main.set_rows(list(vec![row("Camera", "Not allowed. Only needed if you want to show Helios something with the camera.", false, "Allow…", Sign::Camera)]));
    draw("permissions-camera", dark, 400, 900, &main);
}

#[derive(Clone, Copy, PartialEq)]
enum Asked {
    Nothing,
    /// Documents is being asked for.
    Waiting,
    /// A no in the middle, and one left out.
    Mixed,
    All,
}

fn asks(asked: Asked) -> Vec<AskRow> {
    [
        ("Desktop folder", "To find the files you ask for.", true),
        ("Documents folder", "To find and save files you ask for.", true),
        ("Downloads folder", "To find the files you ask for.", true),
        ("Microphone", "So you can talk to Helios.", false),
        ("Speech", "To turn what you say into text, on this computer.", false),
        ("Camera", "Only while you switch it on.", false),
        ("Use apps", "To click and type for you.", false),
        ("See windows", "To see the window it works in.", false),
    ]
    .into_iter()
    .enumerate()
    .map(|(at, (name, why, also))| {
        let (state, good, now) = match (asked, at) {
            (Asked::All, _) | (Asked::Waiting | Asked::Mixed, 0) => ("Allowed", true, false),
            (Asked::Waiting, 1) => ("Asking now", false, true),
            (Asked::Mixed, 1) => ("Not allowed", false, false),
            (Asked::Mixed, 2 | 3) => ("Allowed", true, false),
            _ => ("Not asked yet", false, false),
        };
        let chosen = !(asked == Asked::Mixed && at == 5);
        AskRow { name: name.into(), why: why.into(), state: state.into(), good, chosen, choosable: !good, now, also }
    })
    .collect()
}

/// Every permission in one go: at the first start and on the page Permissions, from nothing asked to all of it allowed.
fn asking(dark: bool, scheme: slint::language::ColorScheme, control: &PermissionRow) {
    let waits = |state: AskingState, asked| {
        state.set_rows(list(asks(asked)));
        state.set_running(asked == Asked::Waiting);
        state.set_can_go_on(false);
        state.set_hint("Answer the question of macOS.".into());
        state.set_restart(asked == Asked::All);
        state.set_missing(asked != Asked::All);
    };
    for (name, asked) in [("asking-waiting", Asked::Waiting), ("asking-mixed", Asked::Mixed), ("asking-done", Asked::All)] {
        let welcome = WelcomeWindow::new().unwrap();
        welcome.global::<Palette>().set_color_scheme(scheme);
        welcome.global::<Theme>().set_still(true);
        welcome.set_page(2);
        welcome.set_full_access(true);
        welcome.set_control(PermissionRow { good: asked == Asked::All, ..control.clone() });
        waits(welcome.global::<AskingState>(), asked);
        draw(name, dark, 540, 620, &welcome);
    }
    for (name, asked) in [("permissions-ask-again", Asked::Mixed), ("permissions-asking", Asked::Waiting), ("permissions-asked", Asked::All)] {
        let main = MainWindow::new().unwrap();
        main.global::<Palette>().set_color_scheme(scheme);
        main.global::<Theme>().set_still(true);
        main.set_page(2);
        main.set_rows(list(vec![control.clone()]));
        waits(main.global::<AskingState>(), asked);
        draw(name, dark, 900, 900, &main);
    }
}

/// While Helios is replaced by a newer one, and if that did not work.
fn updates(dark: bool, scheme: slint::language::ColorScheme) {
    for (name, height, failed, detail) in [
        ("update", 190, false, "Building… Helios will reopen on version 0.7.0."),
        ("update-failed", 150, true, "cmake is not installed. The README says what a build needs. Helios is still version 0.6.0."),
    ] {
        let window = UpdateWindow::new().unwrap();
        window.global::<Palette>().set_color_scheme(scheme);
        window.global::<Theme>().set_still(true);
        window.set_headline(if failed { "Helios could not update itself" } else { "Updating to Helios 0.7.0…" }.into());
        window.set_note("Helios keeps itself up to date and tells you what each new version brings. Every model in the list gives better answers.".into());
        window.set_part(0.55);
        window.set_failed(failed);
        window.set_detail(detail.into());
        draw(name, dark, height, 400, &window);
    }
}

/// The cards with which Helios asks for a yes, and one with a question.
fn cards(dark: bool, scheme: slint::language::ColorScheme) {
    let card = |name: &str, height, set: &dyn Fn(&CardWindow)| {
        let card = CardWindow::new().unwrap();
        card.global::<Palette>().set_color_scheme(scheme);
        card.global::<Theme>().set_still(true);
        card.set_ready(true);
        set(&card);
        draw(name, dark, height, 520, &card);
    };
    let facts = |rows: &[(&str, &str)]| list(rows.iter().map(|(name, value)| Fact { name: (*name).into(), value: (*value).into() }).collect());
    let mail = "Hi Anna,\n\nhere is the report you asked for. The numbers on page 3 are final now.\n\nSee you on Monday\nAda";
    let part = |text: &str, sign, count| TypedPart { text: text.into(), sign, count };
    let to_anna = |card: &CardWindow, text: &str| {
        card.set_headline("Send this message?".into());
        card.set_facts(facts(&[("App", "Mail"), ("Button", "Send"), ("To", "anna@example.com"), ("Subject", "Report for March")]));
        card.set_typed(list(vec![part(text, KeySign::Nothing, 0)]));
    };
    card("card-send", 438, &|card| to_anna(card, mail));
    card("card-long", 480, &|card| to_anna(card, &format!("{mail}\n\n").repeat(9)));
    card("card-instead", 438, &|card| {
        to_anna(card, mail);
        card.set_words("Send it to Ben as well".into());
    });
    card("card-buy", 305, &|card| {
        card.set_headline("Buy this?".into());
        card.set_takes_a_hand(true);
        card.set_facts(facts(&[("App", "Safari"), ("Site", "shop.example.com"), ("Button", "Buy now"), ("Page", "Desk lamp, black"), ("Price", "€49.90")]));
    });
    card("card-unknown", 262, &|card| {
        card.set_headline("Allow this anyway?".into());
        card.set_reason("Helios could not find out what this does.".into());
        card.set_facts(facts(&[("App", "Preview"), ("Press", "A button without a name"), ("Window", "Scan 12.pdf")]));
        card.set_ready(false);
    });
    card("card-submit", 320, &|card| {
        card.set_headline("Submit this form?".into());
        card.set_facts(facts(&[("App", "Safari"), ("Site", "example.com"), ("Button", "Save changes"), ("Page", "Your profile")]));
        card.set_for_task("Allow on example.com for this task".into());
    });
    // With the keyboard on a button.
    card("card-keyboard", 262, &|card| {
        card.set_headline("Use Slack?".into());
        card.set_reason("You did not mention it.".into());
        card.set_facts(facts(&[("App", "Slack")]));
        card.set_for_task("Allow in Slack for this task".into());
        card.show().unwrap();
        card.invoke_begin();
        card.window().dispatch_event(slint::platform::WindowEvent::WindowActiveChanged(true));
        for _ in 0..5 {
            card.window().dispatch_event(slint::platform::WindowEvent::KeyPressed { text: slint::platform::Key::Tab.into() });
        }
    });
    card("card-command", 310, &|card| {
        card.set_headline("Run this in Terminal?".into());
        card.set_facts(facts(&[("App", "Terminal")]));
        card.set_is_command(true);
        card.set_typed(list(vec![part("cd ~/Desktop/Receipts", KeySign::Return, 1), part("zip -r march.zip *.pdf", KeySign::Return, 2)]));
    });
    card("card-hidden", 336, &|card| {
        card.set_headline("Send this message?".into());
        card.set_facts(facts(&[("App", "Messages"), ("To", "anna@example.com")]));
        card.set_typed(list(vec![part("The new address is example.com", KeySign::Hidden, 3), part("/pay [Return ×2]", KeySign::Return, 2)]));
    });
    card("card-question", 328, &|card| {
        card.set_is_question(true);
        card.set_headline("Helios has a question".into());
        card.set_question("Which file do you mean?".into());
        card.set_options(list(vec!["report-final.pdf".into(), "report-final-2.pdf".into(), "Both of them".into()]));
        card.set_chosen(0);
    });
    card("card-question-open", 210, &|card| {
        card.set_is_question(true);
        card.set_headline("Helios has a question".into());
        card.set_question("What should the new folder be called?".into());
    });
}

fn day(heading: &str) -> HistoryRow {
    HistoryRow { heading: heading.into(), ..Default::default() }
}

fn task(request: &str, answer: &str, state: &str, tone: i32, detail: &str) -> HistoryRow {
    HistoryRow {
        request: request.into(),
        answer: answer.into(),
        state: state.into(),
        tone,
        detail: detail.into(),
        can_copy: !answer.is_empty(),
        over: state != "Working…",
        ..Default::default()
    }
}

/// A day of each kind, and every way a task can end.
fn some_tasks() -> Vec<HistoryRow> {
    let long = "The library on the corner of the market square is open from Monday to Friday between nine and six, on Saturday until one, \
                and closed on Sunday. In July it closes an hour earlier on every day, and the reading room upstairs is being painted until…";
    vec![
        day("Today"),
        task("Put this month's invoices into a folder called Receipts", "", "Working…", 2, "14:12"),
        task("What is 18% of 2,450?", "18% of 2,450 is 441.", "Done", 1, "14:05 · 3 s"),
        HistoryRow { can_unfold: true, ..task("When is the library open?", long, "Done", 1, "11:40 · Brave Browser · 48 s · spoken") },
        day("Yesterday"),
        task("Make the heading bold", "I pressed the button, but I could not see that the heading changed.", "Not sure", 2, "17:30 · TextEdit · 12 s"),
        task("Send the report to Anna", "Nothing was sent: there is no address for Anna.", "Not done", 3, "16:02 · Mail · 1 min 4 s"),
        task(
            "Sort the photos of the summer by the place where they were taken and tell me how many there are of each",
            "",
            "Stopped",
            0,
            "09:15 · Photos · 2 min 30 s",
        ),
        day("29 December"),
        task("Weather in Lisbon tomorrow?", "No internet connection.", "Failed", 3, "08:00 · spoken"),
    ]
}

/// The page with the tasks with almost nothing and with five thousand, and the privacy part of the settings.
fn history(dark: bool, scheme: slint::language::ColorScheme) {
    let open = || {
        let main = MainWindow::new().unwrap();
        main.global::<Palette>().set_color_scheme(scheme);
        main.global::<Theme>().set_still(true);
        main.set_has_history(true);
        main.set_has_model(true);
        main
    };
    let main = open();
    main.set_history(list(vec![day("Today"), task("What is 18% of 2,450?", "18% of 2,450 is 441.", "Done", 1, "14:05 · 3 s")]));
    draw("tasks-one", dark, 600, 900, &main);
    main.set_history(list(vec![]));
    main.set_history_query("invoices from 2019".into());
    draw("tasks-nothing-found", dark, 600, 900, &main);
    let main = open();
    main.set_history(list(some_tasks()));
    main.set_history_problem(
        "Helios could not change the file of the history. What you deleted may come back, and new tasks may be gone when you quit.".into(),
    );
    draw("tasks-small-window", dark, 560, 820, &main);

    // Five thousand. Only what is seen is made, so it takes about as long as a few.
    let many: Vec<HistoryRow> = (0..5000)
        .flat_map(|n| {
            let heading = (n % 20 == 0).then(|| day(&format!("Day {}", n / 20 + 1)));
            heading.into_iter().chain([HistoryRow {
                id: n,
                ..task(&format!("Request number {n}"), "An answer of a usual length, about like this one.", "Done", 1, "14:05 · Safari · 3 s")
            }])
        })
        .collect();
    let main = open();
    let began = std::time::Instant::now();
    main.set_history(list(many));
    draw("tasks-many", dark, 600, 900, &main);
    let took = began.elapsed();
    eprintln!("5000 tasks drawn in {took:?}");
    assert!(took < std::time::Duration::from_secs(1), "{took:?}");

    // Scrolled down, a row further down changes: what is at the top stays where it is.
    let rows = Rc::new(VecModel::from(
        (0..5000).map(|n| task(&format!("Request number {n}"), "A line of an answer.\n".repeat(1 + n % 4).trim_end(), "Done", 1, "14:05")).collect::<Vec<_>>(),
    ));
    let main = open();
    main.set_history(rows.clone().into());
    draw("tasks-scrolled", dark, 600, 900, &main);
    for _ in 0..8 {
        let position = slint::LogicalPosition::new(500.0, 400.0);
        main.window().dispatch_event(slint::platform::WindowEvent::PointerScrolled { position, delta_x: 0.0, delta_y: -1000.0 });
        draw("tasks-scrolled", dark, 600, 900, &main);
    }
    std::thread::sleep(std::time::Duration::from_millis(400));
    draw("tasks-scrolled", dark, 600, 900, &main);
    let picture = |name: &str| {
        fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../target/pictures/{name}-{}.ppm", if dark { "dark" } else { "light" }))).unwrap()
    };
    let before = picture("tasks-scrolled");
    for at in [4000, 100] {
        let mut row = slint::Model::row_data(&*rows, at).unwrap();
        row.answer = "Another answer.\n".repeat(9).into();
        slint::Model::set_row_data(&*rows, at, row);
    }
    rows.remove(4500);
    draw("tasks-scrolled", dark, 600, 900, &main);
    assert!(picture("tasks-scrolled") == before, "the list moved");

    let report = "Helios 0.17.0\nmacOS 27.3.1\nModel Mac16,1\nMemory 64 GB\n\nSettings\ngeneral.menuBar = true\nhistory.keep = \"30\"\n\nHow the last 20 tasks ended\n\
                  2026-12-31 14:05  done  3.0 s\n2026-12-31 11:40  failed  48.0 s  stuck\n\nLog\n2026-12-31T11:40:00.000Z stop reason=hotkey took=12.3ms parts=8 idle=true\n";
    for (name, keep, report, note) in [("settings-privacy", 2, "", ""), ("settings-report", 0, report, "Saved as “Helios report 2026-12-31.txt”.")] {
        let settings = SettingsWindow::new().unwrap();
        settings.global::<Palette>().set_color_scheme(scheme);
        settings.global::<Theme>().set_still(true);
        settings.set_menu_bar_name("Keep Helios in the menu bar".into());
        settings.set_keep_history(keep);
        settings.set_report(report.into());
        settings.set_report_note(note.into());
        draw(name, dark, 700, 560, &settings);
        // Brought into sight, which takes a moment.
        for _ in 0..3 {
            settings.invoke_show_privacy();
            std::thread::sleep(std::time::Duration::from_millis(40));
            draw(name, dark, 700, 560, &settings);
        }
    }
}

fn list<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}

#[test]
fn every_screen() {
    slint::platform::set_platform(Box::new(Paper)).unwrap();
    for dark in [false, true] {
        let scheme = if dark { slint::language::ColorScheme::Dark } else { slint::language::ColorScheme::Light };
        let row = |name: &str, why: &str, state: &str, good, button: &str, help, sign| PermissionRow {
            name: name.into(),
            why: why.into(),
            state: state.into(),
            good,
            button: button.into(),
            help,
            sign,
        };
        let control = row("Use apps", "Lets Helios press buttons and type in your apps.", "Not allowed", false, "Open Settings", false, Sign::Cursor);
        let screen = row(
            "See windows",
            "Lets Helios look at a window when its controls cannot be read. Pictures stay in memory and are never saved.",
            "Allowed",
            true,
            "",
            false,
            Sign::Window,
        );
        let voice = row(
            "Microphone and dictation",
            "Lets you talk to Helios. It listens only while the orb is on the screen, and this computer turns what you say into text.",
            if dark { "Allowed" } else { "Not allowed. Only needed if you want to talk to Helios." },
            dark,
            if dark { "" } else { "Allow…" },
            false,
            Sign::Mic,
        );

        let bar = BarWindow::new().unwrap();
        bar.global::<Palette>().set_color_scheme(scheme);
        bar.global::<Theme>().set_still(true);
        draw("bar-empty", dark, 112, 640, &bar);
        let bar = BarWindow::new().unwrap();
        bar.global::<Palette>().set_color_scheme(scheme);
        bar.global::<Theme>().set_still(true);
        bar.set_words("Make a folder called Receipts on my desktop and put this month's invoices into it, oldest first".into());
        bar.set_adds(true);
        bar.set_files(list(vec![FileChip { name: "march.pdf".into() }, FileChip { name: "april.pdf".into() }]));
        draw("bar-adding", dark, 180, 640, &bar);

        history(dark, scheme);
        lines::history(dark, scheme);
        lines::status(dark, scheme);
        cards(dark, scheme);
        orbs(dark, scheme);
        pulls(dark);
        updates(dark, scheme);

        let line = |words: &str, glow| Line { words: words.into(), glow };
        for (name, height, set) in [
            ("status-working", 62, Box::new(|s: &StatusWindow| s.set_now(line("Opening the Save dialog", Glow::Working))) as Box<dyn Fn(&StatusWindow)>),
            (
                "status-paused",
                62,
                Box::new(|s| {
                    s.set_now(line("Paused. You are in control.", Glow::Paused));
                    s.set_paused(true);
                }),
            ),
            (
                "status-earlier",
                112,
                Box::new(|s| {
                    s.set_now(line("Reading Mail", Glow::Working));
                    s.set_has_earlier(true);
                    s.set_earlier(line("18% of 2,450 is 441.", Glow::Done));
                }),
            ),
            (
                "status-aside",
                112,
                Box::new(|s| {
                    s.set_now(line("Reading Mail", Glow::Working));
                    s.set_aside("The sound device stopped working.".into());
                }),
            ),
            (
                "status-problem",
                72,
                Box::new(|s| {
                    s.set_now(line("Helios could not stop everything. Quit it and open it again.", Glow::Failed));
                    s.set_running(false);
                    s.set_button("Quit Helios".into());
                }),
            ),
            (
                "status-long",
                305,
                Box::new(|s| {
                    s.set_now(line(&"Each of the 14 invoices names a customer, an amount and a date. ".repeat(12), Glow::Done));
                    s.set_running(false);
                    s.set_long(true);
                }),
            ),
            (
                "status-short-answer",
                62,
                Box::new(|s| {
                    s.set_now(line("There are 3 files in it.", Glow::Done));
                    s.set_running(false);
                }),
            ),
            (
                "status-stopped",
                140,
                Box::new(|s| {
                    s.set_now(line("Stopped", Glow::Stopped));
                    s.set_running(false);
                    s.set_open(true);
                    s.set_recent(list(vec!["Opening Numbers".into(), "Selecting the empty cell".into()]));
                }),
            ),
            (
                "status-open",
                140,
                Box::new(|s| {
                    s.set_now(line("Typing the total", Glow::Working));
                    s.set_open(true);
                    s.set_recent(list(vec!["Opening Numbers".into(), "Selecting the empty cell".into()]));
                }),
            ),
        ] {
            let status = StatusWindow::new().unwrap();
            status.global::<Palette>().set_color_scheme(scheme);
            status.global::<Theme>().set_still(true);
            status.set_running(true);
            set(&status);
            draw(name, dark, height, 460, &status);
        }

        for (name, page, requests) in [
            ("tasks-empty", 0, Vec::<HistoryRow>::new()),
            ("tasks-no-model", 0, vec![]),
            ("tasks", 0, some_tasks()),
            ("models", 1, vec![]),
            ("permissions", 2, vec![]),
            ("account", 3, vec![]),
            ("actions", 4, vec![]),
        ] {
            let main = MainWindow::new().unwrap();
            main.global::<Palette>().set_color_scheme(scheme);
            main.global::<Theme>().set_still(true);
            main.set_page(page);
            let model = |name: &str, line: &str, facts: &str, standing, group| ModelRow {
                name: name.into(),
                line: line.into(),
                facts: facts.into(),
                standing,
                group,
                ours: true,
                ..Default::default()
            };
            main.set_models(list(vec![
                ModelRow {
                    part: 0.41,
                    progress: "1.5 of 3.7 GB".into(),
                    ..model("Holo 3.1 4B", "Small, and made for using apps.", "3.7 GB, sees pictures, by H Company", Standing::Coming, 0)
                },
                ModelRow {
                    best: true,
                    ..model("Holo 3.1 9B", "Made for using apps. The best start for most Macs.", "6.5 GB, sees pictures, by H Company", Standing::Away, 0)
                },
                model("Qwen3.5 4B", "Quick answers with little memory.", "3.4 GB, sees pictures, by Alibaba", Standing::On, 0),
                ModelRow {
                    part: 0.7,
                    progress: "Paused at 6.4 of 9.1 GB".into(),
                    problem: "No internet connection. Only downloads need one.".into(),
                    ..model("MiniCPM5 15B", "Very quick for its size. Reads text only.", "9.1 GB, text only, by OpenBMB", Standing::Paused, 0)
                },
                ModelRow {
                    thinks: true,
                    faster: "With one more file it plans about twice as fast. 1.9 GB.".into(),
                    ..model("MiniCPM-o 5.5", "Large and quick.", "22.3 GB, sees pictures, by OpenBMB", Standing::Here, 1)
                },
                ModelRow { ..model("Muse-Glimmer 1.5 30B", "Careful and clever, but slow.", "17.4 GB, sees pictures, by Meta", Standing::Away, 2) },
            ]));
            main.set_suggestion(4);
            main.set_suggestion_name("MiniCPM-o 5.5".into());
            main.set_name("Ada Lovelace".into());
            main.set_initial("A".into());
            let saved = |words: &str, detail: &str| ActionRow { words: words.into(), detail: detail.into() };
            main.set_saves_actions(true);
            main.set_actions(list(vec![
                saved("pause video", "In Brave Browser on youtube.com. Used 3 times, last today."),
                saved("open new tab", "In Brave Browser. Used once, last yesterday."),
                saved("search for …", "In Brave Browser on duckduckgo.com. Used 5 times, last 4 days ago."),
            ]));
            main.set_shortcuts(list(vec![saved("Searches allrecipes.com directly", "For recipe. Used 3 times, last today.")]));
            main.set_instructions(if dark { "I am a teacher. Use metric units.\nExplain things without technical words." } else { "" }.into());
            main.set_counts(list(vec![4, 1, 1]));
            main.set_has_history(!requests.is_empty());
            main.set_history(list(requests));
            main.set_has_model(name != "tasks-no-model");
            main.set_shortcut("⌃ Space".into());
            main.set_rows(list(vec![
                PermissionRow { state: "Allowed for some apps (Finder, Safari)".into(), help: true, ..control.clone() },
                screen.clone(),
                voice.clone(),
            ]));
            main.global::<AskingState>().set_rows(list(asks(Asked::Mixed)));
            main.set_has_app_list(true);
            main.set_note("macOS shows a small indicator while Helios uses another app. That is normal.".into());
            let app = |name: &str, allowed, waiting| AppRow { name: name.into(), allowed, waiting };
            main.set_apps(list(vec![app("Safari", true, false), app("Mail", false, false), app("Notes", false, true), app("Finder", true, false)]));
            draw(name, dark, if name == "models" { 960 } else { 600 }, 900, &main);
            if name == "models" {
                draw("models-small-window", dark, 560, 720, &main);
                // "Show" on the line about a stronger model, which is further down than a small window reaches.
                click(&main, 614.0, 130.0);
                draw("models-shown", dark, 560, 720, &main);
            }
            if name == "permissions" {
                let ears = PermissionRow { name: "Microphone".into(), state: "Allowed".into(), good: true, button: "".into(), ..voice.clone() };
                main.set_rows(list(vec![control.clone(), screen.clone(), ears]));
                draw("permissions-own-ears", dark, 600, 900, &main);
            }
            if name == "actions" {
                let long = "search for the opening hours of the library on the corner of the market square and read them to me";
                let detail = "In Brave Browser on a-rather-long-name-of-a-site.example.com. Used 12 times, last 30 days ago.";
                main.set_actions(list(vec![saved(long, detail), saved("open new tab", "In Brave Browser. Used once, last yesterday.")]));
                draw("actions-long", dark, 600, 720, &main);
                main.set_actions(list(vec![]));
                main.set_shortcuts(list(vec![]));
                main.set_saves_actions(false);
                main.set_actions_problem("The list could not be saved. It holds until Helios quits.".into());
                draw("actions-none", dark, 600, 900, &main);
            }
        }

        let settings = SettingsWindow::new().unwrap();
        settings.global::<Palette>().set_color_scheme(scheme);
        settings.global::<Theme>().set_still(true);
        settings.set_menu_bar(true);
        settings.set_corner(true);
        settings.set_menu_bar_name("Keep Helios in the menu bar".into());
        let key = |name: &str, keys: &str, problem: &str, listening| KeyRow { name: name.into(), keys: keys.into(), problem: problem.into(), listening };
        settings.set_keys(list(vec![
            key("Open Helios", "⌃ Space", "", false),
            key("Pause or continue", "⌃⌥P", "Another app already uses ⌃⌥P.", false),
            key("Stop", "Escape", "", true),
        ]));
        settings.set_search(if dark { SearchState::Coming } else { SearchState::Away });
        settings.set_search_part(0.4);
        settings.set_search_progress("24 of 60 MB".into());
        settings.set_replies(1);
        settings.set_voice_corner(true);
        settings.set_push_to_talk(true);
        settings.set_dictation("Better listening is on. It runs only here.".into());
        settings.set_dictation_button("Remove".into());
        settings.set_knows("Then Helios does not listen to other people. It learns how you sound from eight sentences and keeps no recording. 27 MB to download, by WeSpeaker, CC-BY-4.0.".into());
        settings.set_knows_button("Set up…".into());
        settings.set_languages_line("English, German. Without better listening, only English is heard.".into());
        let names = [
            "Arabic",
            "Cantonese",
            "Chinese",
            "Czech",
            "Danish",
            "Dutch",
            "English",
            "Filipino",
            "Finnish",
            "French",
            "German",
            "Greek",
            "Hindi",
            "Hungarian",
            "Indonesian",
            "Italian",
            "Japanese",
            "Korean",
            "Macedonian",
            "Malay",
            "Persian",
            "Polish",
            "Portuguese",
            "Romanian",
            "Russian",
            "Spanish",
            "Swedish",
            "Thai",
            "Turkish",
            "Vietnamese",
        ];
        settings.set_languages(list(names.map(|name| LanguageRow { name: name.into(), on: matches!(name, "English" | "German") }).to_vec()));
        draw("settings", dark, 1140, 560, &settings);
        settings.set_choosing_languages(true);
        settings.show().unwrap();
        settings.window().set_size(slint::LogicalSize::new(560.0, 860.0));
        settings.invoke_show_voice();
        draw("settings-languages", dark, 860, 560, &settings);
        for (name, on, problem) in [
            ("settings-logins-off", false, ""),
            ("settings-logins", true, ""),
            ("settings-logins-wrong", true, "That is no shortcut. Write it like cmd+shift+p."),
        ] {
            settings.set_choosing_languages(false);
            settings.set_fills_logins(on);
            settings.set_login_keys_problem(problem.into());
            settings.set_login_keys(if problem.is_empty() { "" } else { "p" }.into());
            settings.invoke_show_logins();
            draw(name, dark, 420, 560, &settings);
        }
        settings.set_choosing_languages(false);
        let word = |heard: &str, meant: &str| OwnWordRow { heard: heard.into(), meant: meant.into() };
        settings.set_own_words(list(vec![
            word("versus code", "VS Code"),
            word("anna lee", "Annaliese"),
            word("the very long name that is always heard in some other way now", "Donaudampfschifffahrtsgesellschaftskapitaensmuetzenhalterung"),
        ]));
        settings.set_choosing_own_words(true);
        settings.set_own_heard("stop".into());
        settings.set_own_meant("go".into());
        settings.set_own_words_problem("Words that stop or pause Helios cannot be changed.".into());
        settings.show().unwrap();
        settings.window().set_size(slint::LogicalSize::new(560.0, 860.0));
        settings.invoke_show_voice();
        draw("settings-own-words", dark, 860, 560, &settings);
        settings.set_choosing_own_words(false);
        settings.set_voice_line("Helios speaks as Heart, made on this computer.".into());
        let voice = |name: &str, detail: &str, button: &str, place: i32| VoiceRow {
            name: name.into(),
            detail: detail.into(),
            button: button.into(),
            chosen: place == 0,
            plays: place == 1,
            warns: place == 5,
            has_clip: place != 7,
        };
        settings.set_voices(list(vec![
            voice("Heart", "A warm voice, American. On this computer, 270 MB.", "", 0),
            voice("Michael", "A calm, low voice, American.", "", 1),
            voice("Emma", "A clear voice, British.", "", 2),
            voice("Phonon", "The smallest and the quickest. On this computer, 155 MB.", "Remove", 3),
            voice("Zonos", "Downloading: 412 MB of 2.0 GB. Helios speaks with it as soon as it is here.", "Pause", 4),
            voice("Chatterbox", "The download stopped. What is already here is kept.", "Try again", 5),
            voice("Qwen", "The largest. Pauses longest before each sentence. 2.5 GB to download, by Qwen, Apache-2.0.", "", 6),
            voice("The voice of this computer", "The one you chose in the settings of the system.", "Change…", 7),
        ]));
        settings.set_choosing_voice(true);
        settings.show().unwrap();
        settings.window().set_size(slint::LogicalSize::new(560.0, 1040.0));
        settings.invoke_show_voice();
        draw("settings-voices", dark, 1040, 560, &settings);
        settings.set_choosing_voice(false);
        settings.set_replies(2);
        settings.set_voice_problem(
            "macOS cannot turn speech into text on this Mac yet. Switch Dictation on, add your language and wait until macOS has loaded it.".into(),
        );
        settings.set_voice_fix("Open Dictation".into());
        settings.show().unwrap();
        settings.window().set_size(slint::LogicalSize::new(560.0, 760.0));
        settings.invoke_show_voice();
        draw("settings-voice", dark, 760, 560, &settings);

        let leaving = settings.global::<Leaving>();
        leaving.set_possible(true);
        leaving.set_unfolded(true);
        leaving.set_models_size("75.2 GB".into());
        leaving.set_models(true);
        settings.show().unwrap();
        settings.window().set_size(slint::LogicalSize::new(560.0, 700.0));
        settings.invoke_show_end();
        draw("settings-uninstall", dark, 700, 560, &settings);

        outside(dark, scheme);
        camera(dark, scheme);

        for page in 0..4 {
            let welcome = WelcomeWindow::new().unwrap();
            welcome.global::<Palette>().set_color_scheme(scheme);
            welcome.global::<Theme>().set_still(true);
            welcome.set_page(page);
            welcome.set_full_access(true);
            welcome.set_has_model(dark);
            welcome.set_name(if dark { "" } else { "Ada" }.into());
            welcome.set_models(list(vec![ModelRow {
                name: "Holo 3.1 9B".into(),
                line: "Made for using apps, and still light.".into(),
                facts: "6.5 GB, sees pictures, by H Company".into(),
                best: true,
                standing: if dark { Standing::Coming } else { Standing::Away },
                part: 0.3,
                progress: "1.9 of 6.5 GB".into(),
                ..Default::default()
            }]));
            welcome.set_control(control.clone());
            welcome.global::<AskingState>().set_rows(list(asks(Asked::Nothing)));
            welcome.global::<AskingState>().set_missing(true);
            draw(&format!("welcome-{}", page + 1), dark, 540, 620, &welcome);
        }
        asking(dark, scheme, &control);
    }
    lines::keyboard();
}
