//! The agent a person picks for a stage that stopped takes the place of the one before it.

use natamux_daemon::stages::picked_agent::{OTHER_AGENT_NOTE, Pick};
use natamux_proto::tasks::task::{Task, TaskState};
use natamux_stages::actions::StageAction;
use serde_json::{Value, json};

use crate::Fixture;
use crate::context::{act_to, launches_of, payloads_of, report};
use crate::kept_shell::docs_pipeline;
use crate::resume_helpers::{ev, lanes_of, resume, script_has};
use crate::running_agent_prompt::failed_spec;

fn start<'a>(f: &Fixture, id: &str, pick: impl Into<Pick<'a>>) -> Task {
    let run = &f.runner.run;
    run.start_by_hand(id, pick, None, None).unwrap();
    f.settle();
    f.task(id)
}

fn resumes(f: &Fixture, id: &str) -> Vec<Value> {
    payloads_of(f, id, "agent.resumed")
}

/// Claude Code works on the spec in Terminal 1.
fn spec(f: &Fixture) -> Task {
    let made = f.created(json!({ "title": "Export tasks", "agent": "claude-code" }));
    let task = f.with_workspace(&made.id);
    f.pty(0).set_program(Some("node"));
    task
}

/// Codex, the agent of Write docs, failed in Terminal 7.
fn failed_docs(f: &Fixture) -> Task {
    docs_pipeline(f, Some("--model gpt-5"), false);
    let task = f.implementing("implement");
    report(f, &task.id, "1");
    f.settle();
    assert!(f.launch_script(&task.id, "7").starts_with("codex "));
    let payload = json!({ "stage": "write-docs", "sessionId": "x-7" });
    ev(f, &task.id, "agent", "agent.failed", payload);
    assert_eq!(f.task(&task.id).state, TaskState::Failed);
    f.task(&task.id)
}

#[test]
fn the_picked_agent_takes_the_place_of_the_failed_one_that_still_runs() {
    let f = Fixture::new();
    let task = failed_spec(&f);
    let old = f.ptys().pop().unwrap();
    old.set_program(Some("node"));

    let after = start(&f, &task.id, "codex");

    assert_eq!(
        (after.stage.as_str(), after.state, after.agent.as_deref()),
        ("spec", TaskState::Running, Some("codex"))
    );
    assert!(old.killed());
    assert_eq!(f.terminals.list(&task.id), ["1"]);
    let picked = json!({ "stage": "spec", "agent": "codex" });
    assert_eq!(resumes(&f, &task.id), [picked]);
    let script = f.launch_script(&task.id, "1");
    assert!(script.starts_with("codex "), "{script}");
    assert!(script.contains("Task: Export tasks"), "{script}");
    assert!(script.contains(OTHER_AGENT_NOTE), "{script}");
    assert!(!script.contains("'s-1'"), "{script}");
}

#[test]
fn the_picked_agent_starts_when_the_failed_one_is_gone() {
    let f = Fixture::new();
    let task = failed_spec(&f);
    f.terminals.close(&task.id);

    let after = start(&f, &task.id, "codex");

    assert_eq!(after.state, TaskState::Running);
    assert!(f.launch_script(&task.id, "1").starts_with("codex "));
    assert!(script_has(&f, &task.id, "1", OTHER_AGENT_NOTE));
}

// A quick double click sends it twice.
#[test]
fn starts_the_picked_agent_once_when_a_person_starts_it_twice() {
    let f = Fixture::new();
    let task = failed_spec(&f);
    f.ptys().pop().unwrap().set_program(Some("node"));

    let run = &f.runner.run;
    run.start_by_hand(&task.id, "codex", None, None).unwrap();
    run.start_by_hand(&task.id, "codex", None, None).unwrap();
    f.settle();

    assert_eq!(launches_of(&f, &task.id, "codex").len(), 1);
    assert_eq!(resumes(&f, &task.id).len(), 1);
}

