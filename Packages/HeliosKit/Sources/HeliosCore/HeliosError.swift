/// Everything that can go wrong in a way the user should hear about. The texts are in ErrorCopy.swift.
public enum ErrorCode: String, Codable, CaseIterable, Sendable {
    case stopped, stopIncomplete, shortcutTaken, sessionLocked
    case controlNotAllowed, inputBlocked, screenNotAllowed, microphoneNotAllowed, cameraNotAllowed
    case noModel, notEnoughMemory, unsupportedModel, wrongVisionFile, visionFileOnly, missingModelFile, modelMoved, modelChanged, modelNeedsLogin
    case repoNotFound, noGGUF, notEnoughDisk, noInternet, downloadFailed, downloadCorrupt, downloadBlockedHost
    case engineMissing, engineLoadTimeout, engineCrashed, engineRefused, contextTooLong, memoryPressure, badReply
    case stuck, targetChanged, targetGone, secureField, blockedByRule, userDeclined, appNotFound, appDidNotOpen, fileNotFound, pathNotAllowed
    case noHelper, handoffNoResult, handoffTimeout, handoffFailed
    case voiceFilesMissing, languageNotSupported, noMicrophone, noCamera, audioFailed, voiceEngineClosed
    case databaseFailed, databaseNewer, translocated
}

public struct HeliosError: Error, Equatable, Codable, Sendable {
    public let code: ErrorCode
    /// The app, model or file named in the message.
    public let subject: String?
    /// For the log and for developers, never shown.
    public let detail: String

    public init(_ code: ErrorCode, subject: String? = nil, detail: String = "") {
        self.code = code
        self.subject = subject
        self.detail = detail
    }
}
