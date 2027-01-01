//! What the bar knows and does. Its window is in `helios-screens`.
use helios_agent::{Attachment, AttachmentKind, Brain, NewTask, TaskOrigin};
use helios_core::id::TaskId;
use helios_platform::App;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FollowUp {
    pub task: TaskId,
    pub request: String,
}

#[derive(Default)]
pub struct Bar {
    pub text: String,
    pub brain: Brain,
    pub follows_up: bool,
    files: Vec<Attachment>,
    follow_up: Option<FollowUp>,
    app: Option<App>,
    history: Vec<String>,
    /// Where the user is in the history, and what they had typed before going there.
    place: Option<(usize, String)>,
}

impl Bar {
    /// `app` is the one in front right now, before the bar takes the keyboard. What was typed last time is still there.
    pub fn open(&mut self, app: Option<App>, history: &[String], follow_up: Option<FollowUp>) {
        // The bar was closed on an earlier request. The history may have grown since, so go back to the user's own words.
        self.keep_edit();
        if let Some((_, draft)) = self.place.take() {
            self.text = draft;
        }
        let (text, files) = (std::mem::take(&mut self.text), std::mem::take(&mut self.files));
        *self = Self { text, files, app, follow_up, history: history.to_vec(), ..Self::default() };
    }

    pub fn files(&self) -> &[Attachment] {
        &self.files
    }

    pub fn follow_up_title(&self) -> Option<String> {
        let mut words = self.follow_up.as_ref()?.request.split_whitespace();
        let start: Vec<_> = words.by_ref().take(4).collect();
        Some(format!("Follow up on “{}{}”", start.join(" "), if words.next().is_some() { "…" } else { "" }))
    }

    /// The request, and an empty bar afterwards. None if there are no words.
    pub fn submit(&mut self) -> Option<NewTask> {
        let mut request = self.text.trim();
        let mut brain = self.brain;
        let (first, rest) = request.split_once(char::is_whitespace).unwrap_or((request, ""));
        if first.eq_ignore_ascii_case("/helper") {
            (brain, request) = (Brain::Helper, rest.trim());
        }
        if request.is_empty() {
            return None;
        }
        let previous = self.follow_up.as_ref().filter(|_| self.follows_up).map(|f| f.task.clone());
        let origin = if previous.is_some() { TaskOrigin::FollowUp } else { TaskOrigin::Typed };
        let task = NewTask {
            is_between: false,
            request: request.into(),
            origin,
            attachments: std::mem::take(&mut self.files),
            camera: None,
            brain,
            previous,
            starting_app: self.app.clone(),
        };
        self.text.clear();
        self.place = None;
        Some(task)
    }

    /// An earlier request the user changed is their newest draft. Without this, the next arrow would throw the change away.
    fn keep_edit(&mut self) {
        if let Some((index, draft)) = &mut self.place
            && self.history.get(*index) != Some(&self.text)
        {
            *draft = self.text.clone();
        }
    }

    pub fn earlier(&mut self) {
        self.keep_edit();
        let next = self.place.as_ref().map_or(0, |(index, _)| index + 1);
        if let Some(request) = self.history.get(next) {
            let draft = self.place.take().map_or_else(|| self.text.clone(), |(_, draft)| draft);
            self.place = Some((next, draft));
            self.text = request.clone();
        }
    }

    /// Words from elsewhere, to be looked at before they are sent. What was typed is one step down with the arrow keys.
    pub fn put(&mut self, words: &str) {
        self.keep_edit();
        let draft = self.place.take().map_or_else(|| std::mem::take(&mut self.text), |(_, draft)| draft);
        self.history.insert(0, words.into());
        self.place = Some((0, draft));
        self.text = words.into();
    }

    pub fn later(&mut self) {
        self.keep_edit();
        match self.place.take() {
            Some((0, draft)) => self.text = draft,
            Some((index, draft)) => {
                self.text = self.history[index - 1].clone();
                self.place = Some((index - 1, draft));
            }
            None => {}
        }
    }

    /// Each file only once. What cannot be read is left out.
    pub fn attach(&mut self, paths: impl IntoIterator<Item = PathBuf>) {
        for path in paths {
            if self.files.iter().any(|file| file.path == path) {
                continue;
            }
            let Ok(facts) = path.metadata() else { continue };
            let ending = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            let kind = match ending.as_str() {
                _ if facts.is_dir() => AttachmentKind::Folder,
                "png" | "jpg" | "jpeg" | "heic" | "gif" | "webp" | "tif" | "tiff" | "bmp" => AttachmentKind::Picture,
                _ => AttachmentKind::File,
            };
            self.files.push(Attachment { path, kind, bytes: if facts.is_dir() { 0 } else { facts.len() } });
        }
    }

