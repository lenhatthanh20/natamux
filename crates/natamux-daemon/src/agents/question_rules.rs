//! The questions of a subtask as its log tells them, and the checks of asking and answering
//! (design-delegation section 5). Pure: no service, no lock.

use natamux_core::js::parse_iso_millis;
use natamux_proto::events::task_event::StoredEvent;
use natamux_proto::tasks::task::{Task, TaskState};
use serde_json::{Map, Value};

use crate::tasks::errors::TaskError;

pub const ASKED: &str = "question.asked";
pub const ESCALATED: &str = "question.escalated";
pub const ANSWERED: &str = "question.answered";
/// The reason of an escalation by the parent itself.
pub const PASSED_ON: &str = "parent";
/// The most characters of a question and of an answer (the phone reply limit).
pub const MAX_QUESTION: usize = 2000;
pub const MAX_ANSWER: usize = 4000;

/// The parent's main terminal, for the `parent-no-agent` rule.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ParentReach {
    /// An agent runs there, comes back there, or a paused one can be woken there.
    pub has_agent: bool,
    pub main_open: bool,
}

/// The body of `POST /tasks/:id/questions`, read but not checked yet.
#[derive(Clone, Debug, Default)]
pub struct Ask {
    pub message: String,
    pub escalate: bool,
    pub terminal: Option<String>,
    pub stage: Option<String>,
    pub by_agent: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    Parent,
    Owner,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answered {
    pub answered: bool,
    /// Of the first answer.
    pub by: String,
}

/// A phone reply to a terminal of a task.
#[derive(Clone, Copy, Debug)]
pub struct Reply<'a> {
    pub terminal: &'a str,
    /// The question the page showed. None from a page older than the ids, or with none open.
    pub seen: Option<&'a str>,
    pub text: &'a str,
}

#[derive(Debug)]
pub enum QuestionError {
    /// 409.
    NoParent(String),
    /// 404.
    NoQuestion {
        question: String,
        parent: String,
    },
    /// 400.
    Invalid(String),
    Task(TaskError),
}

impl From<TaskError> for QuestionError {
    fn from(error: TaskError) -> Self {
        QuestionError::Task(error)
    }
}

impl std::fmt::Display for QuestionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            QuestionError::NoParent(id) => write!(
                f,
                "{id} has no parent task. Ask the owner with natamux ask '<question>'."
            ),
            QuestionError::NoQuestion { question, parent } => {
                write!(f, "No question {question} for {parent}")
            }
            QuestionError::Invalid(message) => f.write_str(message),
            QuestionError::Task(error) => write!(f, "{error}"),
        }
    }
}

/// A question as the subtask's log tells it.
#[derive(Clone, Debug)]
pub struct Question {
    pub id: String,
    /// The payload of its `question.asked`.
    pub asked: Map<String, Value>,
    pub at_ms: i64,
    pub escalated: bool,
    /// The parent passed it on, maybe after it was escalated for another reason.
    pub passed_on: bool,
    pub answered_by: Option<String>,
}

pub fn text<'a>(payload: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    payload.get(key).and_then(Value::as_str)
}

/// Who a `question.answered` says answered.
pub fn answered_by(stored: &StoredEvent) -> String {
    text(&stored.event.payload, "by").unwrap_or("owner").into()
}

/// The questions of a subtask, oldest first.
pub fn questions_of(events: &[StoredEvent]) -> Vec<Question> {
    let mut questions: Vec<Question> = Vec::new();
    for stored in events {
        let event = &stored.event;
        let Some(id) = text(&event.payload, "id") else {
            continue;
        };
        let found = questions.iter_mut().find(|question| question.id == id);
        match (event.kind.as_str(), found) {
            (ASKED, None) => questions.push(Question {
                id: id.to_string(),
                asked: event.payload.clone(),
                at_ms: parse_iso_millis(&event.at).unwrap_or(0),
                escalated: false,
                passed_on: false,
                answered_by: None,
            }),
            (ESCALATED, Some(question)) => {
                question.escalated = true;
                question.passed_on |= text(&event.payload, "reason") == Some(PASSED_ON);
            }
            (ANSWERED, Some(question)) if question.answered_by.is_none() => {
                question.answered_by = Some(answered_by(stored));
            }
            _ => {}
        }
    }
    questions
}

pub fn find<'a>(questions: &'a [Question], id: &str) -> Option<&'a Question> {
    questions.iter().find(|question| question.id == id)
}

/// The id an `agent.asked` of an escalation names.
pub fn question_id_of(stored: &StoredEvent) -> Option<&str> {
    text(&stored.event.payload, "questionId")
}

/// The id of what an `agent.asked` asks the owner: the question it escalates, else
/// `<task>/a<seq>`. No event holds the second form until its answer does.
fn ask_id(stored: &StoredEvent) -> String {
    match question_id_of(stored) {
        Some(id) => id.to_string(),
        None => format!("{}/a{}", stored.event.task_id, stored.seq),
    }
}

/// Whether the stage of an event waits for the user. An event with no stage is about the task.
fn stage_waits(task: &Task, stored: &StoredEvent) -> bool {
    let lane = text(&stored.event.payload, "stage").and_then(|stage| task.lanes.get(stage));
    lane.is_none_or(|state| state.as_str() == Some(TaskState::NeedsInput.name()))
}

/// The id of the question a task in `needs-input` waits for: of the newest `agent.asked` that no
/// `agent.resumed` ended. None: it waits for something else, such as a failed check.
pub fn waited_for(task: &Task, events: &[StoredEvent]) -> Option<String> {
    if task.state != TaskState::NeedsInput {
        return None;
    }
    let newest = events.iter().rev().find(|stored| {
        let kind = stored.event.kind.as_str();
        stored.accepted
            && matches!(kind, "agent.asked" | "agent.resumed")
            && stage_waits(task, stored)
    })?;
    (newest.event.kind == "agent.asked").then(|| ask_id(newest))
}

/// The first `question.answered` of an id.
pub fn first_answer<'a>(events: &'a [StoredEvent], id: &str) -> Option<&'a StoredEvent> {
    events.iter().find(|stored| {
        stored.event.kind == ANSWERED && text(&stored.event.payload, "id") == Some(id)
    })
}

/// The terminal whose agent asked a question. None: not known.
pub fn asked_in<'a>(events: &'a [StoredEvent], id: &str) -> Option<&'a str> {
    let asked = events
        .iter()
        .find(|stored| match stored.event.kind.as_str() {
            ASKED => text(&stored.event.payload, "id") == Some(id),
            "agent.asked" => stored.accepted && ask_id(stored) == id,
            _ => false,
        });
    asked.and_then(|stored| text(&stored.event.payload, "terminal"))
}

/// At ask time: the parent has no agent, and none comes back by itself.
pub fn parent_has_no_agent(parent: &Task, reach: ParentReach) -> bool {
    !reach.has_agent && (parent.without_agent == Some(true) || !reach.main_open)
}

/// Trims and checks the length in characters, as zod counts them.
pub fn checked(value: &str, name: &str, most: usize) -> Result<String, QuestionError> {
    let trimmed = value.trim();
    let length = trimmed.encode_utf16().count();
    if length == 0 || length > most {
        return Err(QuestionError::Invalid(format!(
            "{name}: 1 to {most} characters"
        )));
    }
    Ok(trimmed.to_string())
}

#[cfg(test)]
#[path = "question_rules_tests.rs"]
mod tests;