#[test]
fn a_pick_wins_over_the_stages_own_agent_until_the_stage_starts_anew() {
    let mut f = Fixture::new();
    let task = failed_docs(&f);

    let after = start(&f, &task.id, "claude-code");

    assert_eq!(after.state, TaskState::Running);
    let script = f.launch_script(&task.id, "7");
    assert!(script.starts_with("claude "), "{script}");
    assert!(!script.contains("gpt-5"), "{script}");
    let last = payloads_of(&f, &task.id, "agent.launched").pop().unwrap();
    assert_eq!(last["stage"], "write-docs");

    // It comes back after a restart too.
    let payload = json!({ "stage": "write-docs", "sessionId": "s-7" });
    ev(&f, &task.id, "agent", "agent.finished", payload);
    f.terminals.close(&task.id);
    f.runner.stop();
    f.runner = f.make_runner(None);
    f.runner.start();
    resume(&f, &task.id, json!({ "stage": "write-docs" }));
    assert!(script_has(&f, &task.id, "7", "--resume 's-7'"));

    let picked = f.ptys().pop().unwrap();
    picked.set_program(Some("node"));
    report(&f, &task.id, "7");
    f.settle();
    act_to(&f, &task.id, StageAction::Reopen, Some("write-docs"), None);

    assert!(picked.killed());
    let script = f.launch_script(&task.id, "7");
    assert!(script.starts_with("codex "), "{script}");
    assert!(script.contains("'--model' 'gpt-5'"), "{script}");
}

/// Start agent with no pick, as Restart agent and `natamux agent start` send it.
#[test]
fn with_no_agent_named_a_failed_stage_goes_on_with_its_own() {
    let f = Fixture::new();
    let task = failed_docs(&f);
    let codex = f.ptys().pop().unwrap();
    codex.set_program(Some("node"));

    let after = start(&f, &task.id, Pick::default());

    assert_eq!(after.state, TaskState::Running);
    assert!(!codex.killed());
    assert_eq!(resumes(&f, &task.id), [json!({ "stage": "write-docs" })]);
    assert_eq!(launches_of(&f, &task.id, "codex").len(), 1);
}

#[test]
fn a_pick_takes_over_a_stage_that_is_idle_or_waits_for_input() {
    for (kind, state) in [
        ("agent.finished", TaskState::Idle),
        ("agent.asked", TaskState::NeedsInput),
    ] {
        let f = Fixture::new();
        let task = spec(&f);
        let payload = json!({ "stage": "spec", "sessionId": "s-1" });
        ev(&f, &task.id, "agent", kind, payload);
        assert_eq!(f.task(&task.id).state, state);

        // The same agent has Resume.
        start(&f, &task.id, "claude-code");
        assert_eq!(f.task(&task.id).state, state);
        assert!(!f.pty(0).killed(), "{kind}");
        assert!(resumes(&f, &task.id).is_empty(), "{kind}");

        let after = start(&f, &task.id, "codex");
        assert_eq!(after.state, TaskState::Running, "{kind}");
        assert!(f.pty(0).killed(), "{kind}");
        let script = f.launch_script(&task.id, "1");
        assert!(script.starts_with("codex "), "{kind}: {script}");
    }
}

#[test]
fn keeps_the_picked_agent_that_a_person_started_in_the_terminal() {
    let f = Fixture::new();
    let task = spec(&f);
    let payload = json!({ "stage": "spec", "sessionId": "s-1" });
    ev(&f, &task.id, "agent", "agent.finished", payload);
    f.pty(0).state().command_lines = Some(vec!["node /usr/local/bin/codex".into()]);

    start(&f, &task.id, "codex");

    assert!(!f.pty(0).killed());
    assert!(launches_of(&f, &task.id, "codex").is_empty());
}

#[test]
fn a_pick_for_one_stage_of_a_group_leaves_the_other_with_its_agent() {
    let f = Fixture::new();
    let task = f.implementing("build");
    for (stage, session) in [("implement", "s-1"), ("test-spec", "s-2")] {
        let payload = json!({ "stage": stage, "sessionId": session });
        ev(&f, &task.id, "agent", "agent.failed", payload);
    }
    f.terminals.close(&task.id);

    let pick = Pick {
        agent: Some("codex"),
        stage: Some("test-spec"),
    };
    let after = start(&f, &task.id, pick);

    let running = json!({ "implement": "running", "test-spec": "running" });
    assert_eq!(lanes_of(&f, &task.id), running);
    assert!(f.launch_script(&task.id, "2").starts_with("codex "));
    assert!(script_has(&f, &task.id, "1", "--resume 's-1'"));
    assert_eq!(after.agent.as_deref(), Some("claude-code"));
}
