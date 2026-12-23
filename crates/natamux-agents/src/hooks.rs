//! What an agent tells Natamux (`agent-signals.ts`, `summary-text.ts`, `agent-adapters.ts`): the
//! signals, one adapter per agent that turns its hook into the common form, and the events a
//! signal means for a task in a state.

use std::path::Path;

use natamux_core::js::{is_js_space, utf16_len};
use natamux_core::privacy::redact::redact_text;
use natamux_core::zod::ZodError;
use natamux_proto::tasks::task::TaskState;
use natamux_proto::terminals::text::plain_text;
use serde_json::{Map, Value};

pub mod claude_code;
pub mod codex;
pub mod copilot;
pub mod cursor;
pub mod droid;
mod fields;
pub mod gemini;
pub mod opencode;
pub mod qwen;

pub use copilot::COPILOT_EVENT_FIELD;

pub const SUMMARY_LENGTH: usize = 80;

/// Keys of a hook's details about background work (T-0390). `WAKE_KEY` = `BACKGROUND`: a prompt
/// that background work sent, not the user. `PROMPT_HEAD_KEY`: the start of the user's prompt,
/// only to match a scheduled prompt; the daemon drops it before it logs anything.
/// `SCHEDULED_KEY`: the scheduled prompts left at a turn end. `BACKGROUND_RESULT_KEY`: the turn
/// that ends was started by background work.
pub const WAKE_KEY: &str = "wake";
pub const BACKGROUND: &str = "background";
pub const PROMPT_HEAD_KEY: &str = "promptHead";
pub const SCHEDULED_KEY: &str = "scheduled";
pub const BACKGROUND_RESULT_KEY: &str = "backgroundResult";

/// The ids of the background work that still runs at a turn end. The id of a subagent is the
/// `agentId` of its hooks.
pub const RUNNING_KEY: &str = "running";

/// The hook of a subagent that ended. It says nothing about the turn of the main thread.
pub const SUBAGENT_END: &str = "SubagentStop";

/// The last line the agent wrote before a plain turn end, for `agent.finished` only.
pub const LAST_MESSAGE_KEY: &str = "lastMessage";
const LAST_MESSAGE_LENGTH: usize = 200;

/// What an agent tells Natamux, whatever the agent calls it. `TurnPaused`: the turn ended, but the
/// agent's background work will wake it again. `TurnAsked`: the turn ended on a question to the
/// user.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    Prompt,
    Activity,
    Asking,
    TurnEnded,
    TurnPaused,
    TurnAsked,
    Failed,
}

/// `AGENT_SIGNALS`.
pub const SIGNALS: [Signal; 7] = [
    Signal::Prompt,
    Signal::Activity,
    Signal::Asking,
    Signal::TurnEnded,
    Signal::TurnPaused,
    Signal::TurnAsked,
    Signal::Failed,
];

impl Signal {
    pub fn as_str(self) -> &'static str {
        match self {
            Signal::Prompt => "prompt",
            Signal::Activity => "activity",
            Signal::Asking => "asking",
            Signal::TurnEnded => "turn-ended",
            Signal::TurnPaused => "turn-paused",
            Signal::TurnAsked => "turn-asked",
            Signal::Failed => "failed",
        }
    }

    /// The end of a turn: plain, on a question, or with background work left.
    pub fn ends_turn(self) -> bool {
        matches!(
            self,
            Signal::TurnEnded | Signal::TurnPaused | Signal::TurnAsked
        )
    }
}

/// A hook of one agent, turned into the common form.
#[derive(Clone, Debug, PartialEq)]
pub struct NormalizedHook {
    pub signal: Signal,
    pub cwd: Option<String>,
    /// In the key order Node builds.
    pub details: Map<String, Value>,
    /// One line on what the agent does now, such as "Edit src/a.ts".
    pub summary: Option<String>,
    /// The tool of this hook, as the agent names it (`Edit`, `Read`). None when the hook has none.
    pub tool: Option<String>,
    /// The session file that holds the token usage. Not in `details`, so it stays out of the log.
    pub transcript: Option<String>,
}

pub type HookResult = Result<Option<NormalizedHook>, ZodError>;

