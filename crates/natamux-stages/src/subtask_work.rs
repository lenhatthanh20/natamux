//! What Natamux tells about the work of other tasks that it brings into a tree before a stage
//! starts: the `workspace.warning` payloads, and the note for the agent when it could not
//! (docs/design-delegation.md, 6.8).

use natamux_core::js::js_trim;
use natamux_git::merge::{NotMerged, NotMergedCause};
use serde_json::{Map, Value, json};

use crate::data_frame::data_frame;

/// The `kind` of the warning that the work is in the tree.
pub const WORK_MERGED: &str = "work-merged";
/// The `kind` of the warning that the work is not in the tree.
pub const WORK_NOT_MERGED: &str = "work-not-merged";
/// The `cause` of a dependency whose pull request was closed.
pub const CLOSED: &str = "closed";

const MAX_FILES: usize = 20;
const MAX_DETAIL_CHARS: usize = 300;

/// Git's message for a log line.
pub fn cut_detail(detail: &str) -> String {
    js_trim(detail).chars().take(MAX_DETAIL_CHARS).collect()
}

fn work_of(tasks: &[String]) -> String {
    format!("the work of {}", tasks.join(", "))
}

/// The work of `tasks` is in the tree of a subtask that depends on them.
pub fn work_in_tree(stage: &str, tasks: &[String], refs: &[String]) -> Value {
    let message = format!("This tree has {}", work_of(tasks));
    merged(stage, tasks, refs, message)
}

/// The branch of a parent got a merge commit with the work of its subtasks.
pub fn work_merged(stage: &str, tasks: &[String], refs: &[String]) -> Value {
    let refs_text = refs.join(", ");
    let work = work_of(tasks);
    let message = format!("Merged {refs_text} into this branch to bring in {work}");
    merged(stage, tasks, refs, message)
}

fn merged(stage: &str, tasks: &[String], refs: &[String], message: String) -> Value {
    json!({
        "kind": WORK_MERGED, "stage": stage, "tasks": tasks, "refs": refs, "message": message,
    })
}

/// Work that is not in the tree, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MissingWork {
    /// The tasks that did it.
    pub tasks: Vec<String>,
    /// The branches to merge, by hand now: the one that failed, then those not tried.
    pub refs: Vec<String>,
    cause: String,
    files: Vec<String>,
    /// The files with conflicts that `files` leaves out.
    more_files: u64,
    detail: String,
}

impl MissingWork {
    pub fn not_merged(tasks: Vec<String>, refs: Vec<String>, failure: &NotMerged) -> Self {
        let cause = match failure.cause {
            NotMergedCause::Conflict => "conflict",
            NotMergedCause::Dirty => "dirty",
            NotMergedCause::UnfinishedMerge => "unfinished-merge",
            NotMergedCause::Fetch => "fetch",
            NotMergedCause::Git => "git",
        };
        let files = &failure.files;
        Self {
            tasks,
            refs,
            cause: cause.into(),
            files: files.iter().take(MAX_FILES).cloned().collect(),
            more_files: files.len().saturating_sub(MAX_FILES) as u64,
            detail: cut_detail(&failure.detail),
        }
    }

    /// The pull request of `task` was refused, so its work does not come in.
    pub fn closed(task: String) -> Self {
        Self {
            tasks: vec![task],
            refs: Vec::new(),
            cause: CLOSED.into(),
            files: Vec::new(),
            more_files: 0,
            detail: String::new(),
        }
    }

    /// The payload of its warning.
    pub fn warning(&self, stage: &str) -> Value {
        let mut warning = json!({
            "kind": WORK_NOT_MERGED, "stage": stage, "tasks": self.tasks, "refs": self.refs,
            "cause": self.cause, "files": self.files,
        });
        if self.more_files > 0 {
            warning["moreFiles"] = json!(self.more_files);
        }
        if !self.detail.is_empty() {
            warning["detail"] = json!(self.detail);
        }
        warning["message"] = json!(self.message());
        warning
    }

    /// Reads a warning of this file back; None for any other payload.
    pub fn of_warning(payload: &Map<String, Value>) -> Option<Self> {
        let text = |name: &str| payload.get(name).and_then(Value::as_str);
        if text("kind") != Some(WORK_NOT_MERGED) {
            return None;
        }
        let more = payload.get("moreFiles").and_then(Value::as_u64);
        Some(Self {
            tasks: texts(payload, "tasks"),
            refs: texts(payload, "refs"),
            cause: text("cause")?.into(),
            files: texts(payload, "files"),
            more_files: more.unwrap_or(0),
            detail: text("detail").unwrap_or_default().into(),
        })
    }

