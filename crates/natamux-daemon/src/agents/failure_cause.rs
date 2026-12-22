//! Why an agent failed, when Natamux knows the cause: its plan ran out. The reset time tells the
//! owner, and the parent of a subtask, that a new start before then changes nothing.

use std::sync::Arc;

use natamux_agents::custom::agent_kind;
use natamux_proto::agents::limits::AgentLimits;
use serde_json::{Map, Value, json};

/// The time the plan limit of an agent resets, as an ISO time.
pub type ResetOf = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// What the agents print when their plan or the API refuses more calls. Whole messages: an agent
/// can print words such as "rate limit" about its own work.
const LIMIT_MESSAGES: [&str; 11] = [
    "usage limit reached",
    "-hour limit reached",
    "session limit reached",
    "weekly limit reached",
    "rate limit reached",
    "rate_limit_error",
    "hit your limit",
    "hit your usage limit",
    "hit your session limit",
    "hit your weekly limit",
    "reached your usage limit",
];

/// The kind of error that a hook gives for a limit.
const LIMIT_ERROR: &str = "rate_limit";

/// A window used less than this is not what stopped the agent: the API refused it for a short
/// time, and the reset of the plan is no answer.
const NEAR_LIMIT_PERCENT: f64 = 80.0;

pub struct PlanLimit {
    /// "plan limit, resets 2026-10-27 10:00 UTC", or that it may also be a rate limit.
    pub cause: String,
    pub resets_at: Option<String>,
}

/// The limit that `text`, the last output or the error of an agent, tells of.
pub fn plan_limit(text: &str, agent: &str, reset_of: Option<&ResetOf>) -> Option<PlanLimit> {
    let lower = text.to_lowercase();
    let told = LIMIT_MESSAGES.iter().any(|message| lower.contains(message));
    told.then(|| limit_of(agent, reset_of))
}

fn limit_of(agent: &str, reset_of: Option<&ResetOf>) -> PlanLimit {
    let resets_at = reset_of.and_then(|reset_of| reset_of(agent));
    // shortcut: UTC, as the daemon has no local time zone; upgrade when a helper exists.
    let when = resets_at
        .as_deref()
        .and_then(|at| Some(format!("{} {} UTC", at.get(..10)?, at.get(11..16)?)));
    let cause = match when {
        Some(when) => format!("plan limit, resets {when}"),
        None => "plan or rate limit".to_string(),
    };
    PlanLimit { cause, resets_at }
}

/// Names the plan limit that the error of a hook tells of in its `agent.failed`.
pub fn tell_limit(payload: &mut Map<String, Value>, agent: &str, reset_of: Option<&ResetOf>) {
    let text = |key: &str| payload.get(key).and_then(Value::as_str).unwrap_or_default();
    let limit = if text("error") == LIMIT_ERROR {
        Some(limit_of(agent, reset_of))
    } else {
        plan_limit(text("message"), agent, reset_of)
    };
    let Some(limit) = limit else {
        return;
    };
    payload.insert("reason".into(), json!(limit.cause));
    if let Some(at) = limit.resets_at {
        payload.insert("resetsAt".into(), json!(at));
    }
}

/// The reset time of the window of the agent's plan that is nearest its limit.
pub fn reset_in(limits: &[AgentLimits], agent: &str) -> Option<String> {
    let kind = agent_kind(agent);
    let own = limits.iter().find(|each| each.agent == kind)?;
    own.top()
        .filter(|window| window.used_percent >= NEAR_LIMIT_PERCENT)?
        .resets_at
        .clone()
}

#[cfg(test)]
mod tests {
    use natamux_proto::agents::limits::LimitWindow;

    use super::*;

    fn limits(used_percent: f64) -> Vec<AgentLimits> {
        vec![AgentLimits {
            agent: "codex".into(),
            windows: vec![LimitWindow {
                minutes: 300,
                used_percent,
                resets_at: Some("2026-10-27T10:00:00.000Z".into()),
            }],
            seen_at: String::new(),
        }]
    }

    #[test]
    fn a_plan_limit_names_its_reset_time() {
        let reset_of: ResetOf = Arc::new(|agent: &str| reset_in(&limits(99.0), agent));
        let found = plan_limit("You hit your usage limit.", "codex", Some(&reset_of)).unwrap();
        assert_eq!(found.cause, "plan limit, resets 2026-10-27 10:00 UTC");
        assert_eq!(found.resets_at.as_deref(), Some("2026-10-27T10:00:00.000Z"));

        // No plan window is known for this agent.
        let found = plan_limit("Rate limit reached", "gemini", Some(&reset_of)).unwrap();
        assert_eq!(found.cause, "plan or rate limit");
        assert_eq!(found.resets_at, None);

        for other in ["panic: no route", "Added rate limit middleware"] {
            assert!(plan_limit(other, "codex", Some(&reset_of)).is_none());
        }
    }

    #[test]
    fn a_window_far_from_its_limit_gives_no_reset_time() {
        assert_eq!(reset_in(&limits(12.0), "codex"), None);
        assert!(reset_in(&limits(80.0), "codex").is_some());
    }
}