/// One adapter per agent. `normalize` gives Err for input that is not a hook of this agent, and
/// Ok(None) for a hook that Natamux does not use.
#[derive(Clone, Copy)]
pub struct Adapter {
    id: &'static str,
    run: fn(&Value, &Path) -> HookResult,
}

impl Adapter {
    pub fn id(&self) -> &'static str {
        self.id
    }

    /// `home` is where Copilot keeps its sessions.
    pub fn normalize(&self, raw: &Value, home: &Path) -> HookResult {
        (self.run)(raw, home)
    }
}

// Add an agent here: write its adapter, then list it.
const ADAPTERS: [Adapter; 8] = [
    Adapter {
        id: "claude-code",
        run: claude_code::normalize,
    },
    Adapter {
        id: "codex",
        run: codex::normalize,
    },
    Adapter {
        id: "gemini",
        run: gemini::normalize,
    },
    Adapter {
        id: "copilot",
        run: copilot::normalize,
    },
    Adapter {
        id: "cursor",
        run: cursor::normalize,
    },
    Adapter {
        id: "opencode",
        run: opencode::normalize,
    },
    Adapter {
        id: "qwen",
        run: qwen::normalize,
    },
    Adapter {
        id: "droid",
        run: droid::normalize,
    },
];

pub fn find_adapter(id: &str) -> Option<Adapter> {
    ADAPTERS.iter().find(|adapter| adapter.id == id).copied()
}

pub fn known_agent_ids() -> Vec<&'static str> {
    ADAPTERS.iter().map(|adapter| adapter.id).collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlannedEvent {
    pub kind: &'static str,
    pub payload: Map<String, Value>,
}

fn planned(kind: &'static str, payload: &Map<String, Value>) -> PlannedEvent {
    PlannedEvent {
        kind,
        payload: payload.clone(),
    }
}

/// Why a task in needs input waits. `Hook`: a permission prompt or an options dialog of the agent;
/// the agent working again, or ending its turn, ends it. `OtherAgent`: the same, but this hook
/// does not come from the one that asked (the main thread or a subagent), so neither its work nor
/// its turn end ends the wait. `Answer`: a question in plain text or `natamux ask`; only the
/// user's answer (a prompt) ends it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wait {
    Hook,
    OtherAgent,
    Answer,
}

// Brings an idle task back to running, then adds the closing event. A task that waits for an
// answer keeps waiting: the turn end is no answer. A hook's wait ends with the turn of the one
// that asked: a permission the user denied leaves no other hook to end it.
fn end_turn(
    state: TaskState,
    wait: Wait,
    closing: &'static str,
    payload: &Map<String, Value>,
) -> Vec<PlannedEvent> {
    match (state, wait) {
        (TaskState::Running, _) => vec![planned(closing, payload)],
        (TaskState::Idle, _) | (TaskState::NeedsInput, Wait::Hook) => {
            // The last line belongs to the turn end: the log keeps it once.
            let mut start = payload.clone();
            start.remove(LAST_MESSAGE_KEY);
            vec![planned("agent.resumed", &start), planned(closing, payload)]
        }
        _ => Vec::new(),
    }
}

fn woken(payload: &Map<String, Value>) -> bool {
    payload.get(WAKE_KEY).and_then(Value::as_str) == Some(BACKGROUND)
}

