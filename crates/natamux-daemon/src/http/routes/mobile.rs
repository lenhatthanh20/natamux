//! The main-API side of the phone page, for `natamux mobile`: settings, pairing code and the
//! device list. Only the daemon token reaches it: the routes are not classified for agents.

use std::sync::Arc;

use hyper::StatusCode;
use serde_json::{Value, json};

use crate::http::errors::{Answer, error_answer, internal_error, json_answer};
use crate::http::server::AppState;
use crate::mobile::audit::{self, Event};
use crate::mobile::listener::strict;
use crate::mobile::settings::{MobileSettings, host_ok};

fn status_body(state: &AppState) -> Value {
    let settings = state.mobile.settings();
    json!({
        "on": settings.on,
        "port": settings.port,
        "hosts": settings.hosts,
        "running": state.mobile.running_port().is_some(),
        "devices": state.mobile.devices.count(),
    })
}

pub fn get_status(state: &AppState) -> Answer {
    json_answer(StatusCode::OK, &status_body(state))
}

fn invalid(message: &str) -> Answer {
    error_answer(StatusCode::BAD_REQUEST, "invalid_request", message)
}

/// The settings a PUT body asks for, on top of the current ones.
fn merged(current: MobileSettings, body: &Value) -> Result<MobileSettings, String> {
    let mut next = current;
    if let Some(on) = body.get("on") {
        next.on = on.as_bool().ok_or("on must be true or false")?;
    }
    if let Some(port) = body.get("port") {
        let port = port.as_u64().and_then(|port| u16::try_from(port).ok());
        next.port = port
            .filter(|port| *port >= 1024)
            .ok_or("port must be 1024 to 65535")?;
    }
    if let Some(hosts) = body.get("hosts") {
        let list = hosts.as_array().ok_or("hosts must be a list of names")?;
        let mut names = Vec::new();
        for host in list {
            let name = host.as_str().filter(|name| host_ok(name));
            names.push(
                name.ok_or("a host is not a plain name")?
                    .to_ascii_lowercase(),
            );
        }
        next.hosts = names;
    }
    Ok(next)
}

pub async fn put_settings(state: Arc<AppState>, body: Option<Value>) -> Answer {
    let body = body.unwrap_or(Value::Null);
    if !body.is_object() {
        return invalid("Send the settings as a JSON object");
    }
    let turn_on = body.get("on") == Some(&Value::Bool(true));
    let change = |current: MobileSettings| {
        let next = merged(current, &body).map_err(|message| Box::new(invalid(&message)))?;
        if turn_on && strict(&state) {
            let message =
                "Strict mode keeps task data on the Mac: the phone page cannot be turned on.";
            return Err(Box::new(error_answer(
                StatusCode::FORBIDDEN,
                "forbidden",
                message,
            )));
        }
        Ok(next)
    };
    if let Err(answer) = state.mobile.apply(&state, change).await {
        return *answer;
    }
    get_status(&state)
}

pub fn new_pairing(state: &AppState) -> Answer {
    if !state.mobile.settings().on {
        return error_answer(
            StatusCode::CONFLICT,
            "conflict",
            "Turn mobile on first: natamux mobile on",
        );
    }
    let (code, valid_for) = state.mobile.pairing.new_code();
    let ends = natamux_core::js::iso_string(std::time::SystemTime::now() + valid_for);
    json_answer(StatusCode::OK, &json!({ "code": code, "endsAt": ends }))
}

pub fn list_devices(state: &AppState) -> Answer {
    json_answer(
        StatusCode::OK,
        &json!({ "devices": state.mobile.devices.list() }),
    )
}

pub fn revoke_device(state: &AppState, id: &str) -> Answer {
    match state.mobile.devices.revoke(id) {
        Ok(true) => {
            audit::write(
                &state.data_dir,
                &Event {
                    name: "revoke",
                    device: Some(id),
                    task: None,
                    len: None,
                    result: "ok",
                },
            );
            json_answer(StatusCode::OK, &json!({ "ok": true }))
        }
        Ok(false) => error_answer(StatusCode::NOT_FOUND, "not_found", "No such device."),
        Err(_) => {
            audit::write(
                &state.data_dir,
                &Event {
                    name: "revoke",
                    device: Some(id),
                    task: None,
                    len: None,
                    result: "error",
                },
            );
            internal_error()
        }
    }
}
