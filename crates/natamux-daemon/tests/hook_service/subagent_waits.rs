//! A permission wait of a subagent in the background: it outlives the turns of the main thread,
//! and ends when the subagent goes on, stops or is gone.

use super::*;

const A: &str = "a7e44786f90e67c6c";
const B: &str = "a902e2ca5b2130f65";

fn of_agent(name: &str, agent: &str) -> Value {
    hook(name, json!({ "agent_id": agent }))
}

/// The end of a turn of the main thread, with these subagents still at work.
fn stop_with(running: &[&str]) -> Value {
    let tasks: Vec<Value> = running
        .iter()
        .map(|id| json!({ "id": id, "type": "subagent", "status": "running" }))
        .collect();
    hook("Stop", json!({ "background_tasks": tasks }))
}

/// The prompt that wakes the main thread when a subagent ended.
fn wake(agent: &str) -> Value {
    let prompt = format!("<task-notification>\n<task-id>{agent}</task-id>");
    hook("UserPromptSubmit", json!({ "prompt": prompt }))
}

fn notified() -> Value {
    let extra = json!({
        "notification_type": "permission_prompt",
        "message": "Claude needs your permission",
    });
    hook("Notification", extra)
}

struct Lead {
    fx: Fx,
    service: HookService,
    id: String,
}

impl Lead {
    fn new() -> Lead {
        let fx = Fx::new();
        let service = fx.service();
        let id = fx.make("Subagents").id;
        step(&service, &id, "UserPromptSubmit");
        Lead { fx, service, id }
    }

    /// The main thread ended its turn while A waits for a permission and B works.
    fn with_a_waiting() -> Lead {
        let lead = Lead::new();
        assert_eq!(
            lead.send(&of_agent("PermissionRequest", A)),
            ["agent.asked"]
        );
        lead.waits_through(&stop_with(&[A, B]));
        lead
    }

    fn send(&self, raw: &Value) -> Vec<&'static str> {
        claude(&self.service, &self.id, raw, None).applied
    }

    fn state(&self) -> TaskState {
        self.fx.state(&self.id)
    }

    /// The hook changes nothing: the task still needs input.
    fn waits_through(&self, raw: &Value) {
        assert!(self.send(raw).is_empty(), "{raw}");
        assert_eq!(self.state(), TaskState::NeedsInput, "{raw}");
    }
}

/// Regression, in the order a real session sent the hooks (2026-12-23): the `Stop` of the main
/// thread ended the wait of A, and a tool of B the one its notification opened again.
#[test]
fn a_subagent_waits_on_after_the_main_thread_ended_its_turn() {
    let lead = Lead::with_a_waiting();
    lead.waits_through(&notified());
    lead.waits_through(&of_agent("PostToolUse", B));
    lead.waits_through(&of_agent("SubagentStop", B));
    lead.waits_through(&wake(B));
    lead.waits_through(&stop_with(&[A]));

    assert_eq!(lead.send(&of_agent("PostToolUse", A)), ["agent.resumed"]);
    assert_eq!(lead.state(), TaskState::Running);
    assert!(lead.send(&of_agent("SubagentStop", A)).is_empty());
    assert!(lead.send(&wake(A)).is_empty());
    assert_eq!(lead.send(&stop_with(&[])), ["agent.finished"]);
    assert_eq!(lead.state(), TaskState::Idle);
}

/// Regression, the second recorded order: A asked after the turn ended, and the end of B woke
/// the main thread.
#[test]
fn a_subagent_waits_on_while_another_one_wakes_the_main_thread() {
    let lead = Lead::new();
    assert_eq!(lead.send(&stop_with(&[A, B])), ["agent.waiting"]);
    assert_eq!(
        lead.send(&of_agent("PermissionRequest", A)),
        ["agent.asked"]
    );
    lead.waits_through(&of_agent("SubagentStop", B));
    lead.waits_through(&wake(B));
    lead.waits_through(&hook("PreToolUse", json!({ "tool_name": "Read" })));
    lead.waits_through(&hook("PostToolUse", json!({ "tool_name": "Read" })));
    lead.waits_through(&stop_with(&[A]));
    assert_eq!(lead.send(&of_agent("PostToolUse", A)), ["agent.resumed"]);
}

#[test]
fn every_way_out_ends_the_wait_of_a_subagent() {
    let finished = ["agent.resumed", "agent.finished"];
    let cases: [(Value, &[&str], TaskState); 8] = [
        // Answered.
        (
            of_agent("PostToolUse", A),
            &["agent.resumed"],
            TaskState::Running,
        ),
        (
            of_agent("PostToolUseFailure", A),
            &["agent.resumed"],
            TaskState::Running,
        ),
        // Denied, and the subagent ended.
        (
            of_agent("SubagentStop", A),
            &["agent.resumed"],
            TaskState::Running,
        ),
        // Stopped by the main thread, so the next turn end does not name it.
        (
            stop_with(&[B]),
            &["agent.resumed", "agent.waiting"],
            TaskState::Running,
        ),
        (stop_with(&[]), &finished, TaskState::Idle),
        (
            hook("UserPromptSubmit", json!({ "prompt": "go on" })),
            &["agent.resumed"],
            TaskState::Running,
        ),
        (
            hook("Interrupt", json!({ "reason": "permission_denied" })),
            &finished,
            TaskState::Idle,
        ),
        (
            hook("StopFailure", json!({})),
            &["agent.resumed", "agent.failed"],
            TaskState::Failed,
        ),
    ];
    for (raw, applied, state) in cases {
        let lead = Lead::with_a_waiting();
        assert_eq!(lead.send(&raw), applied, "{raw}");
        assert_eq!(lead.state(), state, "{raw}");
    }
}

#[test]
fn the_end_of_a_subagent_moves_a_task_only_out_of_its_wait() {
    let lead = Lead::new();
    let ended = of_agent("SubagentStop", A);
    assert!(lead.send(&ended).is_empty());
    assert_eq!(lead.state(), TaskState::Running);

    lead.send(&stop_with(&[]));
    assert!(lead.send(&ended).is_empty());
    assert_eq!(lead.state(), TaskState::Idle);

    // A question to the user is not the subagent's.
    let question = json!({ "last_assistant_message": "Merge now?" });
    lead.send(&hook("UserPromptSubmit", json!({})));
    lead.send(&hook("Stop", question));
    lead.waits_through(&ended);
    lead.waits_through(&wake(A));
}

/// The end of a subagent says nothing about the agent of a shell with no stage.
#[test]
fn the_end_of_a_subagent_leaves_the_state_of_a_shell() {
    let fx = Fx::new();
    let service = fx.service_with(mock(|_, _| None, |_, _| false), fx.options(false));
    let id = fx.make("By hand").id;
    fx.workspace(&id, Some("/tmp/by-hand"));
    claude(&service, &id, &hook("Stop", json!({})), Some("2"));
    let before = service.shell_state(&id, "2");
    assert_eq!(before, Some(TaskState::Idle));
    claude(&service, &id, &of_agent("SubagentStop", A), Some("2"));
    assert_eq!(service.shell_state(&id, "2"), before);
}