/// Which task events a signal means for a task in this state. `wait` counts only in needs input.
/// An empty list means "ignore it", so the event log does not fill up with calls that change
/// nothing.
pub fn plan_signal_events(
    state: TaskState,
    wait: Wait,
    signal: Signal,
    payload: &Map<String, Value>,
) -> Vec<PlannedEvent> {
    match signal {
        Signal::Prompt => match state {
            TaskState::Draft => vec![
                planned("task.readied", payload),
                planned("agent.started", payload),
            ],
            TaskState::Ready => vec![planned("agent.started", payload)],
            // Background work sent this prompt, so the user did not answer yet.
            TaskState::NeedsInput if wait != Wait::Hook && woken(payload) => Vec::new(),
            TaskState::Idle | TaskState::NeedsInput | TaskState::Review | TaskState::Failed => {
                vec![planned("agent.resumed", payload)]
            }
            _ => Vec::new(),
        },
        // A tool ran, so a permission that was asked for has been answered, or the agent works
        // again after an API error. A tool after `natamux ask`, or of one that did not ask,
        // answers nothing.
        Signal::Activity => match (state, wait) {
            (TaskState::Idle | TaskState::Failed, _) | (TaskState::NeedsInput, Wait::Hook) => {
                vec![planned("agent.resumed", payload)]
            }
            _ => Vec::new(),
        },
        Signal::Asking | Signal::TurnAsked
            if matches!(state, TaskState::Running | TaskState::Idle) =>
        {
            vec![planned("agent.asked", payload)]
        }
        // The turn ended on a question after a hook's wait: the question waits now.
        Signal::TurnAsked if state == TaskState::NeedsInput && wait != Wait::Answer => vec![
            planned("agent.resumed", payload),
            planned("agent.asked", payload),
        ],
        // A turn that background work woke asked again: the newest question is the one to show.
        // The state stays (T-0390); only the user's prompt answers.
        Signal::TurnAsked if state == TaskState::NeedsInput && wait == Wait::Answer => {
            vec![planned("agent.asked", payload)]
        }
        Signal::Asking | Signal::TurnAsked => Vec::new(),
        Signal::TurnEnded => end_turn(state, wait, "agent.finished", payload),
        Signal::TurnPaused => end_turn(state, wait, "agent.waiting", payload),
        // A failure ends the wait too: the agent cannot answer any more.
        Signal::Failed if state == TaskState::NeedsInput => vec![
            planned("agent.resumed", payload),
            planned("agent.failed", payload),
        ],
        Signal::Failed => end_turn(state, wait, "agent.failed", payload),
    }
}

/// Whether a shell command runs `natamux ask`: the word `natamux` (or a path that ends in
/// `/natamux`), then the word `ask`. A quoted or echoed "natamux ask" counts too; that only skips
/// one after-tool hook, which changes nothing while the agent runs.
pub fn runs_ask(command: &str) -> bool {
    let breaks = |c: char| c.is_whitespace() || ";&|()\"'".contains(c);
    let words: Vec<&str> = command
        .split(breaks)
        .filter(|word| !word.is_empty())
        .collect();
    words.windows(2).any(|pair| {
        let program = pair[0];
        (program == "natamux" || program.ends_with("/natamux")) && pair[1] == "ask"
    })
}

/// Whether a tool's input is a shell command that runs `natamux ask`. The CLI already asked, so the
/// end of that call is no answer (T-0008): adapters drop that after-tool hook.
pub fn input_runs_ask(tool_input: Option<&Map<String, Value>>) -> bool {
    let command = tool_input.and_then(|input| input.get("command"));
    command.and_then(Value::as_str).is_some_and(runs_ask)
}

// A line without the white space and markdown around it: "**Merge now?**" is "Merge now?".
fn bare(line: &str) -> &str {
    let start = line.trim_start_matches(|c: char| c.is_whitespace() || "*_".contains(c));
    start.trim_end_matches(|c: char| c.is_whitespace() || "*_`)".contains(c))
}

const LIST_MARKS: [&str; 4] = ["- ", "* ", "+ ", "・"];

// "1. A", "2) B", "- C", "* D", "+ E", "・F", "a) G": a line of a list of options.
fn is_list_item(line: &str) -> bool {
    let line = line.trim_start();
    if LIST_MARKS.iter().any(|mark| line.starts_with(mark)) {
        return true;
    }
    let mark = line.trim_start_matches(|c: char| c.is_ascii_digit());
    let digits = line.len() - mark.len();
    if (1..=3).contains(&digits) {
        return mark.starts_with(". ") || mark.starts_with(") ");
    }
    let mut chars = line.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic()) && chars.as_str().starts_with(") ")
}

fn is_question(line: &str) -> bool {
    line.ends_with(['?', '？'])
}

