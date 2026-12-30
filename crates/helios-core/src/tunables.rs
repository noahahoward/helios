//! Every number that somebody might want to change, once. No other file repeats one of them.
use std::time::Duration;

/// The longest path a Unix socket may have on macOS, in bytes.
pub const SOCKET_PATH_BYTES: usize = 103;
pub const LOG_FILE_BYTES: u64 = 5_000_000;
pub const LOG_FILES: u32 = 5;
/// How long an emergency stop waits for one part before it goes on to the next.
pub const STOP_PART: Duration = Duration::from_millis(100);
/// After this time Helios says that something does not stop.
pub const STOP_LIMIT: Duration = Duration::from_secs(3);
/// The main thread is asked this often whether it is alive, and has this long to answer.
pub const WATCHDOG_PAUSE: Duration = Duration::from_millis(250);
pub const WATCHDOG_LIMIT: Duration = Duration::from_secs(1);
