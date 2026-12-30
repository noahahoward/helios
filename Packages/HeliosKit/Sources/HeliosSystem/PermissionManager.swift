import AVFoundation
import AppKit
import HeliosCore
import Observation
import Speech

public enum PermissionKind: String, CaseIterable, Codable, Sendable { case control, screen, microphone, camera, speechFiles }
public enum PermissionState: Equatable, Sendable { case granted, someApps, notGranted, unavailable }

/// One method for each question macOS answers, so that tests can answer in its place. SystemPermissions is the real one.
public protocol PermissionProbing: Sendable {
    func trustedAtAll() -> Bool
    func trustedForAll() -> Bool
    func trusted(for bundleID: String, prompt: Bool) -> Bool
    func canCapture() -> Bool
    func askCapture() -> Bool
    func access(_ kind: PermissionKind) async -> PermissionState
    func ask(_ kind: PermissionKind) async -> PermissionState
}

/// An app the user has worked with, and whether Helios may use it.
public struct KnownApp: Identifiable, Equatable, Sendable {
    public var id: String
    public var name: String
    public var isAllowed: Bool
}

/// What macOS allows Helios to do. Since macOS 27.3 the user allows it to use single apps, and can change that at any time.
@MainActor @Observable public final class PermissionManager {
    /// For showing. Before acting, ask canControl.
    public private(set) var states: [PermissionKind: PermissionState] = [:]
    /// Apps to choose from, the last one used first. Also only for showing.
    public private(set) var apps: [KnownApp]
    @ObservationIgnored private let probe: any PermissionProbing
    @ObservationIgnored private let clock: any Clock<Duration>

    public init(probe: any PermissionProbing = SystemPermissions(), clock: any Clock<Duration> = ContinuousClock()) {
        self.probe = probe
        self.clock = clock
        apps = [KnownApp(id: Self.finder, name: "Finder", isAllowed: probe.trusted(for: Self.finder, prompt: false))]
    }

    /// Runs on every Mac, and most tasks need it.
    private static let finder = "com.apple.finder"

    /// The user worked with this app, or chose it.
    public func remember(_ bundleID: String, name: String) {
        apps.removeAll { $0.id == bundleID }
        apps.insert(KnownApp(id: bundleID, name: name, isAllowed: canControl(bundleID)), at: 0)
        apps = Array(apps.prefix(Tunables.knownApps))
    }

    /// Looks without ever asking the user anything.
    public func refresh() async {
        var now: [PermissionKind: PermissionState] = [
            .control: probe.trustedForAll() ? .granted : probe.trustedAtAll() ? .someApps : .notGranted,
            .screen: probe.canCapture() ? .granted : .notGranted,
        ]
        for kind in [PermissionKind.microphone, .camera, .speechFiles] { now[kind] = await probe.access(kind) }
        if now != states { states = now }
        let seen = apps.map { KnownApp(id: $0.id, name: $0.name, isAllowed: canControl($0.id)) }
        if seen != apps { apps = seen }
    }

    /// Asks macOS every time, because the user can take an app back at any moment.
    public func canControl(_ bundleID: String) -> Bool { probe.trusted(for: bundleID, prompt: false) }
    public func canControlAllApps() -> Bool { probe.trustedForAll() }

    /// Shows macOS's dialog for one app and waits for the user. false if they have not agreed after two minutes.
    public func requestControl(of bundleID: String) async -> Bool {
        if canControl(bundleID) { return true }
        _ = probe.trusted(for: bundleID, prompt: true)
        let isAllowed = await wait { canControl(bundleID) }
        await refresh()
        return isAllowed
    }

    private func wait(until isAllowed: () -> Bool) async -> Bool {
        for _ in 0..<Tunables.permissionWaitSeconds {
            guard (try? await clock.sleep(for: .seconds(1))) != nil else { return false }
            if isAllowed() { return true }
        }
        return false
    }

    public func request(_ kind: PermissionKind) async -> PermissionState {
        switch kind {
        // The dialog is always about one app. There the user can add others, or choose others instead.
        case .control:
            if !probe.trustedAtAll() {
                _ = probe.trusted(for: Self.finder, prompt: true)
                _ = await wait { probe.trustedAtAll() }
            }
        case .screen: _ = probe.askCapture()
        case .microphone, .camera, .speechFiles: _ = await probe.ask(kind)
        }
        await refresh()
        return states[kind] ?? .notGranted
    }

    public func openSettings(_ kind: PermissionKind) {
        let page = switch kind {
        case .control: "Privacy_Accessibility"
        case .screen: "Privacy_ScreenCapture"
        case .microphone, .speechFiles: "Privacy_Microphone"
        case .camera: "Privacy_Camera"
        }
        NSWorkspace.shared.open(URL(string: "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?\(page)")!)
    }
}

public struct SystemPermissions: PermissionProbing {
    public init() {}

    private func check(_ target: CFTypeRef, prompt: Bool = false) -> Bool {
        // The name of the first key is a constant that Swift sees as a variable, so it is written out here.
        AXIsProcessTrustedWithOptions(["AXTrustedCheckOptionPrompt": prompt, kAXTrustedCheckOptionTargetBundleIdentifier as String: target] as CFDictionary)
    }

    public func trustedAtAll() -> Bool { AXIsProcessTrusted() }
    public func trustedForAll() -> Bool { check(kAXTrustedCheckTargetAllApplications) }
    public func trusted(for bundleID: String, prompt: Bool) -> Bool { check(bundleID as CFString, prompt: prompt) }
    public func canCapture() -> Bool { CGPreflightScreenCaptureAccess() }
    public func askCapture() -> Bool { CGRequestScreenCaptureAccess() }

    public func access(_ kind: PermissionKind) async -> PermissionState {
        switch kind {
        case .control: trustedForAll() ? .granted : trustedAtAll() ? .someApps : .notGranted
        case .screen: canCapture() ? .granted : .notGranted
        case .microphone: device(.audio)
        case .camera: device(.video)
        case .speechFiles: await speechFiles()
        }
    }

    public func ask(_ kind: PermissionKind) async -> PermissionState {
        switch kind {
        case .microphone: _ = await AVCaptureDevice.requestAccess(for: .audio)
        case .camera: _ = await AVCaptureDevice.requestAccess(for: .video)
        case .screen: _ = askCapture()
        case .control, .speechFiles: break
        }
        return await access(kind)
    }

    private func device(_ type: AVMediaType) -> PermissionState {
        switch AVCaptureDevice.authorizationStatus(for: type) {
        case .authorized: .granted
        case .restricted: .unavailable
        default: .notGranted
        }
    }

    /// Whether Apple's speech files for the user's language are on this Mac.
    private func speechFiles() async -> PermissionState {
        guard let locale = await SpeechTranscriber.supportedLocale(equivalentTo: .current) else { return .unavailable }
        return await AssetInventory.status(forModules: [SpeechTranscriber(locale: locale, preset: .progressiveTranscription)]) == .installed ? .granted : .notGranted
    }
}
