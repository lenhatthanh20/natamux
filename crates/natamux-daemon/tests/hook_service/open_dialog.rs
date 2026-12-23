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

// Regression: the phone offered a text typed for an older question as the answer of the next one,
// as no question of an agent on no stage has an id.
#[test]
fn each_wait_of_a_shell_no_stage_uses_has_its_own_number() {
    let fx = Fx::new();
    let service = fx.service_with(mock(|_, _| None, |_, _| false), fx.options(false));
    let id = fx.make("By hand").id;
    fx.workspace(&id, Some("/tmp/by-hand-waits"));
    let send = |name: &str, extra: Value| {
        claude(&service, &id, &hook(name, extra), Some("2"));
        service.shell_wait(&id, "2")
    };
    assert_eq!(service.shell_wait(&id, "2"), None);

    let first = send("PermissionRequest", json!({}));
    assert!(first.is_some());
    // It tells the same menu.
    let kind = json!({ "notification_type": "permission_prompt" });
    assert_eq!(send("Notification", kind), first);
    assert_eq!(send("UserPromptSubmit", json!({})), None);

    let second = send("PermissionRequest", json!({}));
    assert!(second.is_some());
    assert_ne!(second, first);
    assert_eq!(service.shell_wait(&id, "1"), None);
}
