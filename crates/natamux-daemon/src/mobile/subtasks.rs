//! The subtasks of the phone's first page, with the questions that wait for their parent.

use std::collections::{HashMap, HashSet};

use natamux_core::tasks::dependencies::{waited_name, waits_sentence, waits_text};
use natamux_proto::events::task_event::{StoredEvent, latest_question};
use natamux_proto::tasks::open_question::OpenQuestion;
use natamux_proto::tasks::task::{Task, TaskState};
use natamux_stages::subtasks_section::pr_name;
use serde_json::{Value, json};

use crate::tasks::service::TaskService;

/// The longest second line of a subtask: the page shows one line of it.
const MAX_NOTE: usize = 200;

/// The events read from the end of the log for the cause of a failure. The phone asks every few
/// seconds, and little is logged after the failure of a task that is still failed.
/// Known limit: a stage that goes on beside the failed one can log more, and then no cause shows.
const LAST_EVENTS: usize = 100;

/// The fields of a subtask the phone shows.
pub(super) struct Sub {
    id: String,
    parent: String,
    title: String,
    state: TaskState,
    stage: String,
    pr: Option<String>,
    summary: Option<String>,
    held_by: Vec<String>,
    /// That it waits for a free agent slot, when it does.
    slot_wait: Option<String>,
    questions: Vec<OpenQuestion>,
}

pub(super) fn sub_of(task: &Task) -> Option<Sub> {
    let state = task.pr_status.as_ref().map(|status| status.state.as_str());
    Some(Sub {
        id: task.id.clone(),
        parent: task.parent_id.clone()?,
        title: task.title.clone(),
        state: task.state,
        stage: task.stage.clone(),
        pr: task
            .pr
            .is_some()
            .then(|| format!("{} {}", pr_name(task), state.unwrap_or("open"))),
        summary: task.summary.as_deref().and_then(first_line),
        held_by: task.held_by().cloned().collect(),
        slot_wait: waits_text(task, &[]),
        questions: task.open_questions().to_vec(),
    })
}

fn first_line(text: &str) -> Option<String> {
    let line = text.lines().map(str::trim).find(|line| !line.is_empty())?;
    Some(line.chars().take(MAX_NOTE).collect())
}

/// The cause of the last failure of `stages`. An older one is no answer when the last has none.
fn failure_of(events: &[StoredEvent], stages: &[&str]) -> Option<String> {
    let last = events.iter().rev().find(|stored| {
        let kind = stored.event.kind.as_str();
        stored.accepted
            && stored.event.is_about(stages)
            && matches!(kind, "agent.failed" | "stage.failed")
    })?;
    last.event.failure_reason().and_then(first_line)
}

/// Why a failed task failed, on one line.
pub(super) fn failure_note(tasks: &TaskService, id: &str) -> Option<String> {
    let task = tasks.get_shared(id).ok()?;
    let events = tasks.last_events(id).ok()?.read(LAST_EVENTS).ok()?;
    failure_of(&events, &task.lanes_in_its_state())
}

/// What a subtask that waits for an answer asks, on one line.
fn question_note(tasks: &TaskService, id: &str) -> Option<String> {
    let task = tasks.get_shared(id).ok()?;
    let events = tasks.list_events(id).ok()?;
    let question = latest_question(&events, &task.lanes_in_its_state())?;
    first_line(&question)
}

/// What the second line says after the stage: why it failed, what it asks or waits for, or what
/// its agent did.
fn note(tasks: &TaskService, sub: &Sub) -> Option<String> {
    let why = match sub.state {
        TaskState::Failed => failure_note(tasks, &sub.id),
        TaskState::NeedsInput => question_note(tasks, &sub.id),
        TaskState::Ready | TaskState::Draft => {
            let waits: Vec<String> = sub
                .held_by
                .iter()
                .filter_map(|id| waited_name(id, tasks.get_task(id).ok()?.state))
                .collect();
            waits_sentence(&waits).or_else(|| sub.slot_wait.clone())
        }
        _ => None,
    };
    why.or_else(|| sub.summary.clone())
}

fn sub_json(tasks: &TaskService, sub: &Sub) -> Value {
    json!({
        "id": sub.id,
        "title": sub.title,
        "state": sub.state.name(),
        "stage": sub.stage,
        "pr": sub.pr,
        "note": note(tasks, sub),
    })
}

/// Adds the subtasks to each listed parent, oldest first, and every open question to a parent,
/// oldest first: also one whose parent is not listed.
pub(super) fn add_subtasks(tasks: &TaskService, body: &mut Value, mut subs: Vec<Sub>) {
    subs.sort_by(|a, b| a.id.len().cmp(&b.id.len()).then_with(|| a.id.cmp(&b.id)));
    let mut questions: Vec<(&Sub, &OpenQuestion)> = subs
        .iter()
        .flat_map(|sub| sub.questions.iter().map(move |question| (sub, question)))
        .collect();
    questions.sort_by(|a, b| a.1.at.cmp(&b.1.at));
    let questions: Vec<Value> = questions
        .into_iter()
        .map(|(sub, question)| {
            json!({
                "id": question.id,
                "task": sub.id,
                "parent": sub.parent,
                "title": sub.title,
                "stage": sub.stage,
                "text": question.message,
                "at": question.at,
            })
        })
        .collect();
    let rows = body["tasks"].as_array_mut();
    let mut rows: HashMap<String, &mut Value> = rows
        .into_iter()
        .flatten()
        .filter_map(|row| Some((row["id"].as_str()?.to_string(), row)))
        .collect();
    let parents: HashSet<&str> = subs.iter().map(|sub| sub.parent.as_str()).collect();
    for parent in parents {
        if let Some(row) = rows.get_mut(parent) {
            let own = subs.iter().filter(|sub| sub.parent == parent);
            row["subtasks"] = own.map(|sub| sub_json(tasks, sub)).collect();
        }
    }
    body["questions"] = Value::Array(questions);
}

#[cfg(test)]
#[path = "subtasks_tests.rs"]
mod tests;
