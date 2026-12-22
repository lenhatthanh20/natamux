//! A failure that is no plan limit says why in the `reason` of its event.

use super::*;

/// Regression: every failure but a plan limit read "The agent failed.".
#[test]
fn a_failure_names_the_error_of_the_hook_of_each_agent() {
    for (agent, raw, reason) in [
        (
            "claude-code",
            hook("StopFailure", json!({ "error": "authentication_failed" })),
            json!("sign-in failed"),
        ),
        (
            "qwen",
            hook("StopFailure", json!({ "error": "server_error" })),
            json!("API server error or overload"),
        ),
        (
            "opencode",
            json!({ "natamux_event": "sessionError", "error": "No route to the model" }),
            json!("No route to the model"),
        ),
        (
            "cursor",
            hook("stop", json!({ "status": "error" })),
            json!("Cursor reported an error"),
        ),
        // Nothing is known, so nothing is said.
        ("claude-code", hook("StopFailure", json!({})), Value::Null),
    ] {
        let fx = Fx::new();
        let service = fx.service();
        let task = fx.make("Fix it");
        step(&service, &task.id, "UserPromptSubmit");

        let failed = service.handle(agent, &raw, Some(&task.id), None).unwrap();

        assert_eq!(failed.applied, ["agent.failed"], "{agent}");
        let payload = fx.last_payload(&task.id);
        assert_eq!(payload.get("reason").unwrap_or(&Value::Null), &reason);
    }
}
