//! The plan to resume a stage once the plan limit that stopped its agent resets. A person makes and
//! cancels it with a click. It lives in the event log only, so it outlasts the daemon, and the app
//! and the daemon read the same answer from it.

use serde_json::Value;

use super::task_event::{RECORD_ONLY_EVENT_TYPES, TaskEvent};

/// A person made or cancelled the plan: `{ stage, on }`.
pub const RESUME_SET_EVENT: &str = "stage.resume-set";

/// The plan limit that stopped a stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlanLimit<'a> {
    /// When it resets (ISO 8601), as the agent itself told it.
    pub resets_at: &'a str,
    /// The stage resumes by itself after that.
    pub planned: bool,
}

/// The plan limit of a stage whose last act was to fail at one. `newest_first`: the accepted events
/// of the task. None when Natamux does not know the reset time, and once anything happened to the
/// stage after the failure: so a plan serves one failure and never repeats.
pub fn plan_limit<'a>(
    newest_first: impl IntoIterator<Item = &'a TaskEvent>,
    stage_id: &str,
) -> Option<PlanLimit<'a>> {
    let mut planned = None;
    for event in newest_first {
        let text = |name: &str| event.payload.get(name).and_then(Value::as_str);
        if text("stage").is_some_and(|stage| stage != stage_id) {
            continue;
        }
        match event.kind.as_str() {
            RESUME_SET_EVENT => {
                planned.get_or_insert(event.payload.get("on") == Some(&Value::Bool(true)));
            }
            "agent.failed" => {
                return event
                    .payload
                    .get("resetsAt")
                    .and_then(Value::as_str)
                    .map(|resets_at| PlanLimit {
                        resets_at,
                        planned: planned.unwrap_or(false),
                    });
            }
            kind if RECORD_ONLY_EVENT_TYPES.contains(&kind) => {}
            _ => return None,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const RESET: &str = "2026-12-23T14:00:00.000Z";

    fn event(kind: &str, payload: Value) -> TaskEvent {
        serde_json::from_value(json!({
            "taskId": "T-1", "source": "agent", "type": kind, "at": "t", "payload": payload,
        }))
        .unwrap()
    }

    fn failed(stage: &str) -> TaskEvent {
        event("agent.failed", json!({ "stage": stage, "resetsAt": RESET }))
    }

    fn set(stage: &str, on: bool) -> TaskEvent {
        event(RESUME_SET_EVENT, json!({ "stage": stage, "on": on }))
    }

    /// Whether the plan of `spec` is on; None without a known limit.
    fn planned(events: &[TaskEvent]) -> Option<bool> {
        let limit = plan_limit(events.iter().rev(), "spec")?;
        assert_eq!(limit.resets_at, RESET);
        Some(limit.planned)
    }

    #[test]
    fn a_plan_is_on_from_its_click_to_its_cancel() {
        let mut events = vec![failed("spec")];
        assert_eq!(planned(&events), Some(false));
        events.push(set("spec", true));
        // Another stage and a line that changes nothing do not end it.
        events.push(set("plan", false));
        events.push(event("agent.resumed", json!({ "stage": "plan" })));
        events.push(event("agent.gone", json!({ "stage": "spec" })));
        assert_eq!(planned(&events), Some(true));
        events.push(set("spec", false));
        assert_eq!(planned(&events), Some(false));
    }

    #[test]
    fn a_plan_ends_with_the_next_thing_that_happens_to_the_stage() {
        for kind in ["agent.resumed", "stage.reopened", "state.overridden"] {
            let mut events = vec![failed("spec"), set("spec", true)];
            events.push(event(kind, json!({})));
            assert_eq!(planned(&events), None, "{kind}");
            // The next limit asks for a click of its own.
            events.push(failed("spec"));
            assert_eq!(planned(&events), Some(false), "{kind}");
        }
    }

    #[test]
    fn there_is_no_limit_without_a_reset_time() {
        let crash = event("agent.failed", json!({ "stage": "spec" }));
        assert_eq!(planned(&[failed("spec"), crash]), None);
        assert_eq!(planned(&[failed("plan")]), None);
        assert_eq!(planned(&[]), None);
    }
}
