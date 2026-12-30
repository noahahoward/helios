import HeliosCore

/// What the cursor says about what Helios is doing.
public enum CursorState: String, CaseIterable, Sendable { case hidden, thinking, observing, moving, clicking, typing, waiting, delegating, receiving, approval, paused, done, failed }

/// The visible cursor. It only shows; the real click or key press is sent by somebody else, and only the HUD says whether
/// that worked.
public protocol CursorPresenting: Sendable {
    func show(_ state: CursorState, caption: String?) async
    /// Returns when the cursor has arrived, or at once when it was frozen.
    func travel(to point: GlobalPoint, highlight: GlobalRect?) async
    /// Stands still from this moment on, until the next `show`. Works from any thread.
    nonisolated func freeze()
}
