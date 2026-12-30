import HeliosCore
import HeliosSystem
import Synchronization

/// Stands in for macOS. Counts what it is asked and lets a test change the answers.
public final class FakeMacOS: PermissionProbing {
    public struct State: Sendable {
        public var any, all: Bool, apps: Set<String>, screen: Bool
        public var devices: [PermissionKind: PermissionState]
        /// What the user sees.
        public var asked: [String] = []
        /// Apps Helios looked up without the user noticing.
        public var checked: [String] = []
        /// After this many questions about one app the user has clicked Allow.
        public var grantsAfter: Int
        public init(any: Bool = false, all: Bool = false, apps: Set<String> = [], screen: Bool = false, devices: [PermissionKind: PermissionState] = [:], grantsAfter: Int = .max) {
            self.any = any; self.all = all; self.apps = apps; self.screen = screen; self.devices = devices; self.grantsAfter = grantsAfter
        }
    }
    public let state: Mutex<State>
    public init(_ state: State = State()) { self.state = Mutex(state) }
    public var asked: [String] { state.withLock { $0.asked } }

    public func trustedAtAll() -> Bool { state.withLock { $0.any } }
    public func trustedForAll() -> Bool { state.withLock { $0.all } }
    public func trusted(for bundleID: String, prompt: Bool) -> Bool {
        state.withLock {
            if prompt { $0.asked.append("prompt \(bundleID)") } else { $0.checked.append(bundleID) }
            if $0.checked.filter({ $0 == bundleID }).count >= $0.grantsAfter { $0.apps.insert(bundleID) }
            return $0.all || $0.apps.contains(bundleID)
        }
    }
    public func canCapture() -> Bool { state.withLock { $0.screen } }
    public func askCapture() -> Bool { state.withLock { $0.asked.append("capture"); return $0.screen } }
    public func access(_ kind: PermissionKind) async -> PermissionState { state.withLock { $0.devices[kind] ?? .notGranted } }
    public func ask(_ kind: PermissionKind) async -> PermissionState { state.withLock { $0.asked.append("ask \(kind)"); $0.devices[kind] = .granted; return .granted } }
}
