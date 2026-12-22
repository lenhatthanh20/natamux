//! Approve or send back a task that waits at a manual gate (state `review`), from the phone.

use std::sync::Arc;

use hyper::StatusCode;
use natamux_proto::stages::progress::{StageProgress, StageStatus, stage_progress};
use natamux_proto::stages::schema::StageKind;
use natamux_proto::tasks::task::{Task, TaskState, is_task_id};
use natamux_stages::actions::StageAction;
use serde_json::{Value, json};

use super::audit::{self, Event};
use super::list::view;
use super::routes::known_task;
use crate::http::errors::{Answer, error_answer, internal_error, json_answer, stage_error};
use crate::http::server::AppState;
use crate::stages::act::StageActionInput;

/// Same cap as a reply: the main API allows more, the phone keeps its smaller limit.
const MAX_REASON: usize = 4000;
const NAME_MAX: usize = 40;
const NO_LONGER: &str = "The task no longer waits for approval.";

/// The "Back to" list of the desktop (`earlier_stages` in natamux-app): stages the task reached
/// whose work an agent does. Repeated here because the daemon must not depend on the app.
fn earlier(progress: &[StageProgress]) -> Vec<&StageProgress> {
    progress
        .iter()
        .filter(|entry| {
            !matches!(entry.status, StageStatus::Upcoming | StageStatus::NotTaken)
                && matches!(
                    entry.kind,
                    StageKind::Agent | StageKind::Context | StageKind::Testing
                )
        })
        .collect()
}

/// The stage that waits and where it can go back to; None when no current stage is in review.
fn approve_of(progress: &[StageProgress]) -> Option<Value> {
    let stage = progress.iter().find(|entry| {
        entry.status == StageStatus::Current && entry.state == Some(TaskState::Review)
    })?;
    let back = earlier(progress);
    // The last earlier stage, else the stage itself (`default_send_back_to`).
    let to = back.last().map_or(&stage.stage, |entry| &entry.stage);
    let back_to: Vec<Value> = back
        .iter()
        .map(|entry| json!({ "id": entry.stage, "name": entry.name }))
        .collect();
    Some(json!({ "stage": stage.stage, "name": stage.name, "backTo": back_to, "to": to }))
}

/// The `approve` field of `GET /tasks/:id`: only for a task in review.
pub(super) fn approve_view(state: &AppState, task: &Task) -> Option<Value> {
    if task.state != TaskState::Review {
        return None;
    }
    let events: Vec<_> = state
        .tasks
        .list_events(&task.id)
        .ok()?
        .into_iter()
        .filter(|stored| stored.accepted)
        .map(|stored| stored.event)
        .collect();
    let steps = state.tasks.steps_of(task).ok()?;
    approve_of(&stage_progress(task, &events, &steps))
}

/// What the body asks: the action, its input and the reason length for the log.
#[derive(Debug)]
struct Asked {
    what: StageAction,
    input: StageActionInput,
    len: Option<usize>,
}

/// The audit name of a body: `send-back` only when it says so.
fn name_of(body: Option<&Value>) -> &'static str {
    match body.and_then(|body| body["action"].as_str()) {
        Some("send-back") => "send-back",
        _ => "approve",
    }
}

fn short_name(value: &Value) -> Option<String> {
    let text = value.as_str()?;
    (1..=NAME_MAX)
        .contains(&text.chars().count())
        .then(|| text.to_string())
}

/// Trimmed, 1 to 4000 characters, a line break is the only control character.
fn reason_of(value: &Value) -> Option<String> {
    let text = value.as_str()?.trim();
    let clean = text.chars().all(|c| !c.is_control() || c == '\n');
    ((1..=MAX_REASON).contains(&text.chars().count()) && clean).then(|| text.to_string())
}

