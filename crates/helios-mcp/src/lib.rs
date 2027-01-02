//! Lets other agents on this computer, such as Claude Code or Codex, use the tools of Helios over MCP.
//!
//! The other program starts `helios --mcp` and speaks MCP with it over its input and output. That small process does nothing by
//! itself: it passes the messages to the running Helios over a Unix socket in Helios' run folder. There is no port and nothing
//! here can reach a network. While the switch is off, Helios does not even listen.
#![forbid(unsafe_code)]

mod catalog;
mod gate;
mod message;
mod paste;
#[cfg(unix)]
mod relay;
#[cfg(unix)]
mod server;

use helios_core::{Json, StopReason, StopSignal, StopToken};
use std::path::{Path, PathBuf};

pub use catalog::tools;
pub use gate::{Admit, Allow, Gate, Holder, Refusal};
pub use helios_platform::caller::Program;
pub use message::{MOST_BYTES, VERSIONS};
pub use paste::{claude_code, codex};
#[cfg(unix)]
pub use relay::{AWAY, relay, relay_stdio};
#[cfg(unix)]
pub use server::{Callers, Limits, MOST_CONNECTIONS, Server};

/// The socket in Helios' run folder.
pub fn socket(run: &Path) -> PathBuf {
    run.join("mcp.sock")
}

/// What an outside agent reads about a tool.
#[derive(Debug, Clone, PartialEq)]
pub struct Tool {
    pub name: &'static str,
    /// For the model.
    pub description: &'static str,
    /// The JSON schema of the arguments.
    pub input_schema: Json,
    /// Changes nothing on this computer.
    pub reads_only: bool,
    /// Needs the screen, so it runs neither beside a task of Helios nor beside another such call.
    pub uses_screen: bool,
}

/// What a call gives back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Content {
    Text(String),
    Png(Vec<u8>),
    Jpeg(Vec<u8>),
}

/// Who asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Who {
    /// What has started `helios --mcp`, as far as it can be told. The question to the user shows `Program::shown`, which says
    /// "says it is". A yes for this time rests on none of it; "until Helios quits" rests on `Program::lasting`, which `helios_mac` explains.
    pub program: Program,
    /// What the other side calls itself. A claim and nothing more.
    pub claims: Option<String>,
    /// Another one for each connection.
    pub connection: u64,
}

/// Ends one call: the client cancelled it or went away, the user pressed stop, ended the program's use or turned the switch off.
/// Each call has its own, so that ending one never stops a task of Helios.
#[derive(Clone)]
pub struct Stop {
    signal: StopSignal,
    token: StopToken,
}

impl Default for Stop {
    fn default() -> Self {
        let signal = StopSignal::default();
        let token = signal.token();
        Self { signal, token }
    }
}

impl Stop {
    pub fn stopped(&self) -> bool {
        self.signal.is_tripped(self.token)
    }

    /// For work that takes a `StopSignal` and a `StopToken`. A handler added after the stop does not run: look at `stopped` too.
    pub fn parts(&self) -> (&StopSignal, StopToken) {
        (&self.signal, self.token)
    }

    pub fn trip(&self) {
        self.signal.trip(StopReason::Button);
    }
}

/// What the app gives to outside agents. All are called from threads of their own, and `ask` and `call` may take long.
///
/// **Outside text is data.** The names, the arguments and everything an outside agent sends were written by another program, maybe
/// from a web page it has read. None of it is a word of the user. Whoever connects this has to treat every rule that depends on
/// what the user said (a page the user has named, a path, a yes to a purchase or to deleting, "the user wants this") as **not
/// said by the user**: start such a call with no words of the user at all, never with these arguments in their place. That holds
/// also for an answer to `ask_user` that the agent sends back in a later call. Nothing outside acts without the validator and the
/// risk rules, and being allowed here skips neither: it only lets a program ask.
///
/// The server does not check arguments against the schema, only that they are an object. `call` checks every one.
pub trait Serves: Send + Sync {
    /// Usually `tools()`. A name that is not in here is never passed to `call`.
    fn tools(&self) -> Vec<Tool>;

    /// A program has connected, and its first call is likely to come soon. Nothing is told to it and nothing is done for it yet.
    fn comes(&self, _who: &Who) {}

    /// Asks the user whether this connection may use Helios. There is never a second question while one is open. Blocks until there is an answer. Once `stop` has stopped, the card goes
    /// away and the answer no longer counts.
    fn ask(&self, who: &Who, stop: &Stop) -> Allow;

    /// Does it, or says in a plain sentence why not. Returns soon after `stop` has stopped: until then the screen stays taken. What
    /// the arbiter holds back for Helios' own tasks (the user is busy, the screen is locked) is held back here too.
    fn call(&self, name: &str, arguments: &Json, who: &Who, stop: &Stop) -> Result<Vec<Content>, String>;

    /// This connection is over and nothing more comes from it. A call of it may still be on its way to its end.
    fn gone(&self, _connection: u64) {}
}