    fn first_ref(&self) -> &str {
        self.refs.first().map_or("", String::as_str)
    }

    fn files_text(&self) -> String {
        let files = self.files.join(", ");
        match self.more_files {
            0 => files,
            more => format!("{files} and {more} more"),
        }
    }

    fn message(&self) -> String {
        let work = work_of(&self.tasks);
        let (first, detail) = (self.first_ref(), &self.detail);
        let why = match self.cause.as_str() {
            CLOSED => {
                let tasks = self.tasks.join(", ");
                return format!(
                    "The pull request of {tasks} was closed, not merged, so its work is not in \
                     this tree. The agent was told"
                );
            }
            "conflict" => {
                let files = self.files_text();
                format!("{first} has conflicts in {files}. The merge was undone and the agent")
            }
            "dirty" => "this tree has changes that are not committed. The agent".into(),
            "unfinished-merge" => "a merge is not finished in this tree. The agent".into(),
            "fetch" => format!("the fetch of {first} failed ({detail}). The agent"),
            _ => format!("{detail}. The agent"),
        };
        format!("Could not bring in {work}: {why} was told")
    }

    /// The note for the agent, after its stage prompt: a prompt can start with a skill call.
    pub fn note(&self, is_subtask: bool) -> String {
        let (work, first) = (work_of(&self.tasks), self.first_ref());
        let from_git = |text: &str| data_frame("git", text);
        let detail = &self.detail;
        let what = match self.cause.as_str() {
            CLOSED => format!(
                "The pull request of {} was closed, not merged. Do not build on its work and do \
                 not write it again. If your task needs it, ask.",
                self.tasks.join(", ")
            ),
            "conflict" => format!(
                "Natamux tried to merge {first}, met conflicts and undid the merge. Files with \
                 conflicts: {}.\nRun `git merge {first}`, solve the conflicts and commit the \
                 merge. This one commit is allowed also when the stage says not to commit. Do not \
                 rebase and do not force-push.",
                from_git(&self.files_text())
            ),
            "dirty" => format!(
                "Natamux did not merge {first}, because this tree has changes that are not \
                 committed. Commit your own changes if the stage allows it, then run \
                 `git merge {first}`. Else ask."
            ),
            "unfinished-merge" => format!(
                "A merge is not finished in this tree. Look at `git status`. Finish it if it is \
                 the merge of {first}. Else ask."
            ),
            "fetch" => format!(
                "The fetch of {first} failed: {}. Run `git fetch origin`, then \
                 `git merge {first}`.",
                from_git(detail)
            ),
            _ => format!(
                "Git could not merge {first}: {}. Fix the cause, then run `git merge {first}`.",
                from_git(detail)
            ),
        };
        let rest = self.refs.get(1..).unwrap_or_default().join(", ");
        let more = if rest.is_empty() {
            rest
        } else {
            format!("\nThen do the same for {rest}.")
        };
        let abort = match self.cause.as_str() {
            "conflict" => "run `git merge --abort`, ",
            _ => "",
        };
        let to_parent = if is_subtask { " --to parent" } else { "" };
        format!(
            "Before anything else: this branch does not have {work}. {what}{more}\nIf you are not \
             sure how to solve a conflict, do not guess: {abort}ask with \
             `natamux ask{to_parent} \"<question>\"`, and end your turn."
        )
    }
}

fn texts(payload: &Map<String, Value>, name: &str) -> Vec<String> {
    let list = payload.get(name).and_then(Value::as_array);
    let texts = list.into_iter().flatten().filter_map(Value::as_str);
    texts.map(String::from).collect()
}

/// The tasks whose work a warning of this file settles, so that no later stage tries again: it
/// is in the tree, or it was refused.
pub fn settled_tasks(payload: &Map<String, Value>) -> Vec<String> {
    let text = |name: &str| payload.get(name).and_then(Value::as_str);
    let settles = match text("kind") {
        Some(WORK_MERGED) => true,
        Some(WORK_NOT_MERGED) => text("cause") == Some(CLOSED),
        _ => false,
    };
    if settles {
        texts(payload, "tasks")
    } else {
        Vec::new()
    }
}

#[cfg(test)]
#[path = "subtask_work_tests.rs"]
mod tests;
