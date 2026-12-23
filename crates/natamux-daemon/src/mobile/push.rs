//! The alert switch of a paired phone (Web Push, RFC 8030). It is off until the phone turns it on.

use hyper::body::Incoming;
use hyper::{HeaderMap, StatusCode};
use serde_json::{Value, json};

use super::audit::{self, Event};
use super::push_send::{allowed, push_host};
use super::routes::BODY_LIMIT;
use crate::http::body::read_body;
use crate::http::errors::{Answer, error_answer, internal_error, json_answer};
use crate::http::server::AppState;

const UNKNOWN_SERVICE: &str = "This browser's push service is not one Natamux sends alerts to.";
const NOT_ALLOWED: &str = "The network settings of the Mac do not allow alerts.";

/// `GET /push`: whether this phone gets alerts, and the public key its browser subscribes with.
pub(super) fn show(state: &AppState, device: &str) -> Answer {
    let targets = state.mobile.devices.push_targets();
    let on = targets.iter().any(|(id, _)| id == device);
    match state.mobile.signer.public() {
        Ok(public) => json_answer(StatusCode::OK, &json!({ "on": on, "publicKey": public })),
        Err(error) => {
            eprintln!("Alerts to a phone cannot be signed: {error}");
            internal_error()
        }
    }
}

/// `POST /push` `{ endpoint }`: alerts of this phone go to that push address; null ends them.
pub(super) async fn set(
    state: &AppState,
    device: &str,
    headers: &HeaderMap,
    body: Incoming,
) -> Answer {
    let body = match read_body(headers, body, BODY_LIMIT).await {
        Ok(body) => body.unwrap_or(Value::Null),
        Err(error) => return error.answer(),
    };
    let endpoint = match body.get("endpoint") {
        Some(Value::Null) => None,
        Some(Value::String(url)) => Some(url.clone()),
        _ => return error_answer(StatusCode::BAD_REQUEST, "invalid_request", "No endpoint."),
    };
    let name = match &endpoint {
        Some(_) => "alerts-on",
        None => "alerts-off",
    };
    let log = |result| {
        let event = Event {
            name,
            device: Some(device),
            task: None,
            len: None,
            result,
        };
        audit::write(&state.data_dir, &event);
    };
    if let Some(url) = &endpoint {
        let Some(host) = push_host(url) else {
            log("refused");
            return error_answer(StatusCode::BAD_REQUEST, "invalid_request", UNKNOWN_SERVICE);
        };
        if allowed(state, host).is_err() {
            log("refused");
            return error_answer(StatusCode::CONFLICT, "conflict", NOT_ALLOWED);
        }
    }
    if let Err(error) = state.mobile.devices.set_push(device, endpoint) {
        eprintln!("The device list could not be saved: {error}");
        log("error");
        return internal_error();
    }
    log("ok");
    json_answer(StatusCode::OK, &json!({ "ok": true }))
}
