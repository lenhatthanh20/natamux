//! Why an agent failed, when Natamux knows the cause: its plan ran out, or the error its hook
//! names. The reset time tells the owner, and the parent of a subtask, that a new start before
//! then changes nothing.

use std::sync::Arc;

use natamux_agents::custom::agent_kind;
use natamux_core::privacy::redact::redact_text;
use natamux_proto::agents::limits::AgentLimits;
use serde_json::{Map, Value, json};

use super::launch_text::quoted;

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

/// The hook knows no kind for this error, so its message says more.
const UNKNOWN_ERROR: &str = "unknown";

/// The other kinds of error that the hooks of Claude Code and Qwen Code give, in words.
const ERROR_WORDS: [(&str, &str); 10] = [
    ("authentication_failed", "sign-in failed"),
    (
        "oauth_org_not_allowed",
        "the organization does not allow this sign-in",
    ),
    ("account_on_hold", "the account is on hold"),
    ("billing_error", "billing error"),
    ("invalid_request", "the API refused the request"),
    ("model_not_found", "model not found"),
    ("server_error", "API server error or overload"),
    ("max_output_tokens", "the answer reached the output limit"),
    ("cloud_credential_error", "cloud credentials error"),
    (UNKNOWN_ERROR, "unknown API error"),
];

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

/// The error of a hook in one plain line: the words for its code, or a code Natamux does not know
/// as it is. None: the hook names no error.
fn hook_error(error: &str, message: &str, agent: &str) -> Option<String> {
    let told = if matches!(error, "" | UNKNOWN_ERROR) && !message.is_empty() {
        message
    } else {
        ERROR_WORDS
            .into_iter()
            .find(|(code, _)| *code == error)
            .map_or(error, |(_, words)| words)
    };
    let words: Vec<&str> = told.split_whitespace().collect();
    let plain = redact_text(&words.join(" ")).replace(char::is_control, "");
    let line = quoted(&plain);
    if line.is_empty() {
        // Its hook gives a status only.
        return (agent == "cursor").then(|| "Cursor reported an error".to_string());
    }
    Some(line)
}

/// Whether the details of a failure name a limit, of the plan or of the API.
pub fn names_limit(details: &Map<String, Value>) -> bool {
    let text = |key: &str| details.get(key).and_then(Value::as_str).unwrap_or_default();
    text("error") == LIMIT_ERROR || plan_limit(text("message"), "", None).is_some()
}

/// Says in the `reason` of a hook's `agent.failed` why the agent failed: its plan limit, else the
/// error that the hook names. With no cause the payload stays as it is.
pub fn tell_cause(payload: &mut Map<String, Value>, agent: &str, reset_of: Option<&ResetOf>) {
    let text = |key: &str| payload.get(key).and_then(Value::as_str).unwrap_or_default();
    let (error, message) = (text("error"), text("message"));
    let limit = if error == LIMIT_ERROR {
        Some(limit_of(agent, reset_of))
    } else {
        plan_limit(message, agent, reset_of)
    };
    let (reason, resets_at) = match limit {
        Some(limit) => (Some(limit.cause), limit.resets_at),
        None => (hook_error(error, message, agent), None),
    };
    if let Some(reason) = reason {
        payload.insert("reason".into(), json!(reason));
    }
    if let Some(at) = resets_at {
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

    fn told(agent: &str, payload: Value) -> Option<String> {
        let mut payload = payload.as_object().cloned().unwrap();
        tell_cause(&mut payload, agent, None);
        let reason = payload.get("reason")?;
        Some(reason.as_str().unwrap().to_string())
    }

    #[test]
    fn a_failure_with_no_limit_says_the_error_of_its_hook() {
        for (agent, payload, reason) in [
            (
                "claude-code",
                json!({ "error": "authentication_failed" }),
                "sign-in failed",
            ),
            // A code Natamux does not know is no guess.
            ("claude-code", json!({ "error": "new_code" }), "new_code"),
            // The error goes before the message, but "unknown" says nothing.
            (
                "qwen",
                json!({ "error": "server_error", "message": "529" }),
                "API server error or overload",
            ),
            (
                "qwen",
                json!({ "error": "unknown", "message": "socket closed" }),
                "socket closed",
            ),
            (
                "claude-code",
                json!({ "error": "unknown" }),
                "unknown API error",
            ),
            (
                "opencode",
                json!({ "message": "No  route\n\u{1b}to https://me:pw@host/" }),
                "No route to https://host/",
            ),
            (
                "cursor",
                json!({ "status": "error" }),
                "Cursor reported an error",
            ),
            // A limit still wins.
            (
                "qwen",
                json!({ "error": "rate_limit" }),
                "plan or rate limit",
            ),
        ] {
            assert_eq!(told(agent, payload).as_deref(), Some(reason));
        }
        let long = told("opencode", json!({ "message": "x".repeat(500) })).unwrap();
        assert_eq!(long.len(), 200);
        for silent in [json!({}), json!({ "error": "", "message": " " })] {
            assert_eq!(told("claude-code", silent), None);
        }
    }

    #[test]
    fn a_window_far_from_its_limit_gives_no_reset_time() {
        assert_eq!(reset_in(&limits(12.0), "codex"), None);
        assert!(reset_in(&limits(80.0), "codex").is_some());
    }
}
