//! `natamux ask` and `natamux reply` (design-delegation 5.1, 5.4): a question for the owner, a
//! question for the parent task, and the answer to one.

use natamux_client::Method;
use natamux_proto::events::notice_reason::{is_only_recorded, reason_text};
use natamux_proto::tasks::question::subtask_of;
use natamux_proto::terminals::query::encode;
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::command::{Command, Line, UsageError, usage};
use crate::daemon::{DaemonClient, SendEventRequest, Transport};
use crate::format::format_event_result;
use crate::next_steps::{PASSED_ON_NEXT, REPLY_NEXT};

pub const ESCALATE_ALONE: &str = "--escalate needs --to parent; natamux ask already asks the owner";

pub(crate) fn ask_command(line: &Line) -> Result<Command, UsageError> {
    let question = line.words.join(" ").trim().to_string();
    if question.is_empty() {
        return usage("A question is required: natamux ask \"Which database should I use?\"");
    }
    let to_parent = match line.values.text("to") {
        None => false,
        Some("parent") => true,
        Some(other) => return usage(format!("--to takes only parent, not \"{other}\"")),
    };
    let escalate = line.values.flag("escalate");
    if escalate && !to_parent {
        return usage(ESCALATE_ALONE);
    }
    Ok(Command::AgentAsk {
        id: line.task_option()?,
        question,
        stage: line.text("stage"),
        to_parent,
        escalate,
        json: line.json,
    })
}

pub(crate) fn reply_command(line: &Line) -> Result<Command, UsageError> {
    let Some((question, words)) = line.words.split_first() else {
        return usage("A question id is required: natamux reply T-0512/q3 '<answer>'");
    };
    if subtask_of(question).is_none() {
        return usage(format!(
            "\"{question}\" is not a question id. A question id looks like T-0512/q3"
        ));
    }
    let answer = words.join(" ").trim().to_string();
    let to_owner = line.values.flag("to-owner");
    if to_owner && !answer.is_empty() {
        return usage("--to-owner passes the question on, so it takes no answer");
    }
    if !to_owner && answer.is_empty() {
        return usage(format!(
            "An answer is required: natamux reply {question} '<the answer>', or --to-owner when \
             only the owner can decide"
        ));
    }
    Ok(Command::Reply {
        question: question.clone(),
        answer: (!to_owner).then_some(answer),
        json: line.json,
    })
}

/// A question of the agent in a task's terminal.
pub struct Ask<'a> {
    pub id: &'a str,
    pub question: &'a str,
    pub stage: Option<&'a str>,
    /// NATAMUX_TERMINAL, when it is a terminal of this task.
    pub terminal: Option<String>,
    pub escalate: bool,
}

fn pretty(value: &impl Serialize) -> Result<String, String> {
    let text = serde_json::to_string_pretty(value).map_err(|error| error.to_string())?;
    Ok(format!("{text}\n"))
}

/// Without `--to`: the task waits for the owner (`agent.asked`).
pub async fn ask_owner<T: Transport>(
    ask: &Ask<'_>,
    json: bool,
    client: &DaemonClient<T>,
) -> Result<String, String> {
    let mut payload = Map::new();
    payload.insert("message".into(), ask.question.into());
    // Readers older than `message` read `question`.
    payload.insert("question".into(), ask.question.into());
    if let Some(stage) = ask.stage {
        payload.insert("stage".into(), stage.into());
    }
    if let Some(terminal) = &ask.terminal {
        payload.insert("terminal".into(), terminal.clone().into());
    }
    let request = SendEventRequest {
        source: "agent".into(),
        kind: "agent.asked".into(),
        payload,
    };
    let result = client.send_event(ask.id, &request).await?;
    if json {
        return pretty(&result);
    }
    Ok(format!("{}\n", format_event_result(&result)))
}

#[derive(Serialize)]
struct AskParent<'a> {
    message: &'a str,
    to: &'a str,
    escalate: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    terminal: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stage: Option<&'a str>,
}

/// `--to parent`: the parent's agent gets the question; the agent ends its turn and waits.
pub async fn ask_parent<T: Transport>(
    ask: &Ask<'_>,
    json: bool,
    client: &DaemonClient<T>,
) -> Result<String, String> {
    let request = AskParent {
        message: ask.question,
        to: "parent",
        escalate: ask.escalate,
        terminal: ask.terminal.as_deref(),
        stage: ask.stage,
    };
    let path = format!("/tasks/{}/questions", encode(ask.id));
    let body = client.call(Method::POST, &path, Some(&request)).await?;
    let body = body.unwrap_or(Value::Null);
    if json {
        return pretty(&body);
    }
    let unexpected = || "The daemon sent an unexpected question answer.".to_string();
    let question = body["question"]["id"].as_str().ok_or_else(unexpected)?;
    let task = client.get_task(ask.id).await?;
    let parent = task.parent_id.unwrap_or_default();
    let held = match body["held"].as_str() {
        Some(reason) => {
            let yet = if is_only_recorded(reason) { "" } else { " yet" };
            format!("Not typed into {parent}{yet}: {}.\n", reason_text(reason))
        }
        None => String::new(),
    };
    Ok(format!(
        "Asked {parent} ({question}). End your turn now; the answer comes as your next prompt.\n\
         {held}"
    ))
}

/// `natamux reply`: answers the question at the subtask's parent, from its agent or the owner.
/// Without an answer, the question goes on to the owner.
pub async fn reply<T: Transport>(
    question: &str,
    answer: Option<&str>,
    json: bool,
    client: &DaemonClient<T>,
) -> Result<String, String> {
    let subtask = subtask_of(question).unwrap_or_default();
    let task = client.get_task(subtask).await?;
    let Some(parent) = task.parent_id else {
        return Err(format!(
            "{subtask} has no parent task, so {question} has no one to answer."
        ));
    };
    let path = format!("/tasks/{}/answers", encode(&parent));
    let request = match answer {
        Some(answer) => json!({ "question": question, "answer": answer }),
        None => json!({ "question": question, "toOwner": true }),
    };
    let body = client.call(Method::POST, &path, Some(&request)).await?;
    let mut body = body.unwrap_or(Value::Null);
    let done = if body["answered"] == true {
        Some((format!("Answered {question}."), REPLY_NEXT))
    } else if body["toOwner"] == true {
        Some((format!("{question} went to the owner."), PASSED_ON_NEXT))
    } else {
        None
    };
    if json {
        if let (Some((_, next)), Some(fields)) = (done, body.as_object_mut()) {
            fields.insert("next".into(), next.into());
        }
        return pretty(&body);
    }
    if let Some((what, next)) = done {
        return Ok(format!("{what} {next}\n"));
    }
    let by = if body["by"] == "parent" {
        "the parent"
    } else {
        "the owner"
    };
    Ok(format!(
        "{question} was already answered by {by}; nothing sent.\n"
    ))
}
