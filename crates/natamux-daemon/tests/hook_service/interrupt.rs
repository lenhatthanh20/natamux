//! Esc in Claude Code: no `Stop` follows, its `Interrupt` hook ends the turn.

use natamux_agents::hooks::Signal;

use super::*;

/// A task whose Claude Code got a prompt.
fn running_task(fx: &Fx, service: &HookService) -> String {
    let id = fx.make("Fix it").id;
    step(service, &id, "UserPromptSubmit");
    assert_eq!(fx.state(&id), TaskState::Running);
    id
}

fn interrupt(service: &HookService, task: &str, reason: &str) -> HookResult {
    let extra = json!({ "source": "user", "reason": reason, "via": "terminal" });
    claude(service, task, &hook("Interrupt", extra), None)
}

/// Regression: a turn stopped with Esc left the task running until the next prompt.
#[test]
fn a_turn_stopped_with_esc_goes_idle() {
    let fx = Fx::new();
    let signals: Arc<Mutex<Vec<Signal>>> = Arc::default();
    let record = Arc::clone(&signals);
    let mut options = fx.options(false);
    options.signal_seen = Some(Arc::new(move |_: &str, _: &str, signal: Signal| {
        record.lock().unwrap().push(signal);
    }));
    let service = fx.service_with(Arc::new(NoStages), options);
    let id = running_task(&fx, &service);
    let tool = json!({ "tool_name": "Bash", "tool_input": { "command": "make test" } });
    claude(&service, &id, &hook("PreToolUse", tool), None);
    assert!(line(&service, &id, "1").is_some());

    let result = interrupt(&service, &id, "stop");

    assert_eq!(result.applied, ["agent.finished"]);
    assert_eq!(fx.state(&id), TaskState::Idle);
    assert_eq!(fx.last_payload(&id)["hook"], "Interrupt");
    assert_eq!(line(&service, &id, "1"), None);
    // The hook names no background work, so the idle pause must not end the shell.
    let last = signals.lock().unwrap().last().copied();
    assert_eq!(last, Some(Signal::TurnPaused));

    step(&service, &id, "UserPromptSubmit");
    assert_eq!(fx.state(&id), TaskState::Running);
}

#[test]
fn esc_at_a_permission_prompt_ends_that_wait() {
    let fx = Fx::new();
    let service = fx.service();
    let id = running_task(&fx, &service);
    step(&service, &id, "PermissionRequest");
    assert_eq!(fx.state(&id), TaskState::NeedsInput);

    let result = interrupt(&service, &id, "permission_denied");

    assert_eq!(result.applied, ["agent.resumed", "agent.finished"]);
    assert_eq!(fx.state(&id), TaskState::Idle);
}

#[test]
fn a_question_still_waits_for_its_answer() {
    let fx = Fx::new();
    let service = fx.service();
    let id = running_task(&fx, &service);
    let stop = json!({ "last_assistant_message": "Drop the old format?" });
    claude(&service, &id, &hook("Stop", stop), None);
    assert_eq!(fx.state(&id), TaskState::NeedsInput);

    assert!(interrupt(&service, &id, "stop").applied.is_empty());
    assert_eq!(fx.state(&id), TaskState::NeedsInput);
}

#[test]
fn a_stage_already_reported_done_keeps_running_its_checks() {
    let fx = Fx::new();
    let stages = mock(|task, _| own_lane(task), |_, _| true);
    let service = fx.service_with(stages, fx.options(false));
    let id = running_task(&fx, &service);
    let events = fx.event_count(&id);

    assert!(interrupt(&service, &id, "stop").applied.is_empty());

    assert_eq!(fx.state(&id), TaskState::Running);
    assert_eq!(fx.event_count(&id), events);
}
