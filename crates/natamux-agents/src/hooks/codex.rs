//! The adapter of Codex (`codex-hooks.ts`). Its events and fields are named as Claude Code's.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use natamux_core::json::parse_js;
use natamux_core::zod::{self, Issues, ZodError};
use serde_json::{Map, Value, json};

use super::fields;
use super::{
    HookResult, LAST_MESSAGE_KEY, NormalizedHook, Signal, last_line, question_of, runs_ask,
    slice_utf16, tool_summary,
};
use crate::usage::session_file;

// As Claude Code's: an agent's question is cut to this many UTF-16 units.
const MAX_MESSAGE_LENGTH: usize = 500;

fn signal(event: &str, question: Option<&str>) -> Option<Signal> {
    match event {
        "UserPromptSubmit" => Some(Signal::Prompt),
        "PreToolUse" | "PostToolUse" => Some(Signal::Activity),
        "PermissionRequest" => Some(Signal::Asking),
        "Stop" if question.is_some() => Some(Signal::TurnAsked),
        // Esc ends the turn too: Codex then waits for the next prompt.
        "Stop" | "Interrupt" => Some(Signal::TurnEnded),
        _ => None,
    }
}

// Codex runs a shell command as a list of words, often ["bash", "-lc", "<script>"].
fn command_text(command: Option<&Value>) -> Option<String> {
    match command? {
        Value::String(text) => Some(text.clone()),
        Value::Array(words) => {
            let words: Option<Vec<&str>> = words.iter().map(Value::as_str).collect();
            let words = words?;
            let flag = words
                .iter()
                .position(|word| *word == "-lc" || *word == "-c");
            match flag.and_then(|index| words.get(index + 1)) {
                Some(script) => Some((*script).to_string()),
                None => Some(words.join(" ")),
            }
        }
        _ => None,
    }
}

pub fn normalize(raw: &Value, _home: &Path) -> HookResult {
    let mut issues = Issues::default();
    let Some(map) = zod::object(Some(raw), &[], &mut issues) else {
        return Err(ZodError(issues.0));
    };
    let event = fields::event_name(map, "hook_event_name", &mut issues);
    let cwd = fields::text(map, "cwd", &mut issues);
    let session_id = fields::text(map, "session_id", &mut issues);
    let transcript = fields::text(map, "transcript_path", &mut issues);
    // `turn_id` is read by the schema, but nothing uses it.
    fields::text(map, "turn_id", &mut issues);
    let tool_name = fields::text(map, "tool_name", &mut issues);
    // Codex sends null when there is no last message; that must not lose the turn end.
    let last_message = map
        .get("last_assistant_message")
        .and_then(Value::as_str)
        .filter(|_| event == "Stop");
    issues.into_result(Some(()))?;
    let mut tool_input = fields::object_or_empty(map.get("tool_input"));
    let command = command_text(tool_input.get("command"));
    // The CLI already asked; the end of the call that ran `natamux ask` is no answer (T-0008).
    if event == "PostToolUse" && command.as_deref().is_some_and(runs_ask) {
        return Ok(None);
    }
    let question = last_message.and_then(question_of);
    let Some(signal) = signal(&event, question) else {
        return Ok(None);
    };
    let summary = match event.as_str() {
        "PreToolUse" => {
            if let Some(command) = &command {
                tool_input.insert("command".into(), json!(command));
            }
            tool_summary(tool_name.as_deref(), Some(&tool_input), cwd.as_deref())
        }
        "UserPromptSubmit" => Some("Reading the prompt".to_string()),
        _ => None,
    };
    let mut details = Map::new();
    details.insert("hook".into(), json!(event));
    if let Some(id) = session_id {
        details.insert("sessionId".into(), json!(id));
    }
    if let Some(question) = question {
        let question = slice_utf16(question, MAX_MESSAGE_LENGTH);
        details.insert("message".into(), json!(question));
    } else if let Some(line) = last_message.and_then(last_line) {
        details.insert(LAST_MESSAGE_KEY.into(), json!(line));
    }
    Ok(Some(NormalizedHook {
        signal,
        cwd,
        details,
        summary,
        tool: tool_name,
        transcript,
    }))
}

/// How much of the end of a session file is read. The end of a turn is one of its last lines.
const TAIL_BYTES: u64 = 64 * 1024;

/// The end of the file. The line it cuts is no JSON any more, so it counts for nothing.
fn tail(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let start = file.metadata()?.len().saturating_sub(TAIL_BYTES);
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    file.take(TAIL_BYTES).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// The payload of a line that starts or ends a turn.
fn turn_event(line: &str) -> Option<Map<String, Value>> {
    let entry = parse_js(line).ok()?;
    let payload = entry.get("payload")?.as_object()?;
    let kind = payload.get("type")?.as_str()?;
    let turns = ["task_started", "task_complete", "turn_aborted"];
    let is_turn = entry.get("type")?.as_str()? == "event_msg" && turns.contains(&kind);
    is_turn.then(|| payload.clone())
}

/// The failure of the last turn in a session file, as the hook that Codex does not send: it only
/// writes `task_complete` with an `error` there (seen in 0.177.4). The file is an internal format
/// of Codex, so any other shape tells nothing.
pub fn failed_turn(transcript: &str, home: &Path) -> Option<NormalizedHook> {
    let path = session_file(transcript, home)?;
    let turn = tail(&path).ok()?.lines().rev().find_map(turn_event)?;
    if turn.get("type")?.as_str()? != "task_complete" {
        return None;
    }
    // The turn of a subagent names the turn it works for, which may still run.
    let root = turn.get("root_turn_id");
    if root.is_some() && root != turn.get("turn_id") {
        return None;
    }
    let error = turn.get("error")?.as_object()?;
    let message = error.get("message")?.as_str()?;
    let mut details = Map::new();
    // As the hooks of other agents name a limit.
    if error.get("codex_error_info").and_then(Value::as_str) == Some("usage_limit_exceeded") {
        details.insert("error".into(), json!("rate_limit"));
    }
    let message = slice_utf16(message, MAX_MESSAGE_LENGTH);
    details.insert("message".into(), json!(message));
    Some(NormalizedHook {
        signal: Signal::Failed,
        cwd: None,
        details,
        summary: None,
        tool: None,
        transcript: Some(transcript.to_string()),
    })
}

#[cfg(test)]
#[path = "codex_tests.rs"]
mod tests;
