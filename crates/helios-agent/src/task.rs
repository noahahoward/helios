use helios_core::{Problem, StopToken, id::TaskId};
use helios_platform::App;

/// Which model works on a task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Brain {
    #[default]
    Main,
    Helper,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TaskOrigin {
    #[default]
    Typed,
    Spoken,
    FollowUp,
    Handoff,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachmentKind {
    File,
    Folder,
    Picture,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attachment {
    pub path: std::path::PathBuf,
    pub kind: AttachmentKind,
    pub bytes: u64,
}

/// The frame of the camera that goes with one question, as a JPEG. It is kept in memory only, is gone with the question, and
/// a print of a task does not show it.
#[derive(Clone, PartialEq, Eq)]
pub struct CameraPicture(pub Vec<u8>);

impl std::fmt::Debug for CameraPicture {
    fn fmt(&self, to: &mut std::fmt::Formatter) -> std::fmt::Result {
        to.write_str("CameraPicture")
    }
}

/// What the user asks for.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NewTask {
    pub request: String,
    pub origin: TaskOrigin,
    pub attachments: Vec<Attachment>,
    /// Set while the camera is on in the bar.
    pub camera: Option<CameraPicture>,
    pub brain: Brain,
    /// The task this one follows up on.
    pub previous: Option<TaskId>,
    /// The app that was in front when the user asked. The task starts there.
    pub starting_app: Option<App>,
    /// Added to a task that runs, but not for it: this is done at once, and then that task goes on.
    pub is_between: bool,
}

impl NewTask {
    pub fn new(request: impl Into<String>) -> Self {
        Self { request: request.into(), ..Self::default() }
    }

    /// Whether files or a picture come with the words. A model has to read those, and what is in them is no word of the user.
    pub fn brings_more(&self) -> bool {
        !self.attachments.is_empty() || self.camera.is_some()
    }
}

/// What a task is doing right now, in the words of the status display.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Starting(String),
    Reading(String),
    Thinking,
    Saying(String),
    /// The answer so far, while it is being written.
    Answering(String),
    Checking,
    WaitingForUser,
    Paused,
    Helper(String),
    Stopping,
    Stopped,
    Done(String),
    /// With what the model says about it.
    Unconfirmed(String),
    /// The model says that something was done or will be, and it was not. The text ends with what is really so.
    NotDone(String),
    /// Something the user asked to be told now. It stays until somebody has seen it.
    Reminder(String),
    Failed(Problem),
}

impl Phase {
    pub fn text(&self) -> String {
        match self {
            Self::Idle => String::new(),
            Self::Starting(model) => format!("Starting {model}…"),
            Self::Reading(app) => format!("Reading {app}"),
            Self::Thinking => "Thinking…".into(),
            Self::Saying(words) | Self::Answering(words) => words.clone(),
            Self::Checking => "Checking the result".into(),
            Self::WaitingForUser => "Waiting for you".into(),
            Self::Paused => "Paused. You are in control.".into(),
            Self::Helper(line) => line.clone(),
            Self::Stopping => "Stopping…".into(),
            Self::Stopped => "Stopped".into(),
            Self::Done(answer) if answer.is_empty() => "Done".into(),
            Self::Done(answer) => answer.clone(),
            Self::NotDone(answer) => answer.clone(),
            Self::Reminder(about) => format!("Reminder: {about}"),
            Self::Unconfirmed(answer) if answer.is_empty() => "Finished, but I could not confirm it".into(),
            Self::Unconfirmed(answer) => format!("{answer}\n\nHelios could not see for sure that it worked."),
            Self::Failed(problem) => problem.message(),
        }
    }

    /// Something is going on that can be stopped.
    pub fn is_running(&self) -> bool {
        !matches!(self, Self::Idle) && !self.is_over()
    }

    pub fn is_over(&self) -> bool {
        matches!(self, Self::Stopped | Self::Done(_) | Self::Unconfirmed(_) | Self::NotDone(_) | Self::Reminder(_) | Self::Failed(_))
    }
}

/// Whoever works on tasks. Runs on a thread of its own.
/// None of these has a default: whoever stands between the interface and the one that works has to pass each of them on. Two that had one were forgotten there, and for seven versions
/// nothing was read ahead while the user spoke.
pub trait Runner: Send + Sync {
    /// Returns when the task is over, and soon after the token was tripped. The last phase reported is how it ended.
    fn run(&self, task: NewTask, stop: StopToken, report: &dyn Fn(Phase));
    /// The user adds something to the running task. Comes back if that is over already, even if nobody has heard of it yet.
    fn add(&self, addition: NewTask) -> Option<NewTask>;
    /// The user has pressed a shortcut of Helios. That is not taking over.
    fn shortcut(&self);
    /// The user has deleted history. What is held in memory of what they had written goes with it.
    fn forget(&self);
    /// The user has said or pressed "go on" while the task runs. A task that waits for them goes on.
    fn go_on(&self);
    /// What the user has said or typed so far, in the middle of a sentence that is certainly for Helios. Until `read_ahead` ends it is planned for, and an app that it
    /// surely is about may be opened. Nothing else, because the sentence may still end in another way.
    fn hears(&self, so_far: &str);
    /// The user has begun to speak or to type. Until this is no longer wanted, the window in front is read ahead, so that the order
    /// itself meets a model that has seen the screen already. `from`: where they were, while Helios' own window is in front.
    fn read_ahead(&self, from: Option<&helios_platform::App>, is_wanted: &dyn Fn() -> bool);
}

#[cfg(test)]
mod tests {
    use super::*;
    use helios_core::ErrorCode;

    #[test]
    fn phases_have_words() {
        for (phase, text) in [
            (Phase::Starting("MiniCPM-o 5.5".into()), "Starting MiniCPM-o 5.5…"),
            (Phase::Reading("Safari".into()), "Reading Safari"),
            (Phase::Saying("Opening the Save dialog".into()), "Opening the Save dialog"),
            (Phase::Helper("Thinking it through…".into()), "Thinking it through…"),
            (Phase::Done("It is 441.".into()), "It is 441."),
            (Phase::Done(String::new()), "Done"),
            (Phase::Failed(Problem::new(ErrorCode::Stuck)), "Helios is stuck."),
        ] {
            assert_eq!(phase.text(), text);
        }
    }

    /// Stop and pause must be there exactly as long as something can be stopped.
    #[test]
    fn what_can_be_done() {
        for phase in [Phase::Thinking, Phase::Checking, Phase::WaitingForUser, Phase::Paused, Phase::Stopping] {
            assert!(phase.is_running() && !phase.is_over(), "{phase:?}");
        }
        for phase in [
            Phase::Stopped,
            Phase::Done("x".into()),
            Phase::Unconfirmed(String::new()),
            Phase::NotDone("x".into()),
            Phase::Failed(Problem::new(ErrorCode::Stuck)),
        ] {
            assert!(!phase.is_running() && phase.is_over(), "{phase:?}");
        }
        assert!(!Phase::Idle.is_running() && !Phase::Idle.is_over());
    }
}
