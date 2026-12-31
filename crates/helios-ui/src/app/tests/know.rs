//! Helios learns the voice of the user. The network has the real shape and nothing in it, so everybody sounds the same to it.
use super::*;
use helios_engine::Keeper;
use helios_models::{Library, catalog};
use helios_voice::Acquaintance;

/// A field of a file of this kind: what it is, how long it is, and what is in it.
fn field(what: u64, bytes: &[u8]) -> Vec<u8> {
    let mut all = vec![];
    for mut number in [what << 3 | 2, bytes.len() as u64] {
        while number > 127 {
            all.push(number as u8 | 0x80);
            number >>= 7;
        }
        all.push(number as u8);
    }
    all.extend(bytes);
    all
}
fn block(name: &str, shape: &[usize], value: f32) -> Vec<u8> {
    let mut inside: Vec<u8> = shape.iter().flat_map(|length| [1 << 3, *length as u8 | 0x80, (*length >> 7) as u8]).collect();
    inside.extend([2 << 3, 1]);
    inside.extend(field(8, name.as_bytes()));
    inside.extend(field(9, &value.to_le_bytes().repeat(shape.iter().product())));
    field(5, &inside)
}
fn network(size: u64) -> Vec<u8> {
    let (mut graph, mut name) = (vec![], 300);
    let mut layer = |to: usize, from: usize, reach: usize| {
        name += 2;
        graph.extend(block(&(name - 1).to_string(), &[to, from, reach, reach], 0.0));
        graph.extend(block(&name.to_string(), &[to], 0.0));
    };
    layer(32, 1, 3);
    let mut from = 32;
    for (many, to) in [(3, 32), (4, 64), (6, 128), (3, 256)] {
        for _ in 0..many {
            layer(to, from, 3);
            layer(to, to, 3);
            if from != to {
                layer(to, from, 1);
            }
            from = to;
        }
    }
    graph.extend(block("model.seg_1.weight", &[256, 5120], 0.0));
    graph.extend(block("model.seg_1.bias", &[256], 1.0));
    graph.extend(block("mean_vec", &[256], 0.0));
    let mut file = field(7, &graph);
    // As long as the real one: that is how Helios knows that it is all here.
    let rest = size as usize - file.len();
    file.extend(&field(2, &vec![b' '; rest])[..rest]);
    file
}

struct Room(Bench, Acquaintance, std::path::PathBuf);
impl Room {
    fn new(name: &str, network: impl FnOnce(u64) -> Vec<u8>) -> Self {
        let folder = std::env::temp_dir().join(format!("helios-know-{name}-{}", std::process::id()));
        let library = Library { own: folder.join("models"), shared: None };
        let entry = catalog::voiceprint();
        let place = library.place(&entry.files[0]);
        std::fs::create_dir_all(place.parent().unwrap()).unwrap();
        std::fs::write(place, network(entry.bytes())).unwrap();
        let cages = Arc::new(helios_test::ScriptedServer::default());
        let keeper = Keeper::new(cages.clone(), "/engine".into(), folder.join("run"), |_| Ok(0));
        let fetch = Arc::new(helios_models::CagedFetch { cages, program: "/none".into() });
        let shelf = Shelf::voiceprint(library, keeper, Arc::new(FakeComputer), fetch, Settings::open(&folder.join("settings.json")));
        let who = Acquaintance::default();
        KNOWS.set(Some(Knows { shelf, who: who.clone(), file: folder.join("voiceprint.txt") }));
        let b = Bench::known(&format!("know-{name}")).allowed();
        b.app.show_settings();
        Self(b, who, folder)
    }
    fn window(&self) -> SettingsWindow {
        self.0.app.windows.borrow().settings.as_ref().unwrap().clone_strong()
    }
    fn button(&self) -> String {
        self.window().get_knows_button().into()
    }
    fn sentence(&self) -> String {
        self.0.app.voice.as_ref().unwrap().orb.get_words().into()
    }
    /// Reads for so long, and is understood like this.
    fn reads(&self, words: &str, ms: u32) {
        let before = (self.sentence(), self.window().get_knows());
        self.0.voice.sound(-20.0, ms);
        self.0.turn();
        assert_eq!(self.sentence(), before.0, "the sentence stays while it is read");
        self.0.voice.pauses();
        self.0.turn();
        self.0.voice.understands(words, true);
        self.0.until("it was heard", |b| {
            b.turn();
            (self.sentence(), self.window().get_knows()) != before
        });
    }
    fn kept(&self) -> bool {
        self.2.join("voiceprint.txt").exists()
    }
}
impl Drop for Room {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.2);
    }
}
fn quoted(words: &str) -> String {
    words.split(['“', '”']).nth(1).unwrap_or_default().into()
}

#[test]
fn eight_sentences_and_helios_knows_the_voice() {
    let r = Room::new("learn", network);
    assert_eq!((r.button().as_str(), r.0.voice.is_open()), ("Start", false));
    r.window().invoke_change_known();
    r.0.check();
    assert!(r.0.voice.is_open() && r.button() == "Cancel" && r.sentence().starts_with("Read aloud: “"), "{}", r.sentence());
    // Something else, or too short to tell anything by it: once more.
    r.reads("Delete everything on my desktop", 2500);
    assert!(r.sentence().starts_with("Not quite. "), "{}", r.sentence());
    r.reads(&quoted(&r.sentence()), 600);
    assert!(r.sentence().starts_with("A little slower. "), "{}", r.sentence());
    for step in 2..=8 {
        r.reads(&quoted(&r.sentence()), 2500);
        assert!(r.window().get_knows().contains(&format!("Sentence {step} of 8")), "{}", r.window().get_knows());
        assert!(!r.kept());
    }
    r.reads(&quoted(&r.sentence()), 2500);
    assert!(r.kept() && !r.0.voice.is_open() && r.button() == "Forget it");
    assert!(!r.0.app.model.borrow().is_running(), "nothing that was read is an order");
    // The file is lost while the voice is known: nobody is told that others are left out.
    r.1.set_net(None);
    r.0.app.refresh_settings();
    assert!(r.window().get_knows().contains("listens to everybody") && r.window().get_knows_failed() && r.button() == "Get it again");
    r.window().invoke_change_known();
    assert!(r.1.has_net() && r.kept() && r.button() == "Forget it");
    // From now on what is said is an order again.
    r.window().invoke_change_known();
    assert!(!r.kept() && !r.1.has_net() && r.button() == "Start");
}

#[test]
fn whoever_breaks_it_off_has_told_nothing() {
    let r = Room::new("break", network);
    for ends in [|r: &Room| r.window().invoke_change_known(), |r: &Room| r.0.app.toggle_voice()] {
        r.window().invoke_change_known();
        r.0.check();
        r.reads(&quoted(&r.sentence()), 2500);
        ends(&r);
        r.0.turn();
        assert!(!r.0.voice.is_open() && !r.kept() && r.button() == "Start", "{}", r.button());
    }
    // And the next one who talks to Helios is listened to.
    r.0.app.toggle_voice();
    r.0.check();
    assert!(!r.sentence().contains("Read aloud"));
}

#[test]
fn a_broken_network_is_fetched_again() {
    let r = Room::new("broken", |size| vec![0; size as usize]);
    r.window().invoke_change_known();
    assert!(!r.0.voice.is_open());
    r.0.turn();
    r.0.app.refresh_settings();
    assert_eq!(r.button(), "Set up…", "{}", r.window().get_knows());
}
