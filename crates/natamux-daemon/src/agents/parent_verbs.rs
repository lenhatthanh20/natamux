//! What a parent's agent, or the owner, does with an open subtask besides its start
//! (docs/design-delegation.md, section 6.7): send it a message, cancel it. Each action is an event
//! in the subtask's log that says who did it.

use natamux_proto::tasks::task::Task;
use natamux_stages::notice_messages::MESSAGED;
use serde_json::{Value, json};

use crate::agents::question_rules::{MAX_ANSWER, QuestionError, checked};
use crate::tasks::errors::{TaskError, TaskResult};
use crate::tasks::service::TaskService;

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
    if task.state.is_finished() {
        let state = task.state.name();
        return Err(TaskError::Conflict(format!("{id} is already {state}")));
    }
    Ok(())
}

/// `POST /tasks/:id/tell`: the typing queue types the message at the subtask's next idle. A note,
/// so it does not look like a sign of life of the subtask.
pub fn tell(
    tasks: &TaskService,
    id: &str,
    text: &str,
    parent: Option<&str>,
) -> Result<(), QuestionError> {
    let text = checked(text, "text", MAX_ANSWER)?;
    check_open_subtask(tasks, id)?;
    let source = if parent.is_some() { "agent" } else { "human" };
    let payload = signed(json!({ "text": text }), parent);
    tasks.record_note(id, MESSAGED, payload, source)?;
    Ok(())
}

/// `POST /tasks/:id/cancel`. The source of a parent's cancel is the daemon: an agent may send
/// `task.cancelled` for its own task, and the notice to its parent must tell the two apart.
pub fn cancel(tasks: &TaskService, id: &str, parent: Option<&str>) -> TaskResult<Task> {
    check_open_subtask(tasks, id)?;
    let input = json!({
        "source": if parent.is_some() { "system" } else { "human" },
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
pub fn note_start(tasks: &TaskService, id: &str, agent: &str, parent: &str) {
    let payload = signed(json!({ "agent": agent }), Some(parent));
    if let Err(error) = tasks.record_note(id, "subtask.started", payload, "agent") {
        eprintln!("The start of {id} by {parent} is not logged: {error}");
    }
}
