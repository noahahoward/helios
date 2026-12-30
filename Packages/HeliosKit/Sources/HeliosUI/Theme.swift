import AppKit
import HeliosCore
import SwiftUI

/// SwiftUI has a type of the same name. In this module it always means the user's choices.
public typealias Settings = HeliosCore.Settings

/// The few measures and colours the views share.
enum Theme {
    static let barWidth = 640.0, hudWidth = 460.0, corner = 18.0
    static let amber = Color(red: 0.95, green: 0.55, blue: 0.13)

    static func color(for phase: Activity.Phase) -> Color {
        switch phase {
        case .waitingForUser: .orange
        case .paused, .stopping, .stopped, .idle: .gray
        case .helper: .purple
        case .done: .green
        case .unconfirmed: .orange
        case .failed: .red
        case .starting, .reading, .thinking, .saying, .checking: Color(nsColor: CursorView.accent())
        }
    }

    static func symbol(for phase: Activity.Phase) -> String {
        switch phase {
        case .idle: "sun.max"
        case .starting: "bolt"
        case .reading: "eye"
        case .thinking: "ellipsis"
        case .saying: "cursorarrow"
        case .checking: "checklist"
        case .waitingForUser: "hand.raised"
        case .paused: "pause.circle"
        case .helper: "person.2"
        case .stopping, .stopped: "stop.circle"
        case .done: "checkmark.circle"
        case .unconfirmed: "questionmark.circle"
        case .failed: "exclamationmark.triangle"
        }
    }
}

extension EnvironmentValues {
    /// Glass can only be drawn on a real screen. Pictures for tests get a plain ground instead.
    @Entry var drawsGlass = true
}

private struct Floating: ViewModifier {
    @Environment(\.drawsGlass) private var drawsGlass
    func body(content: Content) -> some View {
        if drawsGlass { content.glassEffect(.regular, in: .rect(cornerRadius: Theme.corner)) } else { content.background(.background.secondary, in: .rect(cornerRadius: Theme.corner)) }
    }
}

extension View {
    /// The ground of everything that floats over other apps.
    func floating() -> some View { modifier(Floating()) }
}
