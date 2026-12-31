//! Choosing the voice of Helios. Nothing is downloaded and nothing is heard.
use super::*;
use helios_engine::Keeper;
use helios_models::catalog::{self, VOICES};
use shelf::SPEAKS_AS;

/// Whoever is asked for a file refuses it.
struct Refuses;
impl helios_models::Fetch for Refuses {
    fn open(&self, _: &str, _: u64) -> helios_core::Result<Box<dyn std::io::Read + Send>> {
        Err(Problem::new(ErrorCode::DownloadBlockedHost))
    }
}

/// The models that speak, of which these are here: the files have their size and take no room.
fn mouth(name: &str, here: &[&str]) -> (Shelf, std::path::PathBuf) {
    let folder = std::env::temp_dir().join(format!("helios-mouth-{name}-{}", std::process::id()));
    let library = helios_models::Library { own: folder.clone(), shared: None };
    for file in catalog::voices().iter().filter(|entry| here.contains(&entry.name.as_str())).flat_map(|entry| &entry.files) {
        let place = library.place(file);
        std::fs::create_dir_all(place.parent().unwrap()).unwrap();
        std::fs::File::create(place).unwrap().set_len(file.bytes).unwrap();
    }
    let keeper = Keeper::new(Arc::new(helios_test::ScriptedServer::default()), "/engine".into(), folder.join("run"), |_| Ok(1));
    let shelf = Shelf::voices(library, keeper, Arc::new(FakeComputer), Arc::new(Refuses), Settings::open(&folder.join("settings.json")));
    (shelf, folder)
}
fn place(name: &str) -> i32 {
    VOICES.iter().position(|voice| voice.name == name).unwrap() as i32
}
struct Page(Bench, Shelf, std::path::PathBuf);
impl Page {
    fn new(name: &str, here: &[&str]) -> Self {
        let (shelf, folder) = mouth(name, here);
        MOUTH.set(Some(shelf.clone()));
        let b = Bench::known(&format!("mouth-{name}")).allowed();
        b.app.show_settings();
        Self(b, shelf, folder)
    }
    fn window(&self) -> SettingsWindow {
        self.0.app.windows.borrow().settings.as_ref().unwrap().clone_strong()
    }
    fn rows(&self) -> Vec<helios_screens::VoiceRow> {
        slint::Model::iter(&self.window().get_voices()).collect()
    }
    fn chosen(&self) -> Vec<String> {
        self.rows().into_iter().filter(|row| row.chosen).map(|row| row.name.into()).collect()
    }
    fn row(&self, name: &str) -> helios_screens::VoiceRow {
        self.rows().into_iter().find(|row| row.name == name).unwrap()
    }
}
impl Drop for Page {
    fn drop(&mut self) {
        self.1.end();
        let _ = std::fs::remove_dir_all(&self.2);
    }
}

#[test]
fn the_voice_of_the_computer_speaks_until_another_is_chosen() {
    let p = Page::new("choose", &["Kokoro"]);
    assert_eq!((p.rows().len(), p.chosen()), (VOICES.len() + 1, vec!["The voice of this computer".to_string()]));
    for name in ["Emma", "Heart", "Michael"] {
        p.window().invoke_choose_voice(place(name));
        assert_eq!(p.chosen(), [name]);
        assert!(p.window().get_voice_line().contains(name));
        assert_eq!(super::super::tone(&p.0.app.settings, "Kokoro").code, VOICES[place(name) as usize].code);
    }
    p.window().invoke_choose_voice(VOICES.len() as i32);
    assert_eq!((p.chosen(), p.1.on()), (vec!["The voice of this computer".to_string()], None));
    p.window().invoke_act_voice(place("Heart"));
    assert!(p.1.rows().iter().all(|row| row.standing == Standing::Away), "it was removed");
}

/// The old voice speaks until the new one is here, also if the download breaks off.
#[test]
fn a_voice_that_has_to_be_fetched_counts_only_once_it_is_here() {
    let p = Page::new("fetch", &["Kokoro"]);
    p.window().invoke_choose_voice(place("Emma"));
    p.window().invoke_choose_voice(place("Phonon"));
    assert_eq!(p.chosen(), ["Emma"]);
    let end = Instant::now() + Duration::from_secs(5);
    while p.1.rows().iter().any(|row| matches!(row.standing, Standing::Coming(_))) {
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(5));
    }
    p.0.app.mouth_changed();
    let phonon = p.row("Phonon");
    assert_eq!((p.chosen(), phonon.warns, phonon.button.as_str()), (vec!["Emma".to_string()], true, "Try again"), "{}", phonon.detail);
    assert_eq!(p.0.app.settings.get(&SPEAKS_AS), "Emma");
}

#[test]
fn a_clip_is_heard_before_anything_is_downloaded() {
    let p = Page::new("clip", &[]);
    p.0.voice.watch(|| ()); // the one sound that comes without the orb
    p.window().invoke_listen_voice(place("Zonos"));
    assert!(p.0.voice.is_playing() && p.row("Zonos").plays && !p.0.voice.is_open());
    p.window().invoke_listen_voice(place("Heart"));
    assert!(p.0.voice.is_playing() && p.row("Heart").plays && !p.row("Zonos").plays, "only one at a time");
    p.window().invoke_listen_voice(place("Heart"));
    assert!(!p.0.voice.is_playing() && !p.row("Heart").plays);
    // Whoever talks to Helios does not want to hear it.
    p.window().invoke_listen_voice(place("Emma"));
    p.0.app.toggle_voice();
    assert!(p.0.voice.is_open() && !p.0.voice.is_playing());
    p.window().invoke_listen_voice(place("Emma"));
    assert!(!p.0.voice.is_open() && p.0.voice.is_playing(), "and the microphone does not hear the clip");
    assert!(p.1.rows().iter().all(|row| row.standing == Standing::Away) && p.1.on().is_none());
}

#[test]
fn every_clip_can_be_played() {
    for voice in VOICES {
        let clip = helios_engine::speech::sound(voice.clip).unwrap();
        assert!((1.0..5.0).contains(&clip.lasts().as_secs_f64()), "{}", voice.name);
    }
    assert!(helios_engine::speech::sound(catalog::SAMPLE.0).is_some());
}
