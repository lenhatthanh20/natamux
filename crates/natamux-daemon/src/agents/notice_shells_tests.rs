use natamux_proto::stages::schema::{Gate, Stage, StageGroup, StageKind};
use serde_json::json;

use super::*;
use crate::agents::question_rules::parent_has_no_agent;

fn agent(id: &str) -> Stage {
    Stage::new(id, StageKind::Agent, Gate::Auto)
}

fn own(id: &str, name: &str) -> Stage {
    Stage {
        agent: Some(name.into()),
        args: Some("--model x".into()),
        end_shell: Some(true),
        ..agent(id)
    }
}

/// spec (1), build = parallel [test-spec, implement (8, own agent)], agent-review (9, own agent).
fn steps() -> Vec<Step> {
    vec![
        Step::Stage(agent("spec")),
        Step::Group(StageGroup {
            id: "build".into(),
            name: None,
            parallel: vec![agent("test-spec"), own("implement", "codex")],
        }),
        Step::Stage(own("agent-review", "cursor")),
    ]
}

fn parent(stage: &str, state: TaskState, lanes: serde_json::Value) -> Task {
    Task {
        id: "T-0500".into(),
        stage: stage.into(),
        state,
        lanes: lanes.as_object().cloned().unwrap_or_default(),
        ..Task::default()
    }
}

fn pick(task: &Task, recorded: Option<&str>, with_agent: &[&str]) -> Receiver {
    let agent_there = |terminal: &str| with_agent.contains(&terminal);
    pick_receiver(task, &steps(), &Vec::new(), recorded, &agent_there)
}

fn receiver(terminal: &str, state: TaskState) -> Receiver {
    Receiver {
        terminal: terminal.into(),
        state,
    }
}

#[test]
fn the_terminal_of_the_stage_at_work_gets_the_lines() {
    let task = parent(
        "build",
        TaskState::Running,
        json!({ "test-spec": "running", "implement": "idle" }),
    );
    // 11d: the task is `running` (test-spec), but the Implement lane is idle: it decides.
    assert_eq!(
        pick(&task, Some("8"), &["1", "8"]),
        receiver("8", TaskState::Idle)
    );
}

/// 11b: the owner closed the Implement agent with the x button while its stage works. Terminal 1
/// holds the idle Spec session, which must not get the Implement agent's lines.
#[test]
fn a_closed_terminal_of_a_stage_at_work_still_gets_the_lines() {
    let task = parent(
        "build",
        TaskState::Idle,
        json!({ "test-spec": "done", "implement": "idle" }),
    );
    let picked = pick(&task, Some("8"), &["1"]);
    assert_eq!(picked, receiver("8", TaskState::Idle));
}

#[test]
fn an_over_stage_with_its_agent_there_still_gets_the_lines() {
    let task = parent("agent-review", TaskState::Running, json!({}));
    // Paused, held or running: the agent is there.
    assert_eq!(
        pick(&task, Some("8"), &["8", "9"]),
        receiver("8", TaskState::Running)
    );
}

/// 11: terminal 8 is gone and its stage is over: the next stage at work, with its own agent.
#[test]
fn an_over_stage_without_its_agent_falls_back_to_the_stage_at_work() {
    let task = parent("agent-review", TaskState::Idle, json!({}));
    assert_eq!(
        pick(&task, Some("8"), &["1", "9"]),
        receiver("9", TaskState::Idle)
    );
}

#[test]
fn with_no_stage_at_work_the_fallback_is_terminal_1() {
    let task = parent("gone", TaskState::Idle, json!({}));
    assert_eq!(
        pick(&task, Some("8"), &[]),
        receiver("1", TaskState::Idle)
    );
}

/// 11c: a hand terminal (the owner ran the command in Terminal 3 by hand) is never typed into.
#[test]
fn a_hand_terminal_or_a_bad_name_is_ignored() {
    let task = parent("agent-review", TaskState::Idle, json!({}));
    for recorded in ["3", "42", "x"] {
        let picked = pick(&task, Some(recorded), &["1", "3", "9", "42"]);
        assert_eq!(picked, receiver("9", TaskState::Idle), "{recorded}");
    }
}

#[test]
fn no_recorded_terminal_is_terminal_1_as_before() {
    let task = parent("spec", TaskState::Idle, json!({}));
    assert_eq!(pick(&task, None, &["1"]), receiver("1", TaskState::Idle));
}

#[test]
fn a_done_lane_holds_as_ready_and_a_finished_task_wins() {
    let lanes = json!({ "test-spec": "running", "implement": "done" });
    let task = parent("build", TaskState::Running, lanes.clone());
    assert_eq!(
        pick(&task, Some("8"), &["8"]),
        receiver("8", TaskState::Ready)
    );
    let task = parent("build", TaskState::Cancelled, lanes);
    assert_eq!(
        pick(&task, Some("8"), &["8"]),
        receiver("8", TaskState::Cancelled)
    );
}

/// 13: the ask route checks the receiver terminal. An agent paused in 8 and none in 1: the
/// question is not escalated as `parent-no-agent`. Closed with x while at work: escalated.
#[test]
fn the_ask_route_looks_for_the_agent_in_the_receiver_terminal() {
    let task = parent(
        "build",
        TaskState::Idle,
        json!({ "test-spec": "done", "implement": "idle" }),
    );
    let terminal = pick(&task, Some("8"), &["8"]).terminal;
    let reach = |has_agent: bool, open: bool| ParentReach {
        has_agent,
        main_open: open,
    };
    assert_eq!(terminal, "8");
    assert!(!parent_has_no_agent(&task, reach(true, false)));
    let terminal = pick(&task, Some("8"), &[]).terminal;
    assert_eq!(terminal, "8");
    assert!(parent_has_no_agent(&task, reach(false, false)));
}