fn asked(body: Option<&Value>) -> Option<Asked> {
    let body = body?;
    let stage = short_name(body.get("stage")?)?;
    let input = StageActionInput {
        stage: Some(stage),
        ..StageActionInput::default()
    };
    match body.get("action")?.as_str()? {
        "approve" => Some(Asked {
            what: StageAction::Approve,
            input,
            len: None,
        }),
        "send-back" => {
            let to = short_name(body.get("to")?)?;
            let reason = match body.get("reason") {
                None | Some(Value::Null) => None,
                Some(value) => Some(reason_of(value)?),
            };
            let len = Some(reason.as_ref().map_or(0, |text| text.chars().count()));
            Some(Asked {
                what: StageAction::Reopen,
                input: StageActionInput {
                    to: Some(to),
                    reason,
                    ..input
                },
                len,
            })
        }
        _ => None,
    }
}

/// One audit line per authenticated call. The task id is logged only when it is well formed; the
/// reason never, only its length.
pub(super) fn audit_action(
    state: &AppState,
    name: &'static str,
    device: &str,
    id: &str,
    len: Option<usize>,
    result: &'static str,
) {
    let line = Event {
        name,
        device: Some(device),
        task: is_task_id(id).then_some(id),
        len,
        result,
    };
    audit::write(&state.data_dir, &line);
}

/// A body that could not be read still leaves its one line.
pub(super) fn refused_read(state: &AppState, device: &str, id: &str) {
    audit_action(state, "approve", device, id, None, "refused");
}

/// `POST /tasks/:id/stage`: approve the stage that waits, or send the task back.
pub(super) async fn stage_action(
    state: Arc<AppState>,
    device: String,
    id: String,
    body: Option<Value>,
) -> Answer {
    let name = name_of(body.as_ref());
    let Some(asked) = asked(body.as_ref()) else {
        audit_action(&state, name, &device, &id, None, "refused");
        return error_answer(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "Send approve or send-back with a stage, and a reason of at most 4000 characters.",
        );
    };
    let done = tokio::task::spawn_blocking(move || {
        let log = |result| audit_action(&state, name, &device, &id, asked.len, result);
        let task = known_task(&state, &id).inspect_err(|_| log("refused"))?;
        // A late tap must not approve a stage that already moved on.
        if task.state != TaskState::Review {
            log("refused");
            return Err(Box::new(error_answer(
                StatusCode::CONFLICT,
                "conflict",
                NO_LONGER,
            )));
        }
        match state.stages.run.act(&task.id, asked.what, &asked.input) {
            Ok(task) => {
                log("ok");
                Ok(json!({ "ok": true, "task": view(&state, &task) }))
            }
            Err(error) => {
                let answer = stage_error(&error);
                log(if answer.status().is_server_error() {
                    "error"
                } else {
                    "refused"
                });
                Err(Box::new(answer))
            }
        }
    })
    .await;
    match done {
        Ok(Ok(body)) => json_answer(StatusCode::OK, &body),
        Ok(Err(answer)) => *answer,
        Err(_) => internal_error(),
    }
}

#[cfg(test)]
mod tests {
    use natamux_proto::stages::schema::Gate;

    use super::*;

    fn entry(id: &str, kind: StageKind, status: StageStatus) -> StageProgress {
        StageProgress {
            stage: id.into(),
            name: id.to_uppercase(),
            kind,
            gate: Gate::Manual,
            output: None,
            group: None,
            path: None,
            because: None,
            status,
            state: None,
            rounds: 0,
            started_at: None,
            ended_at: None,
            approved_by: None,
            passes: vec![],
            reasons: vec![],
            sent_back_for: None,
            sent_back_by_ci: false,
        }
    }

    fn waiting(id: &str, kind: StageKind) -> StageProgress {
        StageProgress {
            state: Some(TaskState::Review),
            ..entry(id, kind, StageStatus::Current)
        }
    }

