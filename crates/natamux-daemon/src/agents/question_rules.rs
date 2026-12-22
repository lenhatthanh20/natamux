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
                "{id} has no parent task. Ask the owner with natamux ask \"<question>\"."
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
    pub answered_by: Option<String>,
}

pub fn text<'a>(payload: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    payload.get(key).and_then(Value::as_str)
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
                answered_by: None,
            }),
            (ESCALATED, Some(question)) => question.escalated = true,
            (ANSWERED, Some(question)) if question.answered_by.is_none() => {
                question.answered_by = Some(text(&event.payload, "by").unwrap_or("owner").into());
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

/// The question a subtask in `needs-input` waits for: the one its newest `agent.asked` names.
pub fn waited_for<'a>(subtask: &Task, events: &'a [StoredEvent]) -> Option<&'a str> {
    if subtask.state != TaskState::NeedsInput {
        return None;
    }
    let newest = events
        .iter()
        .rev()
        .find(|stored| stored.accepted && stored.event.kind == "agent.asked");
    newest.and_then(question_id_of)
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
