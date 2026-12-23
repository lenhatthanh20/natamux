//! The files of `claude --settings`, for a worktree whose own hook file is the user's: one with the
//! `Interrupt` hook, one without it for a Claude Code that does not know the event.

use std::path::{Path, PathBuf};

use natamux_agents::hook_files::{claude_code_status_line, hook_file_text_of};
use natamux_core::agents::hook_settings::claude_code_hook_settings;

use crate::terminals::isolation_plan::{CLAUDE_INTERRUPT_SETTINGS_FILE, CLAUDE_SETTINGS_FILE};

/// Writes both and gives the one without the hook, which every version reads.
pub fn write_claude_settings(
    data_dir: &Path,
    daemon_url: &str,
    bin_dir: Option<&str>,
) -> std::io::Result<PathBuf> {
    for interrupt in [false, true] {
        let mut settings = claude_code_hook_settings(daemon_url, interrupt);
        // Claude Code tells its plan limits only to its status line; `natamux statusline` passes
        // them on and still runs the user's own status line.
        settings["statusLine"] = claude_code_status_line(bin_dir);
        let file = settings_for(&data_dir.join(CLAUDE_SETTINGS_FILE), interrupt);
        std::fs::write(file, hook_file_text_of(&settings))?;
    }
    Ok(data_dir.join(CLAUDE_SETTINGS_FILE))
}

/// The file for a Claude Code: `settings`, or the one with the `Interrupt` hook beside it.
pub(super) fn settings_for(settings: &Path, interrupt: bool) -> PathBuf {
    if interrupt {
        settings.with_file_name(CLAUDE_INTERRUPT_SETTINGS_FILE)
    } else {
        settings.to_path_buf()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_file_for_a_newer_claude_code_names_the_interrupt_hook() {
        let name = format!("natamux-claude-settings-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&dir).unwrap();

        let path = write_claude_settings(&dir, "http://127.0.0.1:1", None).unwrap();

        assert_eq!(path, dir.join("claude-code-settings.json"));
        for interrupt in [false, true] {
            let text = std::fs::read_to_string(settings_for(&path, interrupt)).unwrap();
            let settings: serde_json::Value = serde_json::from_str(&text).unwrap();
            assert!(settings["hooks"]["Stop"].is_array());
            assert_eq!(settings["hooks"]["Interrupt"].is_array(), interrupt);
            assert_eq!(settings["statusLine"]["command"], "natamux statusline");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
