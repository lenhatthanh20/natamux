//! Stop the turn of a working agent from the phone: one Esc, and no other key.

use std::sync::Arc;

use hyper::body::Incoming;
use hyper::{HeaderMap, StatusCode};
use serde_json::{Value, json};

use super::approve::audit_action;
use super::routes::{BODY_LIMIT, known_task};
use super::screen::{can_stop, terminal_name};
use crate::http::body::read_body;
use crate::http::errors::{Answer, error_answer, internal_error, json_answer};
use crate::http::routes::terminals::lane_of;
use crate::http::server::AppState;

const NOT_WORKING: &str = "Codex is not working in this terminal now. Nothing was sent.";

/// The terminal a body names, or the answer that refuses it.
async fn asked(headers: &HeaderMap, body: Incoming) -> Result<String, Box<Answer>> {
    let body: Option<Value> = read_body(headers, body, BODY_LIMIT)
        .await
        .map_err(|error| Box::new(error.answer()))?;
    terminal_name(body.as_ref().and_then(|body| body.get("terminal")))
}

/// `POST /tasks/:id/interrupt` `{ terminal }`. The answer says that Esc was sent. That the turn
/// ended is told by the agent's own hook, so the lane keeps its state until then.
pub(super) async fn interrupt(
    state: Arc<AppState>,
    device: String,
    id: &str,
    headers: &HeaderMap,
    body: Incoming,
) -> Answer {
    let terminal = match asked(headers, body).await {
        Ok(terminal) => terminal,
        Err(answer) => {
            audit_action(&state, "interrupt", &device, id, None, "refused");
            return *answer;
        }
    };
    let id = id.to_string();
    let sent = tokio::task::spawn_blocking(move || {
        let log = |result| audit_action(&state, "interrupt", &device, &id, None, result);
        // These may run `ps`, so they come first: the state is read right before the key. A dialog
        // that opened in between must not get the Esc.
        let run = &state.stages.run;
        let runs = run.agent_runs(&id, &terminal) && run.agent_in(&id, &terminal).is_some();
        let task = known_task(&state, &id).inspect_err(|_| log("refused"))?;
        let lane = lane_of(&state, &task, &terminal);
        if !runs || !can_stop(&state, &task.id, &terminal, &lane) {
            log("refused");
            return Err(Box::new(error_answer(
                StatusCode::CONFLICT,
                "conflict",
                NOT_WORKING,
            )));
        }
        // As a key of the owner: text the daemon wants to type waits a moment after it.
        state.terminals.input(&task.id, &terminal, None, "\x1b");
        log("ok");
        Ok(())
    })
    .await;
    match sent {
        Ok(Ok(())) => json_answer(StatusCode::OK, &json!({ "ok": true })),
        Ok(Err(answer)) => *answer,
        Err(_) => internal_error(),
    }
}
