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
/// How the cursor glides: a start in seconds plus the way at this speed in points per second, within these limits.
pub const GLIDE_START: f64 = 0.12;
pub const GLIDE_SPEED: f64 = 3200.0;
pub const GLIDE_SHORTEST: f64 = 0.15;
pub const GLIDE_LONGEST: f64 = 0.45;
/// Points. How far the light along the edges of the display Helios is using reaches inwards.
pub const EDGE_STRIP: f64 = 64.0;
/// How long the tick or cross stays beside the cursor.
pub const RESULT_SHOWN: Duration = Duration::from_millis(1200);
/// Hot corners. Points around the corner that count as being in it.
pub const CORNER_SIZE: f64 = 2.0;
/// Points per second. Slower is somebody on the way to something else.
pub const CORNER_SPEED: f64 = 900.0;
/// The speed is measured over about this many seconds.
pub const CORNER_MEMORY: f64 = 0.12;
/// Points the mouse has to go away before the same corner counts again.
pub const CORNER_AWAY: f64 = 60.0;
/// Seconds the mouse has to stay in the corner for voice until the orb comes free.
pub const CORNER_HOLD: f64 = 0.45;
/// Half of the shortest time between two taps of the trackpad, so that they come evenly.
pub const PULL_TICK: Duration = Duration::from_millis(8);
/// Marks the events Helios makes itself, so that it never presses its own buttons and never takes them for the user's.
pub const EVENT_TAG: i64 = 0x4845_4C49_4F53;
/// How long an answer stays on the screen, unless the mouse is over it.
pub const ANSWER_SHOWN: Duration = Duration::from_secs(10);
/// "Stopped" says nothing that somebody would have to read.
pub const STOPPED_SHOWN: Duration = Duration::from_secs(2);
/// Longer answers get room to scroll.
pub const SHORT_ANSWER: usize = 200;
/// How long quitting waits until everything has stopped.
pub const QUIT_LIMIT: Duration = Duration::from_secs(2);
/// How long a model stays after an answer, and after the bar was closed without a request.
pub const MODEL_IDLE: Duration = Duration::from_secs(120);
pub const MODEL_UNUSED: Duration = Duration::from_secs(20);
/// A browser that was asked for its pages keeps them ready, which costs it memory. So long unused, it is told to stop.
pub const PAGES_UNUSED: Duration = Duration::from_secs(600);
/// How often Helios looks for such browsers.
pub const PAGES_CHECK: Duration = Duration::from_secs(60);
/// How often Helios looks whether it has to listen for its name again.
pub const LISTENS_AGAIN: Duration = Duration::from_secs(5);
/// So long the key that opens Helios is held down before it means talking. Anything shorter opens it as usual.
pub const HOLD_TO_TALK: Duration = Duration::from_millis(250);
/// Voice. How long somebody has to be quiet until the utterance is over, and how long one may be.
pub const UTTERANCE_PAUSE: Duration = Duration::from_millis(700);
/// After so much silence it is written down what was said so far, and asked whether that is whole. Both are there when the sentence counts as over.
pub const PAUSE_LOOKED_AT: Duration = Duration::from_millis(180);
/// The same where a model has said in the pause that the sentence is whole.
pub const UTTERANCE_PAUSE_JUDGED: Duration = Duration::from_millis(400);
/// The same while the model still thinks about it.
pub const UTTERANCE_PAUSE_ASKED: Duration = Duration::from_millis(1000);
pub const UTTERANCE_LONGEST: Duration = Duration::from_secs(60);
/// How long the model may take to say whether words are finished and meant for Helios. Then they count.
pub const JUDGE_LIMIT: Duration = Duration::from_millis(1500);
/// After an unfinished sentence, so long without another word and what was said goes as it is.
pub const UNFINISHED_WAIT: Duration = Duration::from_millis(2500);
/// The same for somebody who has asked for more patience.
pub const UNFINISHED_WAIT_PATIENT: Duration = Duration::from_secs(5);
/// How long an answer beside a task may take. After that the words go to the task.
pub const ASIDE_ANSWER: Duration = Duration::from_secs(20);
/// How long that answer stays beside the orb.
pub const ASIDE_NOTE: Duration = Duration::from_secs(10);
/// Shorter sounds are a click or a cough. What was heard just before counts as part of the utterance.
pub const UTTERANCE_START: Duration = Duration::from_millis(100);
pub const UTTERANCE_BEFORE: Duration = Duration::from_millis(600);
/// How long Helios waits for the final words before it takes those it has.
pub const FINAL_WORDS: Duration = Duration::from_secs(2);
/// Speaking for this long interrupts Helios.
pub const INTERRUPT: Duration = Duration::from_millis(200);
/// Listening ends after this long without anybody saying anything.
pub const LISTEN_IDLE: Duration = Duration::from_secs(300);
/// So long after it was called or has answered, Helios listens without its name.
pub const STAYS_AWAKE: Duration = Duration::from_secs(20);
/// The microphone is given up if it stays silent like a dead one for this long.
pub const SOUND_LOST: Duration = Duration::from_secs(5);
/// Helios hears itself if this share of the words comes in the same order in what it said within this time.
pub const ECHO_SHARE: f64 = 0.7;
pub const ECHO_MEMORY: Duration = Duration::from_secs(10);
/// What begins while Helios speaks, or not later than this after it, is never carried out. Only a stop is.
pub const ECHO_BEGINS: Duration = Duration::from_millis(300);
/// Speaking is given up if nothing moves on for this long.
pub const SPEECH_LOST: Duration = Duration::from_secs(10);
/// How often voice looks whether something is late, or whether it has to end.
pub const VOICE_TICK: Duration = Duration::from_millis(100);
/// Helios' own voice ends with Helios. If a voice goes on for this long after that, it is a person.
pub const VOICE_GOES_ON: Duration = Duration::from_millis(400);
/// So much of such an utterance may be from the time when Helios still spoke. In more of it, too many words could be its own.
pub const VOICE_MIXED: Duration = Duration::from_millis(800);
/// How long a remark stays beside the orb, and how long it says at the start which key ends it.
pub const VOICE_NOTE: Duration = Duration::from_secs(5);
/// With simple words: after so much silence Helios says that it still works, and after that so often.
pub const STILL_AT_IT_AFTER: Duration = Duration::from_secs(8);
pub const STILL_AT_IT_EVERY: Duration = Duration::from_secs(30);
/// Learning a voice by repeating: after so much silence the sentence is said again, and so often. Then it ends.
pub const REPEATS_AFTER: Duration = Duration::from_secs(9);
pub const REPEATS: u32 = 3;
/// A card that may be answered aloud is asked about again after so much silence, and so often.
pub const ASKS_AGAIN_AFTER: Duration = Duration::from_secs(12);
pub const ASKS_AGAIN: u32 = 2;
/// So often it is begun anew if nothing of it could be heard.
pub const READS_A_CARD: u32 = 3;
/// Letters of what was heard that fit beside the orb. The newest are shown.
pub const VOICE_WORDS: usize = 80;
/// A question to the user that nobody answered ends after this time. That is never a yes.
pub const CARD_EXPIRES: Duration = Duration::from_secs(300);
/// Allow does nothing this long after its card appeared or got the keyboard back, so that nobody presses it with a click meant for something else.
pub const ALLOW_WAITS: Duration = Duration::from_millis(500);
/// The hand that pressed a button of a card is still on the mouse this long after the card has gone.
pub const AFTER_CARD: Duration = Duration::from_millis(500);
