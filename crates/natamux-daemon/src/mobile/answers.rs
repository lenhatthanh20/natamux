//! The owner's answer to a question of a subtask to its parent, from the phone
//! (docs/design-delegation.md, section 5.4).

use std::sync::Arc;

use hyper::StatusCode;
use natamux_proto::tasks::question::subtask_of;
use serde_json::{Value, json};

use super::approve::audit_action;
use super::routes::reply_text;
use crate::agents::question_rules::{By, first_answer, text};
use crate::http::errors::{Answer, error_answer, internal_error, json_answer};
use crate::http::routes::questions::question_error;
use crate::http::server::AppState;
use crate::tasks::service::TaskService;

/// `POST /tasks/:parent/answers` `{ question, text }`: the owner answers in the parent's place.
/// A second answer is 409, with who answered first, when and what.
pub(super) async fn answer(
    state: Arc<AppState>,
    device: String,
    id: String,
    body: Option<Value>,
) -> Answer {
    let question = body.as_ref().and_then(|body| body["question"].as_str());
    let (Some(question), Some(answer)) = (question, reply_text(body.as_ref())) else {
        audit_action(&state, "answer", &device, &id, None, "refused");
        return error_answer(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "Send a question and a text of 1 to 4000 characters, with no control characters.",
        );
    };
    let question = question.to_string();
    let len = answer.chars().count();
    let sent = tokio::task::spawn_blocking(move || {
        let given = state.questions.answer(&id, &question, &answer, By::Owner);
        let went = matches!(&given, Ok(given) if given.answered);
        // The length only: the text may hold a secret.
        let word = if went { "ok" } else { "refused" };
        audit_action(&state, "answer", &device, &id, Some(len), word);
        match given {
            Ok(_) if went => json_answer(StatusCode::OK, &json!({ "ok": true })),
            Ok(_) => too_late(&state.tasks, &question),
            Err(error) => question_error(&error),
        }
    })
    .await;
    sent.unwrap_or_else(|_| internal_error())
}

fn too_late(tasks: &TaskService, question: &str) -> Answer {
    let subtask = subtask_of(question).unwrap_or_default();
    let events = tasks.list_events(subtask).unwrap_or_default();
    let first = first_answer(&events, question);
    let said = |key: &str| first.and_then(|stored| text(&stored.event.payload, key));
    let body = json!({
        "error": "answered",
        "message": "This question was already answered; nothing sent.",
        "by": said("by"),
        "at": first.map(|stored| &stored.event.at),
        "answer": said("answer"),
    });
    json_answer(StatusCode::CONFLICT, &body)
}
