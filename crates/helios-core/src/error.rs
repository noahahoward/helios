//! Everything that can go wrong in a way the user should hear about, and the words for it: what happened, in plain language,
//! and at most one thing to do about it.
use std::fmt;

pub type Result<T> = std::result::Result<T, Problem>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub code: ErrorCode,
    /// The app, model or file named in the message.
    pub subject: Option<String>,
    /// For developers, never shown and never logged. Except what begins with "check: ", which is fixed words of our own and goes into the journal.
    pub detail: String,
}

/// What the button of a message does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorAction {
    AddLocalModel,
    AllowApp,
    AllowScreen,
    CheckFiles,
    ChooseDevice,
    Continue,
    DownloadFile,
    GetVisionFile,
    InstallSearch,
    LocateFile,
    MoveApp,
    OpenModels,
    OpenOwnSettings,
    OpenSettings,
    Quit,
    ResumeDownload,
    SetUpVoice,
    ShowLog,
    Takeover,
    TryAgain,
    UseBuiltInMicrophone,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorButton {
    pub title: String,
    pub action: ErrorAction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ErrorCode {
    Stopped,
    StopIncomplete,
    ShortcutTaken,
    SessionLocked,
    ControlNotAllowed,
    ElevatedApp,
    InputBlocked,
    ScreenNotAllowed,
    MicrophoneNotAllowed,
    SpeechNotAllowed,
    CameraNotAllowed,
    CameraStaysHere,
    NoModel,
    NotEnoughMemory,
    UnsupportedModel,
    WrongVisionFile,
    VisionFileOnly,
    MissingModelFile,
    ModelMoved,
    ModelChanged,
    ModelNeedsLogin,
    RepoNotFound,
    NoGguf,
    NotEnoughDisk,
    NoInternet,
    DownloadFailed,
    DownloadCorrupt,
    DownloadBlockedHost,
    EngineMissing,
    EngineLoadTimeout,
    EngineCrashed,
    EngineRefused,
    ContextTooLong,
    MemoryPressure,
    BadReply,
    Stuck,
    TargetChanged,
    TargetGone,
    SecureField,
    BlockedByRule,
    VaultInFront,
    UserDeclined,
    AppNotFound,
    AppDidNotOpen,
    AppQuit,
    AppFrozen,
    FileNotFound,
    FileNotReadable,
    ModelCannotSee,
    PathNotAllowed,
    NoHelper,
    HandoffNoResult,
    HandoffTimeout,
    HandoffFailed,
    VoiceFilesMissing,
    LanguageNotSupported,
    NoMicrophone,
    /// Too noisy or too narrow to tell voices apart, and the computer's own microphone can be taken instead.
    PoorMicrophone,
    /// The same, with nothing else to take.
    PoorMicrophoneAlone,
    NoCamera,
    AudioFailed,
    ListeningFailed,
    VoiceEngineClosed,
    DatabaseFailed,
    DatabaseNewer,
    Translocated,
    SearchNotInstalled,
    SearchFailed,
    OutsideKey,
    OutsideLimit,
    OutsideUnreachable,
    OutsideNoKey,
    OutsideBlocked,
    OutsideMoved,
    OutsideRefused,
    OutsideNoPictures,
    ControllerStuck,
    Unsupported,
}

impl ErrorCode {
    pub const ALL: &[ErrorCode] = &[
        ErrorCode::Stopped,
        ErrorCode::StopIncomplete,
        ErrorCode::ShortcutTaken,
        ErrorCode::SessionLocked,
        ErrorCode::ControlNotAllowed,
        ErrorCode::ElevatedApp,
        ErrorCode::InputBlocked,
        ErrorCode::ScreenNotAllowed,
        ErrorCode::MicrophoneNotAllowed,
        ErrorCode::SpeechNotAllowed,
        ErrorCode::CameraNotAllowed,
        ErrorCode::CameraStaysHere,
        ErrorCode::NoModel,
        ErrorCode::NotEnoughMemory,
        ErrorCode::UnsupportedModel,
        ErrorCode::WrongVisionFile,
        ErrorCode::VisionFileOnly,
        ErrorCode::MissingModelFile,
        ErrorCode::ModelMoved,
        ErrorCode::ModelChanged,
        ErrorCode::ModelNeedsLogin,
        ErrorCode::RepoNotFound,
        ErrorCode::NoGguf,
        ErrorCode::NotEnoughDisk,
        ErrorCode::NoInternet,
        ErrorCode::DownloadFailed,
        ErrorCode::DownloadCorrupt,
        ErrorCode::DownloadBlockedHost,
        ErrorCode::EngineMissing,
        ErrorCode::EngineLoadTimeout,
        ErrorCode::EngineCrashed,
        ErrorCode::EngineRefused,
        ErrorCode::ContextTooLong,
        ErrorCode::MemoryPressure,
        ErrorCode::BadReply,
        ErrorCode::Stuck,
        ErrorCode::TargetChanged,
        ErrorCode::TargetGone,
        ErrorCode::SecureField,
        ErrorCode::BlockedByRule,
        ErrorCode::VaultInFront,
        ErrorCode::UserDeclined,
        ErrorCode::AppNotFound,
        ErrorCode::AppDidNotOpen,
        ErrorCode::AppQuit,
        ErrorCode::AppFrozen,
        ErrorCode::FileNotFound,
        ErrorCode::FileNotReadable,
        ErrorCode::ModelCannotSee,
        ErrorCode::PathNotAllowed,
        ErrorCode::NoHelper,
        ErrorCode::HandoffNoResult,
        ErrorCode::HandoffTimeout,
        ErrorCode::HandoffFailed,
        ErrorCode::VoiceFilesMissing,
        ErrorCode::LanguageNotSupported,
        ErrorCode::NoMicrophone,
        ErrorCode::PoorMicrophone,
        ErrorCode::PoorMicrophoneAlone,
        ErrorCode::NoCamera,
        ErrorCode::AudioFailed,
        ErrorCode::ListeningFailed,
        ErrorCode::VoiceEngineClosed,
        ErrorCode::DatabaseFailed,
        ErrorCode::DatabaseNewer,
        ErrorCode::Translocated,
        ErrorCode::SearchNotInstalled,
        ErrorCode::SearchFailed,
        ErrorCode::OutsideKey,
        ErrorCode::OutsideLimit,
        ErrorCode::OutsideUnreachable,
        ErrorCode::OutsideNoKey,
        ErrorCode::OutsideBlocked,
        ErrorCode::OutsideMoved,
        ErrorCode::OutsideRefused,
        ErrorCode::OutsideNoPictures,
        ErrorCode::ControllerStuck,
        ErrorCode::Unsupported,
    ];

    /// For the log.
    pub fn word(self) -> &'static str {
        match self {
            ErrorCode::Stopped => "stopped",
            ErrorCode::StopIncomplete => "stop_incomplete",
            ErrorCode::ShortcutTaken => "shortcut_taken",
            ErrorCode::SessionLocked => "session_locked",
            ErrorCode::ControlNotAllowed => "control_not_allowed",
            ErrorCode::ElevatedApp => "elevated_app",
            ErrorCode::InputBlocked => "input_blocked",
            ErrorCode::ScreenNotAllowed => "screen_not_allowed",
            ErrorCode::MicrophoneNotAllowed => "microphone_not_allowed",
            ErrorCode::SpeechNotAllowed => "speech_not_allowed",
            ErrorCode::CameraNotAllowed => "camera_not_allowed",
            ErrorCode::CameraStaysHere => "camera_stays_here",
            ErrorCode::NoModel => "no_model",
            ErrorCode::NotEnoughMemory => "not_enough_memory",
            ErrorCode::UnsupportedModel => "unsupported_model",
            ErrorCode::WrongVisionFile => "wrong_vision_file",
            ErrorCode::VisionFileOnly => "vision_file_only",
            ErrorCode::MissingModelFile => "missing_model_file",
            ErrorCode::ModelMoved => "model_moved",
            ErrorCode::ModelChanged => "model_changed",
            ErrorCode::ModelNeedsLogin => "model_needs_login",
            ErrorCode::RepoNotFound => "repo_not_found",
            ErrorCode::NoGguf => "no_gguf",
            ErrorCode::NotEnoughDisk => "not_enough_disk",
            ErrorCode::NoInternet => "no_internet",
            ErrorCode::DownloadFailed => "download_failed",
            ErrorCode::DownloadCorrupt => "download_corrupt",
            ErrorCode::DownloadBlockedHost => "download_blocked_host",
            ErrorCode::EngineMissing => "engine_missing",
            ErrorCode::EngineLoadTimeout => "engine_load_timeout",
            ErrorCode::EngineCrashed => "engine_crashed",
            ErrorCode::EngineRefused => "engine_refused",
            ErrorCode::ContextTooLong => "context_too_long",
            ErrorCode::MemoryPressure => "memory_pressure",
            ErrorCode::BadReply => "bad_reply",
            ErrorCode::Stuck => "stuck",
            ErrorCode::TargetChanged => "target_changed",
            ErrorCode::TargetGone => "target_gone",
            ErrorCode::SecureField => "secure_field",
            ErrorCode::BlockedByRule => "blocked_by_rule",
            ErrorCode::VaultInFront => "vault_in_front",
            ErrorCode::UserDeclined => "user_declined",
            ErrorCode::AppNotFound => "app_not_found",
            ErrorCode::AppDidNotOpen => "app_did_not_open",
            ErrorCode::AppQuit => "app_quit",
            ErrorCode::AppFrozen => "app_frozen",
            ErrorCode::FileNotFound => "file_not_found",
            ErrorCode::FileNotReadable => "file_not_readable",
            ErrorCode::ModelCannotSee => "model_cannot_see",
            ErrorCode::PathNotAllowed => "path_not_allowed",
            ErrorCode::NoHelper => "no_helper",
            ErrorCode::HandoffNoResult => "handoff_no_result",
            ErrorCode::HandoffTimeout => "handoff_timeout",
            ErrorCode::HandoffFailed => "handoff_failed",
            ErrorCode::VoiceFilesMissing => "voice_files_missing",
            ErrorCode::LanguageNotSupported => "language_not_supported",
            ErrorCode::NoMicrophone => "no_microphone",
            ErrorCode::PoorMicrophone => "poor_microphone",
            ErrorCode::PoorMicrophoneAlone => "poor_microphone_alone",
            ErrorCode::NoCamera => "no_camera",
            ErrorCode::AudioFailed => "audio_failed",
            ErrorCode::ListeningFailed => "listening_failed",
            ErrorCode::VoiceEngineClosed => "voice_engine_closed",
            ErrorCode::DatabaseFailed => "database_failed",
            ErrorCode::DatabaseNewer => "database_newer",
            ErrorCode::Translocated => "translocated",
            ErrorCode::SearchNotInstalled => "search_not_installed",
            ErrorCode::SearchFailed => "search_failed",
            ErrorCode::OutsideKey => "outside_key",
            ErrorCode::OutsideLimit => "outside_limit",
            ErrorCode::OutsideUnreachable => "outside_unreachable",
            ErrorCode::OutsideNoKey => "outside_no_key",
            ErrorCode::OutsideBlocked => "outside_blocked",
            ErrorCode::OutsideMoved => "outside_moved",
            ErrorCode::OutsideRefused => "outside_refused",
            ErrorCode::OutsideNoPictures => "outside_no_pictures",
            ErrorCode::ControllerStuck => "controller_stuck",
            ErrorCode::Unsupported => "unsupported",
        }
    }
}

