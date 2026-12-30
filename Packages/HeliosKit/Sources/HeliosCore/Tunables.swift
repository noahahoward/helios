/// Every number that somebody might want to change, once. No other file repeats one of them.
public enum Tunables {
    /// The longest path a Unix socket may have on macOS, in bytes.
    public static let socketPathBytes = 103
    public static let logFileBytes = 5_000_000
    public static let logFiles = 5
    /// How long Helios waits for the user to allow an app in macOS's dialog.
    public static let permissionWaitSeconds = 120
    /// How many apps the permissions page offers.
    public static let knownApps = 10
    /// How long a shortcut has to be down before it counts as held.
    public static let holdDelay = Duration.milliseconds(250)
    /// How long an emergency stop waits for one part before it goes on to the next.
    public static let stopPartSeconds = 0.1
    /// After this time Helios says that something does not stop.
    public static let stopLimit = Duration.seconds(3)
    /// The main thread is asked this often whether it is alive, and has this long to answer.
    public static let watchdogPause = 0.25
    public static let watchdogLimit = Duration.seconds(1)
    /// The mark on every event Helios makes: "HELIOS" in letters.
    public static let eventTag: Int64 = 0x4845_4C49_4F53
    /// How the cursor glides: a start, a speed in points per second, and limits in seconds.
    public static let glideStart = 0.12, glideSpeed = 3200.0, glideShortest = 0.15, glideLongest = 0.45
    /// How much longer than planned a glide may take, in seconds, before the cursor is put where it should be.
    public static let glideGrace = 0.25
    public static let edgeStripWidth = 3.0
    /// How long the tick or the cross stays before the cursor goes away.
    public static let resultSeconds = 1.2
    /// A longer answer opens the HUD to a scrolling text. In characters.
    public static let shortAnswer = 200
    /// How long an answer stays in the HUD, in seconds.
    public static let answerSeconds = 10.0
    /// How long after a task the command bar offers to follow up on it.
    public static let followUpMinutes = 10
}