    #[test]
    fn the_back_to_list_follows_the_desktop_rule() {
        let progress = [
            entry("context", StageKind::Context, StageStatus::Done),
            entry("review", StageKind::Review, StageStatus::Done),
            entry("plan", StageKind::Agent, StageStatus::Skipped),
            waiting("spec", StageKind::Agent),
            entry("tests", StageKind::Testing, StageStatus::Upcoming),
            entry("other", StageKind::Agent, StageStatus::NotTaken),
        ];
        let want = json!({
            "stage": "spec", "name": "SPEC",
            "backTo": [
                { "id": "context", "name": "CONTEXT" },
                { "id": "plan", "name": "PLAN" },
                { "id": "spec", "name": "SPEC" },
            ],
            "to": "spec",
        });
        assert_eq!(approve_of(&progress), Some(want));
    }

    #[test]
    fn an_empty_back_to_list_sends_back_to_the_stage_itself() {
        let progress = [waiting("release", StageKind::Release)];
        let view = approve_of(&progress).unwrap();
        assert_eq!(view["backTo"], json!([]));
        assert_eq!(view["to"], "release");
    }

    #[test]
    fn no_stage_in_review_gives_no_view() {
        let running = StageProgress {
            state: Some(TaskState::Running),
            ..entry("spec", StageKind::Agent, StageStatus::Current)
        };
        assert_eq!(approve_of(&[running]), None);
    }

    #[test]
    fn body_rules() {
        let ok = |body: Value| asked(Some(&body));
        let good = |body: Value| asked(Some(&body)).unwrap();
        let approve = good(json!({ "action": "approve", "stage": "spec" }));
        assert_eq!(approve.what, StageAction::Approve);
        assert_eq!(approve.input.stage.as_deref(), Some("spec"));
        assert!(!approve.input.by_agent);
        assert_eq!(approve.len, None);

        let back = good(json!({
            "action": "send-back", "stage": "spec", "to": "plan", "reason": " a\nb ",
        }));
        assert_eq!(back.what, StageAction::Reopen);
        assert_eq!(back.input.to.as_deref(), Some("plan"));
        assert_eq!(back.input.reason.as_deref(), Some("a\nb"));
        assert_eq!(back.len, Some(3));
        let plain = good(json!({ "action": "send-back", "stage": "spec", "to": "plan" }));
        assert_eq!((plain.input.reason, plain.len), (None, Some(0)));
        let cap = "x".repeat(4000);
        let at_cap = json!({ "action": "send-back", "stage": "s", "to": "p", "reason": cap });
        assert!(ok(at_cap).is_some());

        let long = "x".repeat(4001);
        for bad in [
            json!({ "action": "skip", "stage": "spec" }),
            json!({ "action": "reopen", "stage": "spec", "to": "plan" }),
            json!({ "action": "approve" }),
            json!({ "action": "approve", "stage": "" }),
            json!({ "action": "approve", "stage": "x".repeat(41) }),
            json!({ "action": "send-back", "stage": "spec" }),
            json!({ "action": "send-back", "stage": "spec", "to": "plan", "reason": long }),
            json!({ "action": "send-back", "stage": "spec", "to": "plan", "reason": "   " }),
            json!({ "action": "send-back", "stage": "spec", "to": "plan", "reason": "a\tb" }),
            json!({ "action": "send-back", "stage": "spec", "to": "plan", "reason": "\u{1b}[0m" }),
            json!({ "action": "send-back", "stage": "spec", "to": "plan", "reason": 5 }),
            json!("approve"),
        ] {
            assert!(ok(bad.clone()).is_none(), "{bad}");
        }
        assert!(asked(None).is_none());
    }

    #[test]
    fn the_audit_name_is_send_back_only_when_asked() {
        assert_eq!(
            name_of(Some(&json!({ "action": "send-back" }))),
            "send-back"
        );
        assert_eq!(name_of(Some(&json!({ "action": "approve" }))), "approve");
        assert_eq!(name_of(Some(&json!({ "action": "nope" }))), "approve");
        assert_eq!(name_of(None), "approve");
    }
}