impl Problem {
    pub fn new(code: ErrorCode) -> Self {
        Self { code, subject: None, detail: String::new() }
    }

    pub fn about(code: ErrorCode, subject: impl Into<String>) -> Self {
        Self { subject: Some(subject.into()), ..Self::new(code) }
    }

    pub fn because(mut self, detail: impl fmt::Display) -> Self {
        self.detail = detail.to_string();
        self
    }

    /// The name, or words that also fit if nobody knows it.
    fn the<'a>(&'a self, otherwise: &'a str) -> &'a str {
        self.subject.as_deref().unwrap_or(otherwise)
    }

    pub fn message(&self) -> String {
        match self.code {
            ErrorCode::Stopped => "Stopped.".into(),
            ErrorCode::StopIncomplete => "Helios could not stop everything. Quit it and open it again.".into(),
            ErrorCode::ShortcutTaken => format!("Another app already uses {}. Choose another one in Settings.", self.the("this shortcut")),
            ErrorCode::SessionLocked => "Paused while the screen was locked.".into(),
            ErrorCode::ControlNotAllowed => format!("Helios is not allowed to use {} yet.", self.the("this app")),
            ErrorCode::ElevatedApp => format!("{} runs as administrator, so Helios may not use it.", self.the("This app")),
            ErrorCode::InputBlocked => format!("The system blocked a click or key press in {}.", self.the("this app")),
            ErrorCode::ScreenNotAllowed => "Helios cannot see windows yet, so it works without pictures.".into(),
            ErrorCode::MicrophoneNotAllowed => "Helios is not allowed to use the microphone.".into(),
            ErrorCode::SpeechNotAllowed => "Helios is not allowed to turn speech into text.".into(),
            ErrorCode::CameraNotAllowed => "Helios is not allowed to use the camera.".into(),
            ErrorCode::CameraStaysHere => "Camera pictures go only to a model on this computer, so this was not sent.".into(),
            ErrorCode::NoModel => "Choose a model first.".into(),
            ErrorCode::NotEnoughMemory => format!("{} needs more memory than is free.", self.the("This model")),
            ErrorCode::UnsupportedModel => format!("This version of Helios cannot run {}.", self.the("this model")),
            ErrorCode::WrongVisionFile => format!("The vision file of {} is for another engine.", self.the("this model")),
            ErrorCode::VisionFileOnly => "This is a vision file. Choose the model it belongs to.".into(),
            ErrorCode::MissingModelFile => format!("{} is missing.", self.the("A file of this model")),
            ErrorCode::ModelMoved => format!("{} was moved or deleted.", self.the("This model")),
            ErrorCode::ModelChanged => format!("{} is not the file it was. Check it again before use.", self.the("A file of this model")),
            ErrorCode::ModelNeedsLogin => {
                format!("{} needs a Hugging Face account. Download it with another tool, then use Add local model.", self.the("This model"))
            }
            ErrorCode::RepoNotFound => "There is no public model with that name on Hugging Face.".into(),
            ErrorCode::NoGguf => "This repository has no GGUF files. Look for one whose name ends in -GGUF.".into(),
            ErrorCode::NotEnoughDisk => format!("Not enough disk space. {} more is needed.", self.the("Some")),
            ErrorCode::NoInternet => "No internet connection. Only downloads and web search need one.".into(),
            ErrorCode::DownloadFailed => "The download stopped. What is already here is kept.".into(),
            ErrorCode::DownloadCorrupt => format!("{} arrived damaged twice.", self.the("A file")),
            ErrorCode::DownloadBlockedHost => "The download was sent to an unknown address and was stopped.".into(),
            ErrorCode::EngineMissing => "Part of Helios is missing. Install it again.".into(),
            ErrorCode::EngineLoadTimeout => format!("{} took too long to start.", self.the("The model")),
            ErrorCode::EngineCrashed => format!("{} stopped working three times in a row.", self.the("The model")),
            ErrorCode::EngineRefused => "The model could not handle this request.".into(),
            ErrorCode::ContextTooLong => format!("This task is too long for {}.", self.the("this model")),
            ErrorCode::MemoryPressure => "Your computer ran low on memory, so the helper was stopped.".into(),
            ErrorCode::BadReply => format!("{} did not answer in a usable way.", self.the("The model")),
            ErrorCode::Stuck => "Helios is stuck.".into(),
            ErrorCode::TargetChanged => "The screen changed before Helios could act.".into(),
            ErrorCode::TargetGone => "The screen changed before Helios could act.".into(),
            ErrorCode::SecureField => "Helios does not type passwords. Please do this part.".into(),
            ErrorCode::BlockedByRule => format!("Helios may not do this: {}.", self.the("a safety rule forbids it")),
            ErrorCode::VaultInFront => {
                "The page in front is a password vault, so Helios neither reads it nor takes a picture of it. Change the tab, then ask again.".into()
            }
            ErrorCode::UserDeclined => "You said no to this step.".into(),
            ErrorCode::AppNotFound => format!("There is no app called {} on this computer.", self.the("that")),
            ErrorCode::AppDidNotOpen => format!("{} did not open.", self.the("The app")),
            ErrorCode::AppQuit => format!("{} is no longer open.", self.the("The app")),
            ErrorCode::AppFrozen => format!("{} isn't responding. Wait for it, or force quit it with Option-Command-Escape.", self.the("The app")),
            ErrorCode::FileNotFound => format!("{} was not found.", self.the("The file")),
            ErrorCode::FileNotReadable => format!("Helios cannot read {} yet. Texts and JPEG or PNG pictures work.", self.the("this file")),
            ErrorCode::ModelCannotSee => "This model cannot see pictures. Switch on one that can.".into(),
            ErrorCode::PathNotAllowed => "Helios may only read files you gave it.".into(),
            ErrorCode::NoHelper => "No helper model is set.".into(),
            ErrorCode::HandoffNoResult => "The helper ended without a result.".into(),
            ErrorCode::HandoffTimeout => "The helper ran out of time.".into(),
            ErrorCode::HandoffFailed => "The helper could not finish.".into(),
            ErrorCode::VoiceFilesMissing => "Voice needs a speech model.".into(),
            ErrorCode::LanguageNotSupported => format!("Voice is not available in {}.", self.the("this language")),
            ErrorCode::NoMicrophone => "No microphone found.".into(),
            ErrorCode::PoorMicrophone | ErrorCode::PoorMicrophoneAlone => "I can't tell voices apart well on this microphone.".into(),
            ErrorCode::NoCamera => "No camera found.".into(),
            ErrorCode::AudioFailed => "The sound device stopped working.".into(),
            ErrorCode::ListeningFailed => "Helios could not turn that into text.".into(),
            ErrorCode::VoiceEngineClosed => "The voice engine stopped. Using the system's voice instead.".into(),
            ErrorCode::DatabaseFailed => "Helios could not save its history.".into(),
            ErrorCode::DatabaseNewer => "This history was made by a newer Helios.".into(),
            ErrorCode::Translocated => "Move Helios to the Applications folder first.".into(),
            ErrorCode::SearchNotInstalled => "Web search is not installed yet.".into(),
            ErrorCode::SearchFailed => "The web search got no answer.".into(),
            ErrorCode::OutsideKey => format!("{} did not accept the key.", self.the("The outside server")),
            ErrorCode::OutsideLimit => format!("{} takes no more requests right now.", self.the("The outside server")),
            ErrorCode::OutsideUnreachable => format!("{} cannot be reached.", self.the("The outside server")),
            ErrorCode::OutsideNoKey => format!("The key for {} is not in your keychain any more. Enter it again.", self.the("the outside server")),
            ErrorCode::OutsideBlocked => {
                format!("Nothing was sent to {}, because only a server at home may work without https.", self.the("the outside server"))
            }
            ErrorCode::OutsideMoved => {
                format!("{} wants to send Helios on to another address. Enter that one if you trust it.", self.the("The outside server"))
            }
            ErrorCode::OutsideRefused => format!("{} did not carry out the request. Check what you entered under Advanced.", self.the("The outside server")),
            ErrorCode::OutsideNoPictures => format!("{} gets no pictures from Helios. You can change that under Advanced.", self.the("The outside model")),
            ErrorCode::ControllerStuck => "The fast part got stuck and was ended.".into(),
            ErrorCode::Unsupported => "This does not work on this computer.".into(),
        }
    }

