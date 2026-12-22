//! The subtasks of a task as `task list --parent` and `task show` print them: what a parent's
//! agent needs to know again after it lost its notices. Read only.

use natamux_proto::tasks::task::{Task, TaskState};
use serde_json::{Value, json};

use crate::daemon::{DaemonClient, Transport};
use crate::execute::{Ctx, output};
use crate::format::{format_task, table};

/// The longest summary in the table, in characters.
const SUMMARY_CHARS: usize = 80;

/// A subtask and the ids of its questions to the parent that have no answer.
struct Subtask {
    task: Task,
    questions: Vec<String>,
}

/// Reads the event log of each open subtask only: a finished one waits for no answer.
async fn subtasks_of<T: Transport>(
    parent_id: &str,
    state: Option<&str>,
    client: &DaemonClient<T>,
) -> Result<Vec<Subtask>, String> {
    let mut subtasks = Vec::new();
    for task in client.list_tasks(state).await? {
        if task.parent_id.as_deref() != Some(parent_id) {
            continue;
        }
        let ended = matches!(task.state, TaskState::Done | TaskState::Cancelled);
        let questions = if ended {
            Vec::new()
        } else {
            open_questions(&task.id, client).await?
        };
        subtasks.push(Subtask { task, questions });
    }
    Ok(subtasks)
}

async fn open_questions<T: Transport>(
    task_id: &str,
    client: &DaemonClient<T>,
) -> Result<Vec<String>, String> {
    let events = client.list_events(task_id).await?;
    let ids = |kind: &str| -> Vec<String> {
        events
            .iter()
            .filter(|stored| stored.event.kind == kind)
            .filter_map(|stored| stored.event.payload.get("id")?.as_str())
            .map(String::from)
            .collect()
    };
    let answered = ids("question.answered");
    let mut open = ids("question.asked");
    open.retain(|id| !answered.contains(id));
    Ok(open)
}

/// One line, cut to `SUMMARY_CHARS` characters, the last one an ellipsis.
fn short(summary: &str) -> String {
    let line = summary.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= SUMMARY_CHARS {
        return line;
    }
    let mut kept: String = line.chars().take(SUMMARY_CHARS - 1).collect();
    kept.push('…');
    kept
}

fn format_subtasks(subtasks: &[Subtask]) -> String {
    let rows: Vec<Vec<String>> = subtasks
        .iter()
        .map(|subtask| {
            let task = &subtask.task;
            let asks = if subtask.questions.is_empty() {
                "-".into()
            } else {
                subtask.questions.join(", ")
            };
            vec![
                task.id.clone(),
                task.state.name().to_string(),
                task.stage.clone(),
                asks,
                task.summary.as_deref().map_or("-".into(), short),
            ]
        })
        .collect();
    table(&["ID", "STATE", "STAGE", "ASKS", "SUMMARY"], &rows)
}

/// `task list --parent <id>`. JSON gives the tasks with their `openQuestions`.
pub(crate) async fn list_subtasks<T: Transport>(
    parent_id: &str,
    state: Option<&str>,
    json: bool,
    cx: &mut Ctx<'_, T>,
) -> Result<(), String> {
    let subtasks = subtasks_of(parent_id, state, cx.client).await?;
    let mut data = Vec::new();
    for subtask in &subtasks {
        let mut value = serde_json::to_value(&subtask.task).map_err(|error| error.to_string())?;
        value["openQuestions"] = json!(subtask.questions);
        data.push(value);
    }
    output(cx.io, json, &Value::Array(data), || {
        if subtasks.is_empty() {
            "No subtasks.\n".into()
        } else {
            format!("{}\n", format_subtasks(&subtasks))
        }
    });
    Ok(())
}

/// `task show`: the task, and its subtasks when it has any. A subtask has none of its own.
pub(crate) async fn show_task<T: Transport>(
    id: &str,
    json: bool,
    cx: &mut Ctx<'_, T>,
) -> Result<(), String> {
    let task = cx.client.get_task(id).await?;
    let mut text = format!("{}\n", format_task(&task));
    if !json && task.parent_id.is_none() {
        match subtasks_of(&task.id, None, cx.client).await {
            Ok(subtasks) if subtasks.is_empty() => {}
            Ok(subtasks) => {
                let block = format_subtasks(&subtasks);
                text.push_str(&format!("\nSubtasks:\n{block}\n"));
            }
            // An agent in Strict mode may read its task without the `tasks.list` grant.
            Err(error) => {
                let line = format!("The subtasks were not read: {error}\n");
                cx.io.stderr(&line);
            }
        }
    }
    output(cx.io, json, &task, || text);
    Ok(())
}
