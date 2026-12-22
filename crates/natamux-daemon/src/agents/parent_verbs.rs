//! What a parent's agent, or the owner, does with an open subtask besides its start
//! (docs/design-delegation.md, section 6.7): send it a message, cancel it. Each action is an event
//! in the subtask's log that says who did it.

use natamux_proto::tasks::task::Task;
use natamux_stages::notice_messages::MESSAGED;
use serde_json::{Value, json};

use crate::agents::question_rules::{MAX_ANSWER, QuestionError, checked};
use crate::tasks::errors::{TaskError, TaskResult};
use crate::tasks::service::TaskService;

/// The source of an action. A parent's is the daemon's, never `agent`: in the subtask's log that is
/// its own agent, and reads as a sign of life of it.
fn source_of(parent: Option<&str>) -> &'static str {
    if parent.is_some() { "system" } else { "human" }
}

/// `by` and `from` of an action. `parent`: the parent whose agent acts; None: the owner.
fn signed(mut payload: Value, parent: Option<&str>) -> Value {
    match parent {
        Some(parent) => {
            payload["by"] = json!("parent");
            payload["from"] = json!(parent);
        }
        None => payload["by"] = json!("owner"),
    }
    payload
}

fn check_open_subtask(tasks: &TaskService, id: &str) -> TaskResult<()> {
    let task = tasks.get_task(id)?;
    if task.parent_id.is_none() {
        return Err(TaskError::Conflict(format!("{id} is not a subtask")));
    }
    check_open(&task)
}

fn check_open(task: &Task) -> TaskResult<()> {
    if task.state.is_finished() {
        let (id, state) = (&task.id, task.state.name());
        return Err(TaskError::Conflict(format!("{id} is already {state}")));
    }
    Ok(())
}

/// `POST /tasks/:id/tell`: the typing queue types the message at the subtask's next idle.
pub fn tell(
    tasks: &TaskService,
    id: &str,
    text: &str,
    parent: Option<&str>,
) -> Result<(), QuestionError> {
    let text = checked(text, "text", MAX_ANSWER)?;
    check_open_subtask(tasks, id)?;
    let payload = signed(json!({ "text": text }), parent);
    tasks.record_note(id, MESSAGED, payload, source_of(parent))?;
    Ok(())
}

/// The prompt of a start, when an agent works in the task already: the typing queue types it as a
/// message at the next idle of the agent in `terminal`. `by`: the task whose agent acts; None: the
/// owner.
pub fn queue_prompt(
    tasks: &TaskService,
    id: &str,
    terminal: &str,
    text: &str,
    by: Option<&str>,
) -> TaskResult<()> {
    check_open(&tasks.get_task(id)?)?;
    let message = json!({ "text": text.trim(), "terminal": terminal });
    let mut payload = signed(message, by);
    if by == Some(id) {
        payload["by"] = json!("agent");
    }
    tasks.record_note(id, MESSAGED, payload, source_of(by))?;
    Ok(())
}

/// `POST /tasks/:id/cancel`. An agent may send `task.cancelled` for its own task: its source tells
/// the two apart in the notice to the parent.
pub fn cancel(tasks: &TaskService, id: &str, parent: Option<&str>) -> TaskResult<Task> {
    check_open_subtask(tasks, id)?;
    let input = json!({
        "source": source_of(parent),
        "type": "task.cancelled",
        "payload": signed(json!({}), parent),
    });
    let applied = tasks.apply_event(id, Some(&input))?;
    if !applied.accepted {
        return Err(TaskError::Conflict(format!("{id} could not be cancelled")));
    }
    Ok(applied.task)
}

/// Logs that the parent's agent started the agent of the subtask, for the first time or again.
/// `agent`: the one it named, if any.
pub fn note_start(tasks: &TaskService, id: &str, agent: Option<&str>, parent: &str) {
    let by = Some(parent);
    let named = agent.map_or(json!({}), |agent| json!({ "agent": agent }));
    let payload = signed(named, by);
    if let Err(error) = tasks.record_note(id, "subtask.started", payload, source_of(by)) {
        eprintln!("The start of {id} by {parent} is not logged: {error}");
    }
}
