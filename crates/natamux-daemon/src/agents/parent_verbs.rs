//! What a parent's agent, or the owner, does with a subtask besides its start
//! (docs/design-delegation.md, section 6.7): send it a message, cancel it, send a done one back.
//! Each action is an event in the subtask's log that says who did it.

use std::path::Path;

use natamux_proto::tasks::task::{Task, TaskState};
use natamux_stages::notice_messages::MESSAGED;
use serde_json::{Value, json};

use crate::agents::question_rules::{MAX_ANSWER, QuestionError, checked};
use crate::stages::errors::{StageError, StageResult};
use crate::stages::run::StageRun;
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

/// `POST /tasks/:id/back`: the agent of `parent` sends its done subtask back to the stage `to`. The
/// subtask is open again, so it needs a place among the open ones.
pub fn send_back(
    run: &StageRun,
    id: &str,
    to: &str,
    text: &str,
    parent: &str,
) -> StageResult<Task> {
    let text = checked(text, "text", MAX_ANSWER);
    let text = text.map_err(|error| StageError::Input(error.to_string()))?;
    let tasks = &run.options.tasks;
    let task = tasks.get_task(id)?;
    check_can_go_back(&task)?;
    check_open(&tasks.get_task(parent)?)?;
    tasks.with(|store| store.check_parent(parent).map(drop))?;
    // The stage would wait for the held ones and start later without the text. One that is open
    // again has no new work for it yet.
    let held = tasks.blockers(&task)?.waiting_on;
    let is_open = |id: &String| tasks.get_task(id).is_ok_and(|on| !on.state.is_finished());
    let waiting: Vec<&str> = task
        .depends_on
        .iter()
        .filter(|id| held.contains(id) || is_open(id))
        .map(String::as_str)
        .collect();
    if !waiting.is_empty() {
        let on = waiting.join(", ");
        let message = format!("{id} waits for {on} to be done. Send it back after that");
        return Err(StageError::Action(message));
    }
    run.send_back_done(&task, to, &text, parent)
}

/// New commits after the merge would reach nobody, and without its worktree there is no place to
/// work in.
fn check_can_go_back(task: &Task) -> TaskResult<()> {
    let id = &task.id;
    let status = task.pr_status.as_ref();
    let folder = task.workspace.as_deref();
    let why = if task.state != TaskState::Done {
        format!("{id} is {}, not done", task.state.name())
    } else if status.is_some_and(|status| status.state == "merged") {
        format!("The pull request of {id} is merged. Make a new subtask for the changes")
    } else if !folder.is_some_and(|folder| Path::new(folder).is_dir()) {
        format!("The workspace of {id} is gone. Make a new subtask for the changes")
    } else {
        return Ok(());
    };
    Err(TaskError::Conflict(why))
}

/// The start of an agent by another agent. In a finished task the new one would work on no stage,
/// with no checks, and its end would tell nobody.
pub fn check_can_start(task: &Task) -> TaskResult<()> {
    let id = &task.id;
    if !task.state.is_finished() {
        return Ok(());
    }
    if task.state != TaskState::Done {
        let state = task.state.name();
        let why = format!("{id} is {state}. Make a new subtask for the work");
        return Err(TaskError::Conflict(why));
    }
    check_can_go_back(task)?;
    Err(TaskError::Conflict(format!(
        "{id} is done. Send it back with natamux task back {id} <text> --to <stage>"
    )))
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
