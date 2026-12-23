//! What the app says of the subtasks of a task and of the questions they ask their parent.

use std::borrow::Borrow;
use std::collections::BTreeMap;

use natamux_core::tasks::dependencies::waits_text;
use natamux_proto::events::task_event::StoredEvent;
use natamux_proto::tasks::open_question::OpenQuestion;
use natamux_proto::tasks::task::{Task, TaskState};

use super::table_rules::pull_request_number;
use super::task_rules::stage_label;
use super::task_time::{AgeStyle, format_age};
use crate::sidebar::card_rules::waiting_of;

/// The subtasks of a task, oldest first.
pub fn subtasks_of<'a, T: Borrow<Task>>(parent: &str, tasks: &'a [T]) -> Vec<&'a Task> {
    let mut found: Vec<&Task> = tasks
        .iter()
        .map(<T as Borrow<Task>>::borrow)
        .filter(|task| task.parent_id.as_deref() == Some(parent))
        .collect();
    found.sort_by(|a, b| a.id.len().cmp(&b.id.len()).then_with(|| a.id.cmp(&b.id)));
    found
}

/// What the Cancel confirm of a parent says: a cancel does not stop its subtasks. None when it
/// has no open one.
pub fn keeps_working_text<T: Borrow<Task>>(parent: &str, tasks: &[T]) -> Option<String> {
    let open: Vec<&str> = subtasks_of(parent, tasks)
        .into_iter()
        .filter(|task| !task.state.is_finished())
        .map(|task| task.id.as_str())
        .collect();
    match open.as_slice() {
        [] => None,
        [one] => Some(format!("Its subtask {one} keeps working.")),
        [rest @ .., last] => Some(format!(
            "Its subtasks {} and {last} keep working.",
            rest.join(", ")
        )),
    }
}

/// The open questions the Details of a task show: its own to its parent, and those of its
/// subtasks to it.
pub fn questions_about<'a, T: Borrow<Task>>(
    task: &'a Task,
    tasks: &'a [T],
) -> Vec<&'a OpenQuestion> {
    let subtasks = subtasks_of(&task.id, tasks).into_iter();
    subtasks
        .chain([task])
        .flat_map(Task::open_questions)
        .collect()
}

/// The open question of the subtasks of `parent` that waits longest.
pub fn oldest_question<T: Borrow<Task>>(parent: &str, tasks: &[T]) -> Option<String> {
    let subtasks = subtasks_of(parent, tasks).into_iter();
    subtasks
        .flat_map(Task::open_questions)
        .min_by(|a, b| a.at.cmp(&b.at))
        .map(|question| question.id.clone())
}

/// How many open questions the subtasks of each parent have.
pub fn question_counts<T: Borrow<Task>>(tasks: &[T]) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for task in tasks {
        let task: &Task = task.borrow();
        let open = task.open_questions().len();
        if let Some(parent) = task.parent_id.as_ref().filter(|_| open > 0) {
            *counts.entry(parent.clone()).or_insert(0) += open;
        }
    }
    counts
}

/// "1 question", on the card of the parent.
pub fn ask_count(count: usize) -> String {
    match count {
        1 => "1 question".into(),
        _ => format!("{count} questions"),
    }
}

/// "Asks the parent · 12m".
pub fn asks_text(at: &str, now_ms: i64) -> String {
    let age = format_age(at, now_ms, AgeStyle::Short, 0);
    format!("Asks the parent · {age}")
}

/// Under the answer box: who hears of the answer besides the subtask.
pub fn told_text(parent: &str) -> String {
    format!("{parent} is told that you answered.")
}

/// Another answer came first.
pub fn late_answer(by: &str, parent: &str) -> String {
    let who = match by {
        "parent" => format!("{parent} answered"),
        "terminal" => "It was answered in the terminal".into(),
        _ => "You answered already".into(),
    };
    format!("Too late, nothing was sent. {who}.")
}

/// The second line of a subtask: its stage, its pull request (text and link), and its result or
/// what holds it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SubtaskLine {
    pub stage: Option<String>,
    pub pull_request: Option<(String, String)>,
    pub note: Option<String>,
}

fn first_line(text: &str) -> Option<String> {
    let mut lines = text.lines().map(str::trim);
    lines.find(|line| !line.is_empty()).map(str::to_owned)
}

/// `waiting`: the tasks it waits for. `events`: its log, read for a task that needs the user.
pub fn subtask_line(
    task: &Task,
    waiting: &[String],
    events: Option<&[StoredEvent]>,
) -> SubtaskLine {
    let why = match task.state {
        TaskState::Failed | TaskState::NeedsInput | TaskState::Blocked => {
            waiting_of(task, events).and_then(|waiting| first_line(&waiting.text))
        }
        TaskState::Ready | TaskState::Draft => waits_text(task, waiting),
        _ => None,
    };
    let state = task.pull_request_status().map(|status| status.state);
    let pull_request = task.pr.as_ref().map(|url| {
        let number = pull_request_number(url);
        let name = if number.starts_with('#') {
            format!("PR {number}")
        } else {
            number
        };
        let state = state.as_deref().unwrap_or("open");
        (format!("{name} {state}"), url.clone())
    });
    SubtaskLine {
        stage: stage_label(task),
        pull_request,
        note: why.or_else(|| task.summary.as_deref().and_then(first_line)),
    }
}

#[cfg(test)]
#[path = "subtask_rules_tests.rs"]
mod tests;
