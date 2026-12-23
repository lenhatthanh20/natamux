//! The other end of the setup script: a repository can hold a script that stops what a workspace
//! left running (a local site, containers). It runs in the worktree right before the removal,
//! after the terminals ended, so the daemon runs it and its output goes to the task's log. The first
//! failure keeps the workspace, so a person can look; the next try removes it whatever the script
//! does.

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use natamux_core::privacy::redact::redact_text;
use natamux_git::commit_drafter::DAEMON_VARIABLES;
use natamux_git::process::capture_tree;
use natamux_proto::events::task_event::TaskEvent;
use natamux_proto::tasks::ports::port_range;
use natamux_proto::tasks::task::Task;
use natamux_stages::checks::{OUTPUT_TAIL_CHARS, tail_chars};
use serde_json::{Value, json};

use crate::terminals::isolation::Isolation;
use crate::workspaces::errors::{WorkspaceError, WorkspaceResult};
use crate::workspaces::service::WorkspaceService;
use crate::workspaces::setup_script::{
    CLEANUP_SCRIPT, CLEANUP_SCRIPT_WINDOWS, WORKSPACE_WARNING_EVENT, regular_file,
};

/// The task event of a script that ended well, with the end of its output.
pub const CLEANED_EVENT: &str = "workspace.cleaned";
pub const CLEANUP_SKIPPED: &str = "Cleanup script skipped: repo commands are not approved";
/// The `kind` of the warning of a failed script. The next removal looks for it in the task's log,
/// so a restart of the daemon does not start the count again.
const CLEANUP_FAILED: &str = "cleanup-failed";
const LIMIT: Duration = Duration::from_secs(2 * 60);
const MAX_OUTPUT: usize = 10 * 1024 * 1024;
/// How many lines of the output the refusal shows. The log has more.
const SHOWN_LINES: usize = 5;

/// The command that runs the cleanup script of a worktree, or None when it has none.
fn cleanup_command(worktree: &Path, task_id: &str) -> Option<Command> {
    let (program, script) = if cfg!(windows) {
        ("powershell.exe", CLEANUP_SCRIPT_WINDOWS)
    } else {
        ("sh", CLEANUP_SCRIPT)
    };
    if !regular_file(&worktree.join(script)) {
        return None;
    }
    let mut command = Command::new(program);
    if cfg!(windows) {
        command.args(["-NoProfile", "-NonInteractive"]);
        command.args(["-ExecutionPolicy", "Bypass", "-File"]);
    }
    command.arg(format!("./{script}")).current_dir(worktree);
    // With the daemon's own values, `natamux` in the script would act with the user's rights.
    for name in DAEMON_VARIABLES {
        command.env_remove(name);
    }
    let port = port_range(task_id).0.to_string();
    command
        .env("NATAMUX_TASK_ID", task_id)
        .env("NATAMUX_PORT", &port)
        .env("PORT", port);
    Some(command)
}

struct Ran {
    /// The end of what it printed.
    output: String,
    /// What went wrong, to follow "The cleanup script".
    failure: Option<String>,
}

fn run_script(
    mut command: Command,
    worktree: &Path,
    isolation: Option<&Isolation>,
    limit: Duration,
) -> Ran {
    natamux_core::login_path::apply(&mut command);
    natamux_core::child_env::scrub_command(&mut command);
    if let Some(isolation) = isolation
        && let Err(error) = isolation.isolate_command(&mut command, worktree, None)
    {
        return Ran {
            output: String::new(),
            failure: Some(format!("did not start: {error}")),
        };
    }
    let ran = capture_tree(command, limit, MAX_OUTPUT);
    let failure = if ran.timed_out {
        Some(format!("was stopped after {} s", limit.as_secs()))
    } else if ran.overflow {
        Some("was stopped: it printed too much".to_string())
    } else {
        match ran.code {
            Some(0) => None,
            Some(code) => Some(format!("failed with exit code {code}")),
            None => Some("did not start, or was killed".to_string()),
        }
    };
    let output = format!("{}{}", ran.stdout, ran.stderr);
    Ran {
        output: redact_text(&tail_chars(output.trim_end(), OUTPUT_TAIL_CHARS)),
        failure,
    }
}

/// `text` with the output on the lines after it, when there is some.
fn with_output(text: &str, output: &str) -> String {
    if output.is_empty() {
        text.to_string()
    } else {
        format!("{text}\n{output}")
    }
}

fn is_failure(event: &TaskEvent) -> bool {
    event.payload.get("kind").and_then(Value::as_str) == Some(CLEANUP_FAILED)
}

fn last_lines(text: &str, count: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(count)..].join("\n")
}

impl WorkspaceService {
    /// Runs the cleanup script of the task's worktree, when it has one and the project is
    /// approved. Refuses the removal only the first time the script fails in this workspace.
    pub(crate) fn run_cleanup(&self, task: &Task, worktree: &Path) -> WorkspaceResult<()> {
        let id = task.id.as_str();
        let Some(command) = cleanup_command(worktree, id) else {
            return Ok(());
        };
        if !self.repos.is_trusted_in(task.repo.as_deref(), worktree) {
            let skipped = json!({ "message": CLEANUP_SKIPPED });
            self.note_cleanup(id, WORKSPACE_WARNING_EVENT, skipped);
            return Ok(());
        }
        // The terminals ended, and the script may take minutes: a task that still counted as
        // running would be reported as one that lost its agent.
        self.tasks.stop_agents(id)?;
        let failed_before = self.cleanup_failed_before(id);
        let ran = run_script(command, worktree, self.isolation.as_deref(), LIMIT);
        let Some(failure) = ran.failure else {
            self.note_cleanup(id, CLEANED_EVENT, json!({ "message": ran.output }));
            return Ok(());
        };
        let failed = format!("The cleanup script of {id} {failure}.");
        // Without the output: a support bundle holds the daemon's log.
        (self.log)(&failed);
        let message = with_output(&format!("The cleanup script {failure}"), &ran.output);
        let warning = json!({ "kind": CLEANUP_FAILED, "message": message });
        self.note_cleanup(id, WORKSPACE_WARNING_EVENT, warning);
        if failed_before {
            return Ok(());
        }
        let refused = format!(
            "{failed} The workspace stays for now: the next try removes it even if the script \
             fails again."
        );
        let shown = last_lines(&ran.output, SHOWN_LINES);
        Err(WorkspaceError::Conflict(with_output(&refused, &shown)))
    }

    /// Whether the script failed before in the workspace the task has now.
    fn cleanup_failed_before(&self, task_id: &str) -> bool {
        let events = self.tasks.list_events(task_id).unwrap_or_default();
        events
            .iter()
            .rev()
            .map(|stored| &stored.event)
            .take_while(|event| event.kind != "workspace.created")
            .any(is_failure)
    }

    /// A line in the task's log. It keeps the time of the last change, which the removal of old
    /// workspaces counts from.
    fn note_cleanup(&self, task_id: &str, kind: &str, payload: Value) {
        let noted = self.tasks.record_note(task_id, kind, payload, "system");
        if let Err(error) = noted {
            (self.log)(&format!(
                "The cleanup script of {task_id} is not logged: {error}"
            ));
        }
    }
}

#[cfg(test)]
#[path = "cleanup_script_tests.rs"]
mod tests;
