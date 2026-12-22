//! `GET /security`: the security mode and what each key blocks; any token may read it, task
//! tokens too. `PUT /security`: the only way to change the settings, desktop token only, so
//! turning Strict off or loosening a key needs the person at the app.

use std::sync::Arc;

use hyper::StatusCode;
use natamux_core::security::{
    Egress, MACHINE_STRICT, NetworkSettings, REMOVE_MERGED_DAYS, SecurityState, data_in, network_in,
};
use serde_json::Value;

use crate::http::errors::{Answer, error_answer, internal_error, json_answer};
use crate::http::server::AppState;
use crate::privacy::audit;
use crate::security::store::security_body;
use crate::terminals::isolation::isolation_body;
use crate::terminals::isolation_network::network_view;

pub async fn get_security(state: Arc<AppState>) -> Answer {
    // `network` reads security.json: off the reactor.
    let read = move || (state.security.state(), isolation_value(&state));
    match tokio::task::spawn_blocking(read).await {
        Ok((now, isolation)) => json_answer(StatusCode::OK, &with_isolation(&now, isolation)),
        Err(_) => internal_error(),
    }
}

/// How shells are isolated in this daemon run (a change of the setting needs a restart), and
/// where Natamux's own calls may go, whether the machine file forces Strict mode, and the days
/// after which the workspaces of merged tasks go.
fn isolation_value(state: &AppState) -> (Value, Value, bool, u32) {
    let isolation = state.agents.isolation();
    let abi = isolation.as_ref().and_then(|it| it.support.clone().ok());
    // The daemon's own folder: a test daemon does not install its settings for the process.
    let strict = state.security.state().mode.is_strict();
    let folder = state.security.source.path().parent();
    let mut network = folder.map_or_else(
        || NetworkSettings::defaults(strict),
        |dir| network_in(dir, strict),
    );
    if natamux_core::offline::offline() {
        network.egress = Egress::Loopback;
    }
    let network = network_view(&network, abi);
    (
        serde_json::to_value(isolation_body(isolation.as_ref())).unwrap_or(Value::Null),
        serde_json::to_value(network).unwrap_or(Value::Null),
        state.security.source.machine_strict(),
        data_in(&state.data_dir).remove_merged_days,
    )
}

fn with_isolation(
    now: &SecurityState,
    (isolation, network, machine, days): (Value, Value, bool, u32),
) -> Value {
    let mut body = security_body(now);
    if let Some(keys) = body.as_object_mut() {
        keys.insert("isolation".into(), isolation);
        keys.insert("network".into(), network);
        keys.insert("machineStrict".into(), Value::Bool(machine));
        keys.insert(REMOVE_MERGED_DAYS.into(), days.into());
    }
    body
}

pub async fn put_security(state: Arc<AppState>, body: Option<Value>, by_agent: bool) -> Answer {
    if by_agent {
        let message = "Only the person at the app changes the security settings.";
        return error_answer(StatusCode::FORBIDDEN, "forbidden", message);
    }
    let body = body.unwrap_or(Value::Null);
    let strict_off = body.get("strict") != Some(&Value::Bool(true));
    if strict_off && state.security.source.machine_strict() {
        return error_answer(StatusCode::FORBIDDEN, "forbidden", MACHINE_STRICT);
    }
    let for_stop = Arc::clone(&state);
    let saved = tokio::task::spawn_blocking(move || {
        let saved = state.security.save(&body);
        if let Ok(now) = &saved {
            let mode = if now.mode.is_strict() {
                "strict"
            } else {
                "personal"
            };
            audit::write(&state.data_dir, "security.changed", mode, "ok");
        }
        state.security.tell(&state.bus);
        saved.map(|now| (now, isolation_value(&state)))
    })
    .await;
    if matches!(&saved, Ok(Ok((now, _))) if now.mode.is_strict()) {
        // The PUT answers only when the phone port is free.
        for_stop.mobile.shutdown().await;
    }
    match saved {
        Ok(Ok((now, isolation))) => json_answer(StatusCode::OK, &with_isolation(&now, isolation)),
        Ok(Err(message)) => error_answer(StatusCode::BAD_REQUEST, "invalid_request", &message),
        Err(_) => internal_error(),
    }
}