/// The question an agent's last message ends on: its last line, or the line just before the list
/// of options it ends with, when that line ends with a question mark. A last list item that is a
/// question counts too. A heading or a code block at the end is no question. shortcut: a question
/// mid-message or one without "?" counts as none; a missed question still shows as unseen.
pub fn question_of(message: &str) -> Option<&str> {
    // Not `bare`: it would turn a closing code fence into an empty line.
    let mut lines = message.lines().rev().filter(|row| !row.trim().is_empty());
    let last = lines.next()?;
    if last.trim_start().starts_with("```") {
        return None;
    }
    if is_list_item(last) {
        let item = bare(last);
        if is_question(item) {
            return Some(item);
        }
    }
    let line = std::iter::once(last)
        .chain(lines)
        .find(|line| !is_list_item(line))?;
    if line.trim_start().starts_with('#') {
        return None;
    }
    let line = bare(line);
    is_question(line).then_some(line)
}

/// The last line with words in an agent's last message, for the log. Masked before the cut: the
/// start of a token alone is not known as one.
pub(crate) fn last_line(message: &str) -> Option<String> {
    let text = plain_text(message);
    let line = text
        .lines()
        .rfind(|line| line.contains(char::is_alphanumeric))?;
    Some(shorten(&redact_text(line), LAST_MESSAGE_LENGTH))
}

/// `text.slice(0, units)`, counted in UTF-16 units. A pair cut in the middle is dropped whole,
/// where JS keeps a lone surrogate.
pub(crate) fn slice_utf16(text: &str, units: usize) -> &str {
    let mut used = 0;
    let mut end = 0;
    for (index, c) in text.char_indices() {
        used += c.len_utf16();
        if used > units {
            break;
        }
        end = index + c.len_utf8();
    }
    &text[..end]
}

/// One line: white space collapsed, cut to `length` UTF-16 units with an ellipsis.
pub fn shorten(text: &str, length: usize) -> String {
    let mut line = String::new();
    let mut gap = false;
    for c in text.chars() {
        if is_js_space(c) {
            gap = true;
            continue;
        }
        if gap && !line.is_empty() {
            line.push(' ');
        }
        gap = false;
        line.push(c);
    }
    if utf16_len(&line) > length {
        format!("{}…", slice_utf16(&line, length.saturating_sub(1)))
    } else {
        line
    }
}

// A path inside the session's folder is shown from there.
fn relative_path<'a>(path: &'a str, cwd: Option<&str>) -> &'a str {
    match cwd {
        Some(cwd) if !cwd.is_empty() => path
            .strip_prefix(cwd)
            .and_then(|rest| rest.strip_prefix('/'))
            .unwrap_or(path),
        _ => path,
    }
}

/// "Edit src/a.ts", "Bash: pnpm test", or the tool name for any other tool. The other adapters
/// turn their hooks into Claude Code's shape before they call it.
pub fn tool_summary(
    tool_name: Option<&str>,
    tool_input: Option<&Map<String, Value>>,
    cwd: Option<&str>,
) -> Option<String> {
    let tool = tool_name.filter(|name| !name.is_empty())?;
    let text = |key: &str| {
        tool_input
            .and_then(|input| input.get(key))
            .and_then(Value::as_str)
    };
    let file = text("file_path")
        .or_else(|| text("notebook_path"))
        .or_else(|| text("absolute_path"))
        .or_else(|| text("filePath"))
        .or_else(|| text("path"))
        .filter(|file| !file.is_empty());
    if let Some(file) = file {
        let line = format!("{tool} {}", relative_path(file, cwd));
        return Some(shorten(&line, SUMMARY_LENGTH));
    }
    if let Some(command) = text("command").filter(|command| !command.is_empty()) {
        return Some(shorten(&format!("{tool}: {command}"), SUMMARY_LENGTH));
    }
    let pattern = text("pattern")
        .or_else(|| text("url"))
        .or_else(|| text("query"))
        .or_else(|| text("description"))
        .filter(|pattern| !pattern.is_empty());
    let line = match pattern {
        Some(pattern) => format!("{tool} {pattern}"),
        None => tool.to_string(),
    };
    Some(shorten(&line, SUMMARY_LENGTH))
}

#[cfg(test)]
#[path = "hooks_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "hooks/adapters_tests.rs"]
mod adapters_tests;

#[cfg(test)]
#[path = "hooks/new_agents_tests.rs"]
mod new_agents_tests;