    pub fn remove(&mut self, index: usize) {
        if index < self.files.len() {
            self.files.remove(index);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use helios_platform::AppId;

    fn safari() -> App {
        App { pid: 7, id: AppId("com.apple.Safari".into()), name: "Safari".into() }
    }
    fn bar(text: &str) -> Bar {
        let mut bar = Bar::default();
        bar.open(Some(safari()), &["newest".into(), "older".into()], None);
        bar.text = text.into();
        bar
    }

    #[test]
    fn sends_the_request_with_the_app_that_was_in_front() {
        let mut bar = bar("  Make a folder  ");
        assert_eq!(bar.submit(), Some(NewTask { starting_app: Some(safari()), ..NewTask::new("Make a folder") }));
        assert!(bar.text.is_empty() && bar.submit().is_none(), "sent once");
    }

    #[test]
    fn nothing_is_sent_without_words() {
        for text in ["", " \n ", "/helper", "/helper  "] {
            let mut bar = bar(text);
            assert_eq!((bar.submit(), bar.text.as_str()), (None, text));
        }
    }

    #[test]
    fn helper_is_chosen_with_the_menu_or_with_a_slash() {
        let mut chosen = bar("summarise this");
        chosen.brain = Brain::Helper;
        assert_eq!(chosen.submit().unwrap().brain, Brain::Helper);
        let typed = bar("/Helper summarise that").submit().unwrap();
        assert_eq!((typed.brain, typed.request.as_str()), (Brain::Helper, "summarise that"));
        assert_eq!(bar("/helpers are nice").submit().unwrap().brain, Brain::Main);
        chosen.open(None, &[], None);
        assert_eq!(chosen.brain, Brain::Main, "only for one request");
    }

    #[test]
    fn a_draft_waits_for_the_next_time() {
        let mut bar = bar("half a thought");
        bar.open(Some(safari()), &[], None);
        assert_eq!(bar.text, "half a thought");
    }

    #[test]
    fn a_draft_waits_when_the_bar_closes_on_an_earlier_request() {
        let mut bar = bar("draft");
        bar.earlier();
        bar.open(None, &["newer still".into(), "newest".into()], None);
        assert_eq!(bar.text, "draft");
    }

    #[test]
    fn a_changed_earlier_request_is_kept() {
        let mut bar = bar("draft");
        bar.earlier();
        bar.text = "newest, changed".into();
        bar.earlier();
        assert_eq!(bar.text, "older");
        bar.later();
        bar.later();
        assert_eq!(bar.text, "newest, changed");
        bar.earlier();
        bar.text = "changed again".into();
        bar.open(None, &[], None);
        assert_eq!(bar.text, "changed again");
    }

    #[test]
    fn up_arrow_brings_back_earlier_requests() {
        let mut bar = bar("draft");
        let mut seen = vec![];
        for up in [true, true, true, false, false, false] {
            if up {
                bar.earlier()
            } else {
                bar.later()
            }
            seen.push(bar.text.clone());
        }
        assert_eq!(seen, ["newest", "older", "older", "newest", "draft", "draft"]);
    }

    #[test]
    fn words_from_elsewhere_do_not_lose_the_draft() {
        let mut bar = bar("half a thought");
        bar.put("asked before");
        assert_eq!(bar.text, "asked before");
        bar.later();
        assert_eq!(bar.text, "half a thought");
        bar.put("asked before");
        bar.open(None, &[], None);
        assert_eq!(bar.text, "half a thought", "closed without sending");
        bar.put("again");
        assert_eq!(bar.submit().unwrap().request, "again");
    }

    #[test]
    fn follows_up_on_the_task_before() {
        let (mut bar, task) = (Bar::default(), TaskId::new());
        bar.open(None, &[], Some(FollowUp { task: task.clone(), request: "Make a folder called Receipts on my desktop".into() }));
        assert_eq!(bar.follow_up_title().as_deref(), Some("Follow up on “Make a folder called…”"));
        bar.text = "a new thing".into();
        assert_eq!(bar.submit().unwrap().previous, None, "only if the user wants it");
        (bar.text, bar.follows_up) = ("and one for 2027".into(), true);
        let sent = bar.submit().unwrap();
        assert_eq!((sent.previous, sent.origin), (Some(task), TaskOrigin::FollowUp));
    }

    #[test]
    fn files_come_along() {
        let folder = std::env::temp_dir().join(format!("helios-bar-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (note, photo) = (folder.join("note.txt"), folder.join("photo.PNG"));
        std::fs::write(&note, "hello").unwrap();
        std::fs::write(&photo, [1, 2]).unwrap();
        let mut bar = bar("what is this?");
        bar.attach([note.clone(), photo, folder.clone(), note, folder.join("missing")]);
        std::fs::remove_dir_all(&folder).unwrap();
        let kinds: Vec<_> = bar.files().iter().map(|f| f.kind).collect();
        assert_eq!(kinds, [AttachmentKind::File, AttachmentKind::Picture, AttachmentKind::Folder], "each only once");
        assert_eq!(bar.files()[0].bytes, 5);
        bar.remove(1);
        bar.remove(9);
        assert_eq!((bar.submit().unwrap().attachments.len(), bar.files().len()), (2, 0));
    }
}
