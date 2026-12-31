//! What the user pastes to tell Claude Code or Codex about Helios. Helios itself changes nothing of theirs.
use helios_core::Json;
use std::path::{Path, PathBuf};

/// Of `Helios.app` the program inside it, anything else as it is.
fn program(app: &Path) -> PathBuf {
    if app.extension().is_some_and(|kind| kind == "app") { app.join("Contents/MacOS/Helios") } else { app.into() }
}

/// A line for the Terminal.
pub fn claude_code(app: &Path) -> String {
    let path = program(app).to_string_lossy().replace('\'', r"'\''");
    format!("claude mcp add helios -- '{path}' --mcp")
}

/// Lines for `~/.codex/config.toml`.
pub fn codex(app: &Path) -> String {
    // TOML reads a text in quotes as JSON does.
    let path = Json::text(program(app).to_string_lossy());
    format!("[mcp_servers.helios]\ncommand = {path}\nargs = [\"--mcp\"]")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_with_spaces_and_quotes_stay_one_word() {
        let app = Path::new("/Applications/Bo's Tools/Helios.app");
        assert_eq!(claude_code(app), r"claude mcp add helios -- '/Applications/Bo'\''s Tools/Helios.app/Contents/MacOS/Helios' --mcp");
        assert_eq!(codex(app), "[mcp_servers.helios]\ncommand = \"/Applications/Bo's Tools/Helios.app/Contents/MacOS/Helios\"\nargs = [\"--mcp\"]");
        assert!(claude_code(Path::new("/x/helios")).contains("'/x/helios' --mcp"));
    }
}
