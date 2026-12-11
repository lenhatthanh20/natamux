//! What the agent in each terminal of each task does now (`activities` of
//! `agent-hook-service.ts`). In memory only: it is gone after a restart, and a new hook fills it
//! again. Each change gives back the task's whole activity, for `activity.changed`.

use natamux_agents::hooks::{NormalizedHook, Signal};
use natamux_core::js::iso_now;
use serde_json::{Map, Value, json};

/// `/^(pre|before)/i`
pub(super) fn is_before_tool(name: &str) -> bool {
    let starts = |word: &str| {
        name.get(..word.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(word))
    };
    starts("pre") || starts("before")
}

/// Tools that only read.
const READ_ONLY_TOOLS: [&str; 10] = [
    "Read",
    "Grep",
    "Glob",
    "LS",
    "WebFetch",
    "WebSearch",
    "TodoWrite",
    "read_file",
    "list_directory",
    "ReadFile",
];

fn reads_only(tool: &str) -> bool {
    READ_ONLY_TOOLS.contains(&tool)
}

/// Only a tool that ran, or the end of a turn, can have changed files. A tool that is about to run
/// (PreToolUse, beforeShellExecution, BeforeTool) changed nothing yet, and a tool that only reads
/// changed nothing after it. The tool is the one of this hook: with parallel tools the last line of
/// the terminal can belong to another tool.
pub(super) fn changes_files(hook: &NormalizedHook) -> bool {
    match hook.signal {
        Signal::Activity => {
            hook.details
                .get("hook")
                .and_then(Value::as_str)
                .is_none_or(|name| !is_before_tool(name))
                && !hook.tool.as_deref().is_some_and(reads_only)
        }
        Signal::TurnEnded | Signal::TurnPaused | Signal::TurnAsked | Signal::Failed => true,
        Signal::Prompt | Signal::Asking => false,
    }
}

/// Tasks in the order they got their first line, as a JS `Map` keeps them.
#[derive(Default)]
pub struct Activities {
    tasks: Vec<(String, Map<String, Value>)>,
}

impl Activities {
    fn lines_of(&self, task_id: &str) -> Map<String, Value> {
        self.tasks
            .iter()
            .find(|(known, _)| known == task_id)
            .map(|(_, lines)| lines.clone())
            .unwrap_or_default()
    }

    /// Stores `lines`; a task with no line is dropped. Gives the lines when `changed`.
    fn keep(
        &mut self,
        task_id: &str,
        lines: Map<String, Value>,
        changed: bool,
    ) -> Option<Map<String, Value>> {
        let position = self.tasks.iter().position(|(known, _)| known == task_id);
        match (lines.is_empty(), position) {
            (true, Some(at)) => {
                self.tasks.remove(at);
            }
            (true, None) => {}
            (false, Some(at)) => self.tasks[at].1 = lines.clone(),
            (false, None) => self.tasks.push((task_id.to_string(), lines.clone())),
        }
        changed.then_some(lines)
    }

    /// The text of the line a terminal shows now.
    #[cfg(test)]
    pub fn text_of(&self, task_id: &str, terminal: &str) -> Option<String> {
        let (_, lines) = self.tasks.iter().find(|(known, _)| known == task_id)?;
        let text = lines.get(terminal)?.get("text")?.as_str()?;
        Some(text.to_string())
    }

    /// Each terminal keeps its own line, so the end of a turn in one does not clear the other.
    pub fn note(
        &mut self,
        task_id: &str,
        terminal: &str,
        hook: &NormalizedHook,
    ) -> Option<Map<String, Value>> {
        let mut lines = self.lines_of(task_id);
        let mut changed = false;
        if let Some(summary) = &hook.summary {
            lines.insert(
                terminal.to_string(),
                json!({ "text": summary, "at": iso_now() }),
            );
            changed = true;
        }
        if matches!(
            hook.signal,
            Signal::TurnEnded | Signal::TurnAsked | Signal::Failed | Signal::Asking
        ) {
            changed = lines.shift_remove(terminal).is_some() || changed;
        }
        self.keep(task_id, lines, changed)
    }

