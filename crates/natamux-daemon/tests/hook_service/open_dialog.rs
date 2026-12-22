//! Which waits are a menu that typed text would answer.

use super::*;

fn open(fx: &Fx, service: &HookService, id: &str, terminal: &str) -> bool {
    service.dialog_open(&fx.task(id), terminal).unwrap()
}

fn asked(fx: &Fx, id: &str, source: &str, payload: Value) {
    let input = json!({ "source": source, "type": "agent.asked", "payload": payload });
    fx.apply(id, input);
}

#[test]
fn a_permission_menu_or_a_bell_is_open_and_no_other_wait_is() {
    let fx = Fx::new();
    let service = fx.service();
    let id = fx.make("Dialog").id;
    step(&service, &id, "UserPromptSubmit");
    assert!(!open(&fx, &service, &id, "1"));

    step(&service, &id, "PermissionRequest");
    assert!(open(&fx, &service, &id, "1"));
    step(&service, &id, "PostToolUse");
    assert!(!open(&fx, &service, &id, "1"));

    let question = json!({ "question": "Which branch?" });
    asked(&fx, &id, "agent", question);
    assert!(!open(&fx, &service, &id, "1"));
    step(&service, &id, "UserPromptSubmit");

    let bell = json!({ "reason": "terminal bell", "terminal": "1" });
    asked(&fx, &id, "agent", bell);
    assert!(open(&fx, &service, &id, "1"));
    step(&service, &id, "UserPromptSubmit");

    // The daemon's report of a turn that a restart cut: the agent waits at its prompt.
    let report = json!({ "reason": "agent.interrupted", "terminal": "1" });
    asked(&fx, &id, "system", report);
    assert_eq!(fx.state(&id), TaskState::NeedsInput);
    assert!(!open(&fx, &service, &id, "1"));
}

#[test]
fn a_menu_is_gone_once_its_agent_started_again_on_the_same_session() {
    let fx = Fx::new();
    let service = fx.service();
    let id = fx.make("Restarted").id;
    step(&service, &id, "UserPromptSubmit");
    let permission = hook("PermissionRequest", json!({ "session_id": "s" }));
    claude(&service, &id, &permission, None);
    assert!(open(&fx, &service, &id, "1"));

    fx.tasks
        .record_agent_launch(&id, "claude-code", None, None, None, ("1", Some("s")))
        .unwrap();

    assert_eq!(fx.state(&id), TaskState::NeedsInput);
    assert!(!open(&fx, &service, &id, "1"));
}

#[test]
fn a_shell_no_stage_uses_tells_a_menu_from_a_typed_question() {
    let fx = Fx::new();
    let service = fx.service_with(mock(|_, _| None, |_, _| false), fx.options(false));
    let id = fx.make("By hand").id;
    fx.workspace(&id, Some("/tmp/by-hand"));

    let permission = hook("PermissionRequest", json!({}));
    claude(&service, &id, &permission, Some("2"));
    assert!(open(&fx, &service, &id, "2"));
    // A menu closed with Esc sends no hook: a typed prompt is the way out with no stage to resume.
    let prompt = hook("UserPromptSubmit", json!({}));
    claude(&service, &id, &prompt, Some("2"));
    assert!(!open(&fx, &service, &id, "2"));

    let question = json!({ "last_assistant_message": "Should I open the PR?" });
    claude(&service, &id, &hook("Stop", question), Some("2"));
    assert_eq!(service.shell_state(&id, "2"), Some(TaskState::NeedsInput));
    assert!(!open(&fx, &service, &id, "2"));
}
