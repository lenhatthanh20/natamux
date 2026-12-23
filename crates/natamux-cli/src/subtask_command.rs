//! `natamux task tell`, `natamux task cancel` and `natamux task back` (design-delegation 6.7): what
//! a parent's agent does with a subtask, and the owner with an open one.

use natamux_client::Method;
use natamux_proto::terminals::query::encode;
use serde_json::{Value, json};

use crate::command::{Command, Line, UsageError, no_extra_arguments, task_id, usage};
use crate::daemon::{DaemonClient, Transport};
use crate::execute::{Ctx, output};
use crate::next_steps::{BACK_NEXT, QUEUED_NEXT, queued_next};

const NO_PARENT: &str = "Name the parent with --parent T-42, or set NATAMUX_TASK_ID.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SubtaskCommand {
    Tell {
        to: Receivers,
        text: String,
        json: bool,
    },
    Cancel {
        id: String,
        json: bool,
    },
    Back {
        id: String,
        /// The stage to go back to.
        to: String,
        text: String,
        json: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Receivers {
    One(String),
    /// `--all`: the open subtasks of `parent`. None: of the task of this terminal.
    AllOf {
        parent: Option<String>,
    },
}

pub(crate) fn tell_command(line: &Line) -> Result<Command, UsageError> {
    let (to, words) = if line.values.flag("all") {
        let parent = line.values.text("parent");
        let parent = parent.map(|id| task_id(Some(id))).transpose()?;
        (Receivers::AllOf { parent }, line.rest)
    } else {
        (Receivers::One(task_id(line.first())?), line.after_first)
    };
    let text = words.join(" ").trim().to_string();
    if text.is_empty() {
        return usage("A message is required: natamux task tell T-0512 '<text>'");
    }
    Ok(Command::Subtask(SubtaskCommand::Tell {
        to,
        text,
        json: line.json,
    }))
}

pub(crate) fn cancel_command(line: &Line) -> Result<Command, UsageError> {
    no_extra_arguments(line.after_first)?;
    Ok(Command::Subtask(SubtaskCommand::Cancel {
        id: task_id(line.first())?,
        json: line.json,
    }))
}

pub(crate) fn back_command(line: &Line) -> Result<Command, UsageError> {
    let id = task_id(line.first())?;
    let text = line.after_first.join(" ").trim().to_string();
    let Some(to) = line.text("to").filter(|_| !text.is_empty()) else {
        return usage(
            "Say what to change, and the stage: \
             natamux task back T-0512 '<what to change>' --to implement",
        );
    };
    Ok(Command::Subtask(SubtaskCommand::Back {
        id,
        to,
        text,
        json: line.json,
    }))
}

pub(crate) async fn run<T: Transport>(
    command: &SubtaskCommand,
    cx: &mut Ctx<'_, T>,
) -> Result<(), String> {
    match command {
        SubtaskCommand::Tell { to, text, json } => {
            let ids = match to {
                Receivers::One(id) => vec![id.clone()],
                Receivers::AllOf { parent } => {
                    let here = cx.env.trimmed("NATAMUX_TASK_ID");
                    let parent = parent.as_deref().or(here).ok_or(NO_PARENT)?;
                    open_subtasks(parent, cx.client).await?
                }
            };
            tell(&ids, text, cx.client).await?;
            let sent = json!({ "queued": ids, "next": QUEUED_NEXT });
            let next = queued_next(&ids.join(", "));
            output(cx.io, *json, &sent, || format!("{next}\n"));
        }
        SubtaskCommand::Cancel { id, json } => {
            let path = format!("/tasks/{}/cancel", encode(id));
            let none = json!({});
            let body = cx.client.call(Method::POST, &path, Some(&none)).await?;
            let body = body.unwrap_or_default();
            // Sent when open tasks depend on the cancelled one.
            let next = body.get("next").and_then(Value::as_str);
            let mut task = body.get("task").cloned();
            if let (Some(next), Some(Value::Object(task))) = (next, task.as_mut()) {
                task.insert("next".into(), next.into());
            }
            output(cx.io, *json, &task, || match next {
                Some(next) => format!("Cancelled {id}.\n{next}\n"),
                None => format!("Cancelled {id}.\n"),
            });
        }
        SubtaskCommand::Back { id, to, text, json } => {
            let path = format!("/tasks/{}/back", encode(id));
            let body = json!({ "to": to, "text": text });
            cx.client.call(Method::POST, &path, Some(&body)).await?;
            let sent = json!({ "sentBack": id, "to": to, "next": BACK_NEXT });
            let next = format!("Sent {id} back to {to}. {BACK_NEXT}");
            output(cx.io, *json, &sent, || format!("{next}\n"));
        }
    }
    Ok(())
}

async fn open_subtasks<T: Transport>(
    parent: &str,
    client: &DaemonClient<T>,
) -> Result<Vec<String>, String> {
    let mut subtasks = client.list_subtasks(parent, None).await?;
    subtasks.retain(|task| !task.state.is_finished());
    if subtasks.is_empty() {
        return Err(format!(
            "{parent} has no open subtask, so nothing was sent."
        ));
    }
    Ok(subtasks.into_iter().map(|task| task.id).collect())
}

/// Stops at the first refusal and says who has the message already, so it is not sent twice.
async fn tell<T: Transport>(
    ids: &[String],
    text: &str,
    client: &DaemonClient<T>,
) -> Result<(), String> {
    for (at, id) in ids.iter().enumerate() {
        let path = format!("/tasks/{}/tell", encode(id));
        let sent = client
            .call(Method::POST, &path, Some(&json!({ "text": text })))
            .await;
        if let Err(reason) = sent {
            let before = ids[..at].join(", ");
            return Err(if before.is_empty() {
                reason
            } else {
                format!("{id}: {reason}. Already queued for {before}.")
            });
        }
    }
    Ok(())
}