    /// The same for somebody who only listens and knows little about computers: what it means for them, and what happens now. No names of parts, no codes.
    pub fn aloud(&self) -> String {
        const SOMEBODY: &str = "Somebody has to help with that on the screen.";
        match self.code {
            ErrorCode::Stopped => "I stopped.".into(),
            ErrorCode::SessionLocked => "The screen was locked, so I waited. Say continue, and I go on.".into(),
            ErrorCode::ControlNotAllowed => format!("I may not use {} yet. {SOMEBODY}", self.the("this app")),
            ErrorCode::ElevatedApp | ErrorCode::InputBlocked => format!("I may not use {}.", self.the("this app")),
            ErrorCode::SecureField => "A password is needed here, and I never type those. Somebody has to type it.".into(),
            ErrorCode::BlockedByRule => "I am not allowed to do that.".into(),
            ErrorCode::VaultInFront => "There are passwords on the screen, so I do not look at it.".into(),
            ErrorCode::UserDeclined => "You said no, so I did not do it.".into(),
            ErrorCode::AppNotFound => format!("I did not find {} on this computer.", self.the("that")),
            ErrorCode::AppDidNotOpen => format!("{} did not open. We can try it again.", self.the("The app")),
            ErrorCode::AppQuit => format!("{} has closed.", self.the("The app")),
            ErrorCode::AppFrozen => format!("{} does not answer right now. Let us wait a little and try again.", self.the("The app")),
            ErrorCode::FileNotFound => format!("I did not find {}.", self.the("the file")),
            ErrorCode::FileNotReadable | ErrorCode::PathNotAllowed => "I cannot read that file.".into(),
            ErrorCode::ModelCannotSee | ErrorCode::OutsideNoPictures | ErrorCode::CameraStaysHere => "I cannot look at pictures right now.".into(),
            ErrorCode::NoInternet => "There is no internet right now. Let us try again later.".into(),
            ErrorCode::SearchFailed => "I could not look that up. Let us try again later.".into(),
            ErrorCode::Stuck
            | ErrorCode::BadReply
            | ErrorCode::EngineRefused
            | ErrorCode::ControllerStuck
            | ErrorCode::HandoffNoResult
            | ErrorCode::HandoffTimeout
            | ErrorCode::HandoffFailed => "I did not manage that. Please say it again in other words.".into(),
            ErrorCode::TargetChanged | ErrorCode::TargetGone => "The screen changed while I worked. Please say it again.".into(),
            ErrorCode::ContextTooLong => "That was too much at once. Please ask for a smaller part of it.".into(),
            ErrorCode::ListeningFailed => "I did not understand that. Please say it again.".into(),
            ErrorCode::NotEnoughMemory | ErrorCode::MemoryPressure => "The computer has too much to do right now. Let us try again in a moment.".into(),
            ErrorCode::EngineLoadTimeout | ErrorCode::OutsideUnreachable | ErrorCode::OutsideLimit => {
                "I cannot think right now. Let us try again in a moment.".into()
            }
            ErrorCode::Unsupported | ErrorCode::LanguageNotSupported => "That does not work on this computer.".into(),
            // All the rest is about setting Helios up.
            _ => format!("Something about me has to be set up first. {SOMEBODY}"),
        }
    }

