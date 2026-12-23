//! How Claude Code reports to the daemon.

/// The hook events Natamux listens to, in core's order. `Interrupt` stays the last.
pub const CLAUDE_CODE_HOOK_EVENTS: [&str; 10] = [
    "UserPromptSubmit",
    "PreToolUse",
    "PostToolUse",
    "PostToolUseFailure",
    "PermissionRequest",
    "Notification",
    "Stop",
    "SubagentStop",
    "StopFailure",
    "Interrupt",
];

/// The events to name in a settings file. Claude Code runs `Interrupt` from 2.1.335 on; 2.1.331 and
/// older open a dialog at start for an event they do not know.
pub fn claude_code_hook_events(interrupt: bool) -> &'static [&'static str] {
    let events: &'static [&'static str] = &CLAUDE_CODE_HOOK_EVENTS;
    if interrupt {
        events
    } else {
        &events[..events.len() - 1]
    }
}

/// The header that names the task of a hook.
pub const TASK_ID_HEADER: &str = "X-Natamux-Task";
/// The terminal the agent runs in, which tells the stage inside a group.
pub const TERMINAL_HEADER: &str = "X-Natamux-Terminal";

pub const TOKEN_ENV_VAR: &str = "NATAMUX_TOKEN";
pub const TASK_ENV_VAR: &str = "NATAMUX_TASK_ID";
pub const TERMINAL_ENV_VAR: &str = "NATAMUX_TERMINAL";

/// Claude Code tells its plan limits only to its status line, so Natamux's status line
/// (`natamux statusline`) passes them on and then runs the user's own.
pub const STATUS_LINE_ARG: &str = "statusline";

/// Whether a `statusLine` of Claude Code's settings is Natamux's own.
pub fn is_natamux_status_line(line: &serde_json::Value) -> bool {
    line.get("command")
        .and_then(serde_json::Value::as_str)
        .is_some_and(|command| {
            command.contains("natamux") && command.trim_end().ends_with(STATUS_LINE_ARG)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_interrupt_is_left_out_for_an_older_claude_code() {
        let all = claude_code_hook_events(true);
        let older = claude_code_hook_events(false);
        assert_eq!(all, CLAUDE_CODE_HOOK_EVENTS);
        assert_eq!(all.split_last(), Some((&"Interrupt", older)));
    }
}
