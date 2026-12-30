//! Draws every screen into target/pictures, in light and dark, for a person to look at. No window appears. The tests only make
//! sure that something is drawn.
use helios_screens::*;
use slint::{
    ComponentHandle, ModelRc, PhysicalSize, PlatformError, Rgb8Pixel, SharedPixelBuffer, VecModel,
    platform::{
        Platform, WindowAdapter,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    },
};
use std::{cell::RefCell, fs, path::Path, rc::Rc};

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
    let window = LAST.with(|last| last.borrow().clone()).expect("a window");
    screen.show().unwrap();
    screen.window().dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged { scale_factor: 2.0 });
    window.set_size(PhysicalSize::new(width * 2, height * 2));
    let mut picture = SharedPixelBuffer::<Rgb8Pixel>::new(width * 2, height * 2);
    window.request_redraw();
    slint::platform::update_timers_and_animations();
    assert!(window.draw_if_needed(|renderer| {
        renderer.render(picture.make_mut_slice(), width as usize * 2);
    }));
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/pictures");
    fs::create_dir_all(&folder).unwrap();
    let mut file = format!("P6\n{} {}\n255\n", width * 2, height * 2).into_bytes();
    file.extend(picture.as_bytes());
    fs::write(folder.join(format!("{name}-{}.ppm", if dark { "dark" } else { "light" })), file).unwrap();
    let first = picture.as_slice()[0];
    assert!(picture.as_slice().iter().any(|pixel| *pixel != first), "{name} is empty");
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
            ("tasks-empty", 0, vec![]),
            ("tasks-no-model", 0, vec![]),
            ("tasks", 0, vec!["Make a folder called Receipts".into(), "What is 18% of 2,450?".into()]),
            ("models", 1, vec![]),
            ("permissions", 2, vec![]),
            ("account", 3, vec![]),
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
                model("Qwen3.5 4B", "Quick answers with little memory.", "3.4 GB, sees pictures, by Alibaba", Standing::Here, 0),
                ModelRow {
                    part: 0.7,
                    progress: "Paused at 6.4 of 9.1 GB".into(),
                    problem: "No internet connection. Only downloads need one.".into(),
                    ..model("MiniCPM5 15B", "Very quick for its size. Reads text only.", "9.1 GB, text only, by OpenBMB", Standing::Paused, 0)
                },
                model("MiniCPM-o 5.5", "Large and quick.", "22.3 GB, sees pictures, by OpenBMB", Standing::On, 1),
                ModelRow { ..model("Muse-Glimmer 1.5 30B", "Careful and clever, but slow.", "17.4 GB, sees pictures, by Meta", Standing::Away, 2) },
            ]));
            main.set_name("Ada Lovelace".into());
            main.set_initial("A".into());
            main.set_instructions(if dark { "I am a teacher. Use metric units.\nExplain things without technical words." } else { "" }.into());
            main.set_counts(list(vec![4, 1, 1]));
            main.set_requests(list(requests));
            main.set_has_model(name != "tasks-no-model");
            main.set_shortcut("⌃ Space".into());
            main.set_rows(list(vec![PermissionRow { state: "Allowed for some apps (Finder, Safari)".into(), help: true, ..control.clone() }, screen.clone()]));
            main.set_has_app_list(true);
            main.set_note("macOS shows a small indicator while Helios uses another app. That is normal.".into());
            let app = |name: &str, allowed, waiting| AppRow { name: name.into(), allowed, waiting };
            main.set_apps(list(vec![app("Safari", true, false), app("Mail", false, false), app("Notes", false, true), app("Finder", true, false)]));
            draw(name, dark, if name == "models" { 960 } else { 600 }, 900, &main);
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
        draw("settings", dark, 800, 560, &settings);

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
            welcome.set_screen(screen.clone());
            welcome.set_steps("In System Settings: switch Helios on, then choose all apps or the ones you want. Come back here afterwards.".into());
            draw(&format!("welcome-{}", page + 1), dark, 540, 620, &welcome);
        }
    }
}