    pub fn button(&self) -> Option<ErrorButton> {
        let (title, action) = match self.code {
            ErrorCode::StopIncomplete => ("Quit Helios".into(), ErrorAction::Quit),
            ErrorCode::SessionLocked => ("Continue".into(), ErrorAction::Continue),
            ErrorCode::ControlNotAllowed => (format!("Allow {}…", self.the("this app")), ErrorAction::AllowApp),
            ErrorCode::InputBlocked => ("Open Settings".into(), ErrorAction::OpenSettings),
            ErrorCode::ScreenNotAllowed => ("Allow…".into(), ErrorAction::AllowScreen),
            ErrorCode::MicrophoneNotAllowed => ("Open Settings".into(), ErrorAction::OpenSettings),
            ErrorCode::SpeechNotAllowed => ("Open Settings".into(), ErrorAction::OpenSettings),
            ErrorCode::CameraNotAllowed => ("Open Settings".into(), ErrorAction::OpenSettings),
            ErrorCode::NoModel => ("Open Models".into(), ErrorAction::OpenModels),
            ErrorCode::NotEnoughMemory => ("Pick a smaller model".into(), ErrorAction::OpenModels),
            ErrorCode::UnsupportedModel => ("Choose another".into(), ErrorAction::OpenModels),
            ErrorCode::WrongVisionFile => ("Get the right one".into(), ErrorAction::GetVisionFile),
            ErrorCode::VisionFileOnly => ("Add local model…".into(), ErrorAction::AddLocalModel),
            ErrorCode::MissingModelFile => ("Download it".into(), ErrorAction::DownloadFile),
            ErrorCode::ModelMoved => ("Locate…".into(), ErrorAction::LocateFile),
            ErrorCode::ModelChanged => ("Check files".into(), ErrorAction::CheckFiles),
            ErrorCode::ModelNeedsLogin => ("Add local model…".into(), ErrorAction::AddLocalModel),
            ErrorCode::NoInternet => ("Try again".into(), ErrorAction::TryAgain),
            ErrorCode::DownloadFailed => ("Resume".into(), ErrorAction::ResumeDownload),
            ErrorCode::DownloadCorrupt => ("Try again".into(), ErrorAction::TryAgain),
            ErrorCode::EngineLoadTimeout => ("Try again".into(), ErrorAction::TryAgain),
            ErrorCode::EngineCrashed => ("Show log".into(), ErrorAction::ShowLog),
            ErrorCode::EngineRefused => ("Try again".into(), ErrorAction::TryAgain),
            ErrorCode::ContextTooLong => ("Let the helper try".into(), ErrorAction::Takeover),
            ErrorCode::BadReply => ("Choose another model".into(), ErrorAction::OpenModels),
            ErrorCode::Stuck => ("Let the helper try".into(), ErrorAction::Takeover),
            ErrorCode::SecureField => ("Continue".into(), ErrorAction::Continue),
            ErrorCode::AppDidNotOpen => ("Try again".into(), ErrorAction::TryAgain),
            ErrorCode::NoHelper => ("Open Models".into(), ErrorAction::OpenModels),
            ErrorCode::HandoffNoResult => ("Try again".into(), ErrorAction::TryAgain),
            ErrorCode::HandoffTimeout => ("Try again".into(), ErrorAction::TryAgain),
            ErrorCode::HandoffFailed => ("Try again".into(), ErrorAction::TryAgain),
            ErrorCode::VoiceFilesMissing => ("Set up voice".into(), ErrorAction::SetUpVoice),
            ErrorCode::LanguageNotSupported => ("Set up voice".into(), ErrorAction::SetUpVoice),
            ErrorCode::NoMicrophone => ("Choose device".into(), ErrorAction::ChooseDevice),
            ErrorCode::PoorMicrophone => ("Use the Mac's microphone".into(), ErrorAction::UseBuiltInMicrophone),
            ErrorCode::NoCamera => ("Choose device".into(), ErrorAction::ChooseDevice),
            ErrorCode::AudioFailed => ("Choose device".into(), ErrorAction::ChooseDevice),
            ErrorCode::ListeningFailed => ("Try again".into(), ErrorAction::TryAgain),
            ErrorCode::Translocated => ("Move it".into(), ErrorAction::MoveApp),
            ErrorCode::SearchNotInstalled => ("Install web search".into(), ErrorAction::InstallSearch),
            ErrorCode::SearchFailed => ("Try again".into(), ErrorAction::TryAgain),
            ErrorCode::OutsideKey => ("Open Settings".into(), ErrorAction::OpenOwnSettings),
            ErrorCode::OutsideLimit => ("Open Settings".into(), ErrorAction::OpenOwnSettings),
            ErrorCode::OutsideUnreachable => ("Open Settings".into(), ErrorAction::OpenOwnSettings),
            ErrorCode::OutsideNoKey => ("Open Settings".into(), ErrorAction::OpenOwnSettings),
            ErrorCode::OutsideBlocked => ("Open Settings".into(), ErrorAction::OpenOwnSettings),
            ErrorCode::OutsideMoved => ("Open Settings".into(), ErrorAction::OpenOwnSettings),
            ErrorCode::OutsideRefused => ("Open Settings".into(), ErrorAction::OpenOwnSettings),
            ErrorCode::OutsideNoPictures => ("Open Settings".into(), ErrorAction::OpenOwnSettings),
            _ => return None,
        };
        Some(ErrorButton { title, action })
    }
}

