//! What a subtask and its parent say to each other: `POST /tasks/:id/questions` and
//! `POST /tasks/:id/answers` (design-delegation 5.1, 5.4), `POST /tasks/:id/tell`,
//! `POST /tasks/:id/cancel` and `POST /tasks/:id/back` (6.7).

use std::sync::Arc;

use hyper::StatusCode;
use natamux_core::tasks::dependencies::stuck_note;
use natamux_core::tasks::inputs::task_id_param;
use serde_json::{Value, json};

use crate::agents::parent_verbs;
use crate::agents::question_rules::{Ask, By, QuestionError};
use crate::http::agent_rules::Caller;
use crate::http::errors::{
    Answer, error_answer, internal_error, json_answer, task_error, zod_answer,
};
use crate::http::routes::agents::parent_of_call;
use crate::http::routes::stages::stage_answer;
use crate::http::server::AppState;

/// The five routes, by the last word of their address.
pub async fn route(
    state: Arc<AppState>,
    verb: &str,
    id: String,
    body: Option<Value>,
    who: &Caller,
) -> Answer {
    match verb {
        "questions" => ask(state, id, body, who.is_agent()).await,
        "answers" => answer(state, id, body, who.is_agent()).await,
        "tell" => tell(state, id, body, who).await,
        "back" => back(state, id, body, who).await,
        _ => cancel(state, id, who).await,
    }
}

fn text(body: &Option<Value>, key: &str) -> Option<String> {
    body.as_ref()?.get(key)?.as_str().map(str::to_string)
}

fn flag(body: &Option<Value>, key: &str) -> bool {
    let value = body.as_ref().and_then(|body| body.get(key));
    value.and_then(Value::as_bool).unwrap_or(false)
}

pub(crate) fn question_error(error: &QuestionError) -> Answer {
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
async fn ask(state: Arc<AppState>, id: String, body: Option<Value>, by_agent: bool) -> Answer {
    let id = match task_id_param(&id) {
        Ok(id) => id,
        Err(error) => return zod_answer(&error),
    };
    let ask = Ask {
        message: text(&body, "message").unwrap_or_default(),
        escalate: flag(&body, "escalate"),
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

/// `id` is the parent. An agent token answers as the parent, the user token as the owner. With
/// `toOwner` nobody answers: the question goes on to the owner.
async fn answer(state: Arc<AppState>, id: String, body: Option<Value>, by_agent: bool) -> Answer {
    let id = match task_id_param(&id) {
        Ok(id) => id,
        Err(error) => return zod_answer(&error),
    };
    let question = text(&body, "question").unwrap_or_default();
    let answer = text(&body, "answer").unwrap_or_default();
    let to_owner = flag(&body, "toOwner");
    let by = if by_agent { By::Parent } else { By::Owner };
    run(StatusCode::OK, move || {
        if to_owner {
            return Ok(match state.questions.pass_on(&id, &question)? {
                Some(by) => json!({ "answered": false, "by": by }),
                None => json!({ "answered": false, "toOwner": true }),
            });
        }
        let answered = state.questions.answer(&id, &question, &answer, by)?;
        Ok(json!({ "answered": answered.answered, "by": answered.by }))
    })
    .await
}

/// `id` is the subtask. Its parent's agent or the owner sends it a message.
async fn tell(state: Arc<AppState>, id: String, body: Option<Value>, who: &Caller) -> Answer {
    let id = match task_id_param(&id) {
        Ok(id) => id,
        Err(error) => return zod_answer(&error),
    };
    let parent = parent_of_call(who, &id);
    let message = text(&body, "text").unwrap_or_default();
    run(StatusCode::CREATED, move || {
        parent_verbs::tell(&state.tasks, &id, &message, parent.as_deref())?;
        Ok(json!({ "queued": true }))
    })
    .await
}

/// `id` is a done subtask. Only its parent's agent sends it back: it gets the notice when the
/// subtask is done again.
async fn back(state: Arc<AppState>, id: String, body: Option<Value>, who: &Caller) -> Answer {
    let id = match task_id_param(&id) {
        Ok(id) => id,
        Err(error) => return zod_answer(&error),
    };
    let Some(parent) = parent_of_call(who, &id) else {
        let message = "Only the agent of the parent task can send a done subtask back.";
        return error_answer(StatusCode::FORBIDDEN, "forbidden", message);
    };
    let to = text(&body, "to").unwrap_or_default();
    let message = text(&body, "text").unwrap_or_default();
    stage_answer(StatusCode::OK, move || {
        let task = parent_verbs::send_back(&state.stages.run, &id, &to, &message, &parent)?;
        Ok(json!({ "task": task }))
    })
    .await
}

async fn cancel(state: Arc<AppState>, id: String, who: &Caller) -> Answer {
    let id = match task_id_param(&id) {
        Ok(id) => id,
        Err(error) => return zod_answer(&error),
    };
    let parent = parent_of_call(who, &id);
    run(StatusCode::OK, move || {
        let task = parent_verbs::cancel(&state.tasks, &id, parent.as_deref())?;
        // The task is cancelled by now, so a failed read of the list only drops the advice.
        let all = state.tasks.list_tasks(None).unwrap_or_default();
        // An agent can cancel its own subtasks only, so it hears of no other task.
        let named = all
            .iter()
            .filter(|task| parent.is_none() || task.parent_id == parent);
        Ok(match stuck_note(&id, named) {
            Some(next) => json!({ "task": task, "next": next }),
            None => json!({ "task": task }),
        })
    })
    .await
}
