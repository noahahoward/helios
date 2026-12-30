import Foundation
import HeliosCore
import Synchronization

/// Notices when the main thread hangs. Then the stop button and the shortcut no longer work, so Helios has to stop by itself.
/// Runs on a thread of its own.
public final class MainThreadWatchdog: Sendable {
    private let limit: Duration
    private let ping: @Sendable (@escaping @Sendable () -> Void) -> Void
    private let onHang: @Sendable () -> Void
    /// Rises with every start and stop. A thread that finds another number ends.
    private let run = Mutex(0)

    /// `ping` asks the main thread to call back. Usually `{ answer in DispatchQueue.main.async(execute: answer) }`.
    public init(limit: Duration, ping: @escaping @Sendable (@escaping @Sendable () -> Void) -> Void, onHang: @escaping @Sendable () -> Void) {
        self.limit = limit
        self.ping = ping
        self.onHang = onHang
    }

    public func start() {
        let mine = run.withLock { $0 += 1; return $0 }
        Thread.detachNewThread { [self] in
            while run.withLock({ $0 == mine }) {
                let answered = DispatchSemaphore(value: 0)
                ping { answered.signal() }
                if answered.wait(timeout: .now() + limit.seconds) == .timedOut {
                    guard run.withLock({ $0 == mine }) else { return }
                    onHang()
                    answered.wait()                               // once per hang, however long it takes
                }
                Thread.sleep(forTimeInterval: Tunables.watchdogPause)
            }
        }
    }

    public func stop() { run.withLock { $0 += 1 } }
}

extension Duration {
    var seconds: Double { Double(components.seconds) + Double(components.attoseconds) / 1e18 }
}