    pub fn forget(&mut self, task_id: &str, terminal: &str) -> Option<Map<String, Value>> {
        let mut lines = self.lines_of(task_id);
        let changed = lines.shift_remove(terminal).is_some();
        self.keep(task_id, lines, changed)
    }

    /// Every line of the task is gone; tells only when there was one.
    pub fn forget_task(&mut self, task_id: &str) -> Option<Map<String, Value>> {
        let had = self.tasks.iter().any(|(known, _)| known == task_id);
        self.keep(task_id, Map::new(), had)
    }

    /// `{ taskId: { terminal: { text, at } } }`.
    pub fn all(&self) -> Map<String, Value> {
        self.tasks
            .iter()
            .map(|(task_id, lines)| (task_id.clone(), Value::Object(lines.clone())))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hook(signal: Signal, name: &str) -> NormalizedHook {
        let mut details = Map::new();
        details.insert("hook".into(), json!(name));
        NormalizedHook {
            signal,
            cwd: None,
            details,
            summary: None,
            tool: None,
            transcript: None,
        }
    }

    fn with_tool(signal: Signal, name: &str, tool: Option<&str>) -> NormalizedHook {
        let mut hook = hook(signal, name);
        hook.tool = tool.map(str::to_string);
        hook
    }

    #[test]
    fn a_tool_that_only_reads_does_not_mark_the_workspace() {
        for tool in ["Read", "Grep", "WebFetch"] {
            let post = with_tool(Signal::Activity, "PostToolUse", Some(tool));
            assert!(!changes_files(&post), "{tool}");
        }
    }

    #[test]
    fn a_tool_that_writes_or_is_unknown_marks_the_workspace() {
        for tool in [Some("Edit"), Some("Bash"), None] {
            let post = with_tool(Signal::Activity, "PostToolUse", tool);
            assert!(changes_files(&post), "{tool:?}");
        }
    }

    #[test]
    fn a_tool_about_to_run_never_marks_the_workspace() {
        let pre = with_tool(Signal::Activity, "PreToolUse", Some("Edit"));
        assert!(!changes_files(&pre));
    }

    #[test]
    fn the_end_of_a_turn_marks_the_workspace_after_a_read() {
        let end = with_tool(Signal::TurnEnded, "Stop", Some("Read"));
        assert!(changes_files(&end));
    }

    #[test]
    fn parallel_tools_decide_from_their_own_hook() {
        // Pre(Edit), Pre(Read), Post(Edit): the last line is "Read", the hook is the Edit.
        let mut activities = Activities::default();
        let mut pre_edit = with_tool(Signal::Activity, "PreToolUse", Some("Edit"));
        pre_edit.summary = Some("Edit src/a.rs".into());
        let mut pre_read = with_tool(Signal::Activity, "PreToolUse", Some("Read"));
        pre_read.summary = Some("Read src/b.rs".into());
        let post_edit = with_tool(Signal::Activity, "PostToolUse", Some("Edit"));
        activities.note("t1", "main", &pre_edit);
        activities.note("t1", "main", &pre_read);
        assert_eq!(
            activities.text_of("t1", "main").as_deref(),
            Some("Read src/b.rs")
        );
        assert!(changes_files(&post_edit));
        let post_read = with_tool(Signal::Activity, "PostToolUse", Some("Read"));
        assert!(!changes_files(&post_read));
    }

    #[test]
    fn the_line_of_a_terminal_is_its_last_text() {
        let mut activities = Activities::default();
        let mut pre = hook(Signal::Activity, "PreToolUse");
        pre.summary = Some("Read src/a.rs".into());
        activities.note("t1", "main", &pre);
        assert_eq!(
            activities.text_of("t1", "main").as_deref(),
            Some("Read src/a.rs")
        );
        assert_eq!(activities.text_of("t1", "other"), None);
    }
}
