import HeliosSystem

/// The words of the permissions page.
nonisolated enum PermissionText {
    /// What this version can use. Microphone, camera and voice files join them together with voice.
    static let used: [PermissionKind] = [.control, .screen]

    static func title(_ kind: PermissionKind) -> String {
        switch kind {
        case .control: "Use apps"
        case .screen: "See windows"
        case .microphone: "Microphone"
        case .camera: "Camera"
        case .speechFiles: "Voice files"
        }
    }

    static func why(_ kind: PermissionKind) -> String {
        switch kind {
        case .control: "Lets Helios press buttons and type in the apps you choose."
        case .screen: "Lets Helios look at a window when its controls cannot be read. Pictures stay in memory and are never saved."
        case .microphone: "For talking to Helios."
        case .camera: "Only while you switch it on."
        case .speechFiles: "Apple's on-device speech files for your language."
        }
    }

    /// `apps` are the names of those that are allowed, as far as Helios has seen them.
    static func state(_ kind: PermissionKind, _ state: PermissionState, apps: [String] = []) -> String {
        switch (kind, state) {
        case (_, .unavailable): "Not available on this Mac"
        case (.speechFiles, .granted): "Installed"
        case (.speechFiles, _): "Not installed"
        case (.control, .granted): "Allowed for all apps"
        case (_, .someApps): "Allowed for some apps" + (apps.isEmpty ? "" : " (\(apps.prefix(3).joined(separator: ", "))\(apps.count > 3 ? ", …" : ""))")
        case (_, .granted): "Allowed"
        case (_, .notGranted): "Not allowed"
        }
    }

    static func symbol(_ kind: PermissionKind) -> String {
        switch kind {
        case .control: "cursorarrow.click"
        case .screen: "macwindow"
        case .microphone: "mic"
        case .camera: "camera"
        case .speechFiles: "waveform"
        }
    }
}
