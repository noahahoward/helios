//! The voice Helios speaks with. One that is not here yet is fetched when it is chosen, and the one before speaks until then. Each can
//! be heard first, from a clip that comes along with Helios: only for that does Helios sound without the orb, and only when asked to.
use super::*;
use helios_engine::Tone;
use helios_models::{
    Fit,
    catalog::{SAMPLE, VOICES, Voice as Named},
};
use helios_platform::SystemPage;
use helios_screens::VoiceRow;
use shelf::{Row, SPEAKS_AS};

/// The voice of this model that the user has chosen, or its first one.
fn chosen(settings: &Settings, model: &str) -> Option<&'static Named> {
    let name = settings.get(&SPEAKS_AS);
    let mut all = VOICES.iter().filter(|voice| voice.model == model);
    all.clone().find(|voice| voice.name == name).or_else(|| all.next())
}

/// How this model should sound.
pub fn tone(settings: &Settings, model: &str) -> Tone {
    chosen(settings, model).map(|voice| Tone { code: voice.code.into(), like: voice.copies.then_some(SAMPLE) }).unwrap_or_default()
}

fn is_first(voice: &Named) -> bool {
    VOICES.iter().find(|other| other.model == voice.model) == Some(voice)
}

impl App {
    fn mouth(&self) -> Option<&Shelf> {
        self.voice.as_ref()?.mouth.as_ref()
    }

    /// The one that speaks now. None for the voice of this computer.
    fn speaks_as(&self) -> Option<&'static Named> {
        chosen(&self.settings, &self.mouth()?.on()?)
    }

    pub(super) fn connect_mouth(&self, window: &SettingsWindow) {
        connect!(self, window,
            on_change_voice => |app| app.desk.open_page(SystemPage::Voice);
            on_choose_voice => |app, row| app.choose_voice(row);
            on_listen_voice => |app, row| app.play_clip(row);
            on_act_voice => |app, row| app.act_on_voice(row);
        );
    }

    /// The row after the last one is the voice of this computer.
    pub(super) fn choose_voice(&self, row: i32) {
        let (Some(voice), Some(shelf)) = (&self.voice, self.mouth()) else { return };
        let named = VOICES.get(row as usize);
        if let Some(named) = named {
            let is_too_big = |row: &Row| matches!(row.fit, Fit::TooBig { .. }) && !matches!(row.standing, Standing::Here | Standing::On);
            if shelf.rows().iter().any(|row| row.entry.name == named.model && is_too_big(row)) {
                return;
            }
        }
        voice.wanted.set(named);
        shelf.want(named.map_or("", |named| named.model));
        self.mouth_changed();
    }

    /// Something was fetched, chosen or removed. What was chosen counts from the moment it is here.
    pub(super) fn mouth_changed(&self) {
        if let (Some(voice), Some(shelf)) = (&self.voice, self.mouth())
            && let Some(wanted) = voice.wanted.get()
            && shelf.on().as_deref() == Some(wanted.model)
        {
            voice.wanted.set(None);
            self.keep(&SPEAKS_AS, wanted.name.to_string());
        }
        self.refresh_settings();
    }

    /// Wait, go on, try again, or give the room on the disk back.
    fn act_on_voice(&self, row: i32) {
        let (Some(shelf), Some(named)) = (self.mouth(), VOICES.get(row as usize)) else { return };
        match shelf.rows().into_iter().find(|row| row.entry.name == named.model).map(|row| row.standing) {
            Some(Standing::Coming(_)) => shelf.pause(named.model),
            Some(Standing::Here) => shelf.remove(named.model),
            _ => self.choose_voice(row),
        }
        self.refresh_settings();
    }

    /// Pressed again, it is quiet.
    pub(super) fn play_clip(&self, row: i32) {
        let Some(voice) = &self.voice else { return };
        let was = voice.clip.get();
        self.stop_clip();
        let clip = VOICES.get(row as usize).and_then(|named| helios_engine::speech::sound(named.clip));
        if let Some(clip) = clip.filter(|_| was.1 != Some(row)) {
            if voice.is_in_use() {
                self.end_voice(); // the open microphone would hear it
            }
            let turn = was.0.wrapping_add(1);
            voice.clip.set((turn, Some(row)));
            voice.sound.play(
                clip,
                Box::new(move |_| {
                    later(move |app| {
                        if let Some(voice) = app.voice.as_ref().filter(|voice| voice.clip.get().0 == turn) {
                            voice.clip.set((turn, None));
                            app.refresh_settings();
                        }
                    });
                }),
            );
        }
        self.refresh_settings();
    }

    pub(super) fn stop_clip(&self) {
        if let Some(voice) = &self.voice
            && let (turn, Some(_)) = voice.clip.get()
        {
            voice.clip.set((turn, None));
            voice.sound.silence();
        }
    }

    pub(super) fn refresh_mouth(&self, window: &SettingsWindow) {
        let (Some(voice), Some(shelf)) = (&self.voice, self.mouth()) else { return };
        let (rows, now, wanted) = (shelf.rows(), self.speaks_as(), voice.wanted.get());
        let line = |(place, named): (usize, &'static Named)| {
            let row = rows.iter().find(|row| row.entry.name == named.model)?;
            // Voices of the same model come and go together. Only one row tells about it.
            let tells = if wanted.is_some_and(|wanted| wanted.model == named.model) { wanted == Some(named) } else { is_first(named) };
            let (detail, button, warns) = words::speaking(named, row, tells);
            Some(VoiceRow {
                name: named.name.into(),
                detail: detail.into(),
                chosen: now == Some(named),
                warns,
                button: button.into(),
                has_clip: true,
                plays: voice.clip.get().1 == Some(place as i32),
            })
        };
        let own = VoiceRow {
            name: "The voice of this computer".into(),
            detail: "The one you chose in the settings of the system.".into(),
            chosen: now.is_none(),
            button: "Change…".into(),
            ..VoiceRow::default()
        };
        window.set_voices(list(VOICES.iter().enumerate().filter_map(line).chain([own]).collect::<Vec<_>>()));
        let speaks =
            now.map_or("Helios speaks with the voice of this computer.".into(), |named| format!("Helios speaks as {}, made on this computer.", named.name));
        window.set_voice_line(speaks.into());
    }
}
