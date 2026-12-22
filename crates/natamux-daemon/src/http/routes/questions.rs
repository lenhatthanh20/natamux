//! `POST /tasks/:id/questions` and `POST /tasks/:id/answers`: a subtask asks its parent, the
//! parent or the owner answers (design-delegation 5.1, 5.4).

use std::sync::Arc;

use hyper::StatusCode;
use natamux_core::tasks::inputs::task_id_param;
use serde_json::{Value, json};

use crate::agents::question_rules::{Ask, By, QuestionError};
use crate::http::errors::{
    Answer, error_answer, internal_error, json_answer, task_error, zod_answer,
};
use crate::http::server::AppState;

fn text(body: &Option<Value>, key: &str) -> Option<String> {
    body.as_ref()?.get(key)?.as_str().map(str::to_string)
}

fn question_error(error: &QuestionError) -> Answer {
    let message = error.to_string();
    match error {
        QuestionError::NoParent(_) => error_answer(StatusCode::CONFLICT, "conflict", &message),
        QuestionError::NoQuestion { .. } => {
            error_answer(StatusCode::NOT_FOUND, "not_found", &message)
        }
        QuestionError::Invalid(_) => {
            error_answer(StatusCode::BAD_REQUEST, "invalid_request", &message)
        }
        QuestionError::Task(error) => task_error(error),
    }
}

async fn run(
    status: StatusCode,
    work: impl FnOnce() -> Result<Value, QuestionError> + Send + 'static,
) -> Answer {
    match tokio::task::spawn_blocking(work).await {
        Ok(Ok(body)) => json_answer(status, &body),
        Ok(Err(error)) => question_error(&error),
        Err(_) => internal_error(),
    }
}

/// The asking task is `id`; the question goes to its parent.
pub async fn ask(state: Arc<AppState>, id: String, body: Option<Value>, by_agent: bool) -> Answer {
    let id = match task_id_param(&id) {
        Ok(id) => id,
        Err(error) => return zod_answer(&error),
    };
    let ask = Ask {
        message: text(&body, "message").unwrap_or_default(),
        escalate: body
            .as_ref()
            .and_then(|body| body.get("escalate"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        terminal: text(&body, "terminal"),
        stage: text(&body, "stage"),
        by_agent,
    };
    run(StatusCode::CREATED, move || {
        let question = state.questions.ask(&id, ask)?;
        let mut body = json!({ "question": { "id": &question } });
        let task = state.tasks.get_task(&id).ok();
        let parent = task.and_then(|task| task.parent_id);
        // Why the parent's agent does not get the line at once.
        let held = parent.and_then(|parent| state.notices.held_now(&parent, &question));
        if let Some(reason) = held {
            body["held"] = json!(reason);
        }
        Ok(body)
    })
    .await
}

/// `id` is the parent. An agent token answers as the parent, the user token as the owner.
pub async fn answer(
    state: Arc<AppState>,
    id: String,
    body: Option<Value>,
    by_agent: bool,
) -> Answer {
    let id = match task_id_param(&id) {
        Ok(id) => id,
        Err(error) => return zod_answer(&error),
    };
    let question = text(&body, "question").unwrap_or_default();
    let answer = text(&body, "answer").unwrap_or_default();
    let by = if by_agent { By::Parent } else { By::Owner };
    run(StatusCode::OK, move || {
        let answered = state.questions.answer(&id, &question, &answer, by)?;
        Ok(json!({ "answered": answered.answered, "by": answered.by }))
    })
    .await
}