/// So that a problem can be passed on with `?`. The detail stays out of it.
impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for Problem {}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every message must read well with a name in it and without one.
    /// Everybody who only listens gets a whole sentence, without a word only a technician knows.
    #[test]
    fn can_be_said_in_simple_words() {
        for code in ErrorCode::ALL {
            let words = Problem::new(*code).aloud();
            assert!(words.ends_with('.') && words.len() > 9 && words.len() < 130, "{words}");
            let lower = words.to_lowercase();
            for word in ["model", "server", "gguf", "file of", "settings", "administrator", "https", "error", "key ", "disk", "helper"] {
                assert!(!lower.contains(word), "{word}: {words}");
            }
        }
    }

    #[test]
    fn every_code_has_a_message() {
        for &code in ErrorCode::ALL {
            for problem in [Problem::new(code), Problem::about(code, "Mail")] {
                let message = problem.message();
                assert!(message.ends_with('.') && message.len() > 5 && message.starts_with(char::is_uppercase), "{message}");
                for leftover in ["{", "None", "  ", "..", " ."] {
                    assert!(!message.contains(leftover), "{message}");
                }
                assert!(!message.to_lowercase().contains("error"), "says what happened instead: {message}");
                if let Some(button) = problem.button() {
                    assert!(!button.title.is_empty() && !button.title.ends_with('.'));
                }
            }
        }
    }

    #[test]
    fn subject_is_filled_in() {
        let mail = Problem::about(ErrorCode::ControlNotAllowed, "Mail");
        assert_eq!(mail.message(), "Helios is not allowed to use Mail yet.");
        assert_eq!(mail.button(), Some(ErrorButton { title: "Allow Mail…".into(), action: ErrorAction::AllowApp }));
        assert_eq!(Problem::about(ErrorCode::NotEnoughDisk, "12 GB").message(), "Not enough disk space. 12 GB more is needed.");
    }

    #[test]
    fn detail_is_never_shown() {
        let problem = Problem::new(ErrorCode::EngineRefused).because("HTTP 400 secret");
        assert!(!problem.message().contains("secret") && !problem.to_string().contains("secret"));
    }

    #[test]
    fn what_needs_no_step_has_no_button() {
        assert_eq!(Problem::new(ErrorCode::Stopped).button(), None);
        assert_eq!(Problem::new(ErrorCode::UserDeclined).button(), None);
        assert_eq!(Problem::new(ErrorCode::DownloadFailed).button().map(|b| b.action), Some(ErrorAction::ResumeDownload));
    }
}
