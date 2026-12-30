/// What the button of a message does.
public enum ErrorAction: String, CaseIterable, Sendable {
    case continueTask, allowApp, allowScreen, openSettings, openModels, getVisionFile, downloadFile, locateFile, checkFiles
    case addLocalModel, tryAgain, resumeDownload, showLog, takeover, setUpVoice, chooseDevice, moveApp, quit
}

public struct ErrorButton: Equatable, Sendable {
    public var title: String
    public var action: ErrorAction
    public init(title: String, action: ErrorAction) { self.title = title; self.action = action }
}

/// The words for everything that can go wrong: what happened, in plain language, and at most one thing to do about it.
public enum ErrorCopy {
    public static func message(_ error: HeliosError) -> String {
        /// The app, model or file, or words that also fit if nobody knows its name.
        func the(_ otherwise: String) -> String { error.subject ?? otherwise }
        return switch error.code {
        case .stopped: "Stopped."
        case .stopIncomplete: "Helios could not stop everything. Quit it and open it again."
        case .shortcutTaken: "Another app already uses \(the("this shortcut")). Choose another one in Settings."
        case .sessionLocked: "Paused while the screen was locked."
        case .controlNotAllowed: "Helios is not allowed to use \(the("this app")) yet."
        case .inputBlocked: "macOS blocked a click or key press in \(the("this app"))."
        case .screenNotAllowed: "Helios cannot see windows yet, so it works without pictures."
        case .microphoneNotAllowed: "Helios is not allowed to use the microphone."
        case .cameraNotAllowed: "Helios is not allowed to use the camera."
        case .noModel: "Choose a model first."
        case .notEnoughMemory: "\(the("This model")) needs more memory than is free."
        case .unsupportedModel: "This version of Helios cannot run \(the("this model"))."
        case .wrongVisionFile: "The vision file of \(the("this model")) is for another engine."
        case .visionFileOnly: "This is a vision file. Choose the model it belongs to."
        case .missingModelFile: "\(the("A file of this model")) is missing."
        case .modelMoved: "\(the("This model")) was moved or deleted."
        case .modelChanged: "\(the("A file of this model")) is not the file it was. Check it again before use."
        case .modelNeedsLogin: "\(the("This model")) needs a Hugging Face account. Download it with another tool, then use Add local model."
        case .repoNotFound: "There is no public model with that name on Hugging Face."
        case .noGGUF: "This repository has no GGUF files. Look for one whose name ends in -GGUF."
        case .notEnoughDisk: "Not enough disk space. \(the("Some")) more is needed."
        case .noInternet: "No internet connection. Only downloads need one."
        case .downloadFailed: "The download stopped. What is already here is kept."
        case .downloadCorrupt: "\(the("A file")) arrived damaged twice."
        case .downloadBlockedHost: "The download was sent to an unknown address and was stopped."
        case .engineMissing: "Part of Helios is missing. Install it again."
        case .engineLoadTimeout: "\(the("The model")) took too long to start."
        case .engineCrashed: "\(the("The model")) stopped working three times in a row."
        case .engineRefused: "The model could not handle this request."
        case .contextTooLong: "This task is too long for \(the("this model"))."
        case .memoryPressure: "Your Mac ran low on memory, so the helper was stopped."
        case .badReply: "\(the("The model")) did not answer in a usable way."
        case .stuck: "Helios is stuck."
        case .targetChanged, .targetGone: "The screen changed before Helios could act."
        case .secureField: "Helios does not type passwords. Please do this part."
        case .blockedByRule: "Helios may not do this: \(the("a safety rule forbids it"))."
        case .userDeclined: "You said no to this step."
        case .appNotFound: "There is no app called \(the("that")) on this Mac."
        case .appDidNotOpen: "\(the("The app")) did not open."
        case .fileNotFound: "\(the("The file")) was not found."
        case .pathNotAllowed: "Helios may only read files you gave it."
        case .noHelper: "No helper model is set."
        case .handoffNoResult: "The helper ended without a result."
        case .handoffTimeout: "The helper ran out of time."
        case .handoffFailed: "The helper could not finish."
        case .voiceFilesMissing: "Voice needs Apple's speech files."
        case .languageNotSupported: "Voice is not available in \(the("this language"))."
        case .noMicrophone: "No microphone found."
        case .noCamera: "No camera found."
        case .audioFailed: "The sound device stopped working."
        case .voiceEngineClosed: "The voice engine stopped. Using Apple's voice instead."
        case .databaseFailed: "Helios could not save its history."
        case .databaseNewer: "This history was made by a newer Helios."
        case .translocated: "Move Helios to the Applications folder first."
        }
    }

    public static func button(_ error: HeliosError) -> ErrorButton? {
        switch error.code {
        case .sessionLocked, .secureField: ErrorButton(title: "Continue", action: .continueTask)
        case .controlNotAllowed: ErrorButton(title: "Allow \(error.subject ?? "this app")…", action: .allowApp)
        case .inputBlocked, .microphoneNotAllowed, .cameraNotAllowed: ErrorButton(title: "Open Settings", action: .openSettings)
        case .screenNotAllowed: ErrorButton(title: "Allow…", action: .allowScreen)
        case .noModel, .noHelper: ErrorButton(title: "Open Models", action: .openModels)
        case .notEnoughMemory: ErrorButton(title: "Pick a smaller model", action: .openModels)
        case .unsupportedModel: ErrorButton(title: "Choose another", action: .openModels)
        case .badReply: ErrorButton(title: "Choose another model", action: .openModels)
        case .wrongVisionFile: ErrorButton(title: "Get the right one", action: .getVisionFile)
        case .visionFileOnly, .modelNeedsLogin: ErrorButton(title: "Add local model…", action: .addLocalModel)
        case .missingModelFile: ErrorButton(title: "Download it", action: .downloadFile)
        case .modelMoved: ErrorButton(title: "Locate…", action: .locateFile)
        case .modelChanged: ErrorButton(title: "Check files", action: .checkFiles)
        case .noInternet, .downloadCorrupt, .engineLoadTimeout, .engineRefused, .appDidNotOpen, .handoffNoResult, .handoffTimeout, .handoffFailed:
            ErrorButton(title: "Try again", action: .tryAgain)
        case .downloadFailed: ErrorButton(title: "Resume", action: .resumeDownload)
        case .engineCrashed: ErrorButton(title: "Show log", action: .showLog)
        case .contextTooLong, .stuck: ErrorButton(title: "Let the helper try", action: .takeover)
        case .voiceFilesMissing, .languageNotSupported: ErrorButton(title: "Set up voice", action: .setUpVoice)
        case .noMicrophone, .noCamera, .audioFailed: ErrorButton(title: "Choose device", action: .chooseDevice)
        case .translocated: ErrorButton(title: "Move it", action: .moveApp)
        case .stopIncomplete: ErrorButton(title: "Quit Helios", action: .quit)
        case .stopped, .shortcutTaken, .repoNotFound, .noGGUF, .notEnoughDisk, .downloadBlockedHost, .engineMissing, .memoryPressure, .targetChanged, .targetGone,
             .blockedByRule, .userDeclined, .appNotFound, .fileNotFound, .pathNotAllowed, .voiceEngineClosed, .databaseFailed, .databaseNewer: nil
        }
    }
}
