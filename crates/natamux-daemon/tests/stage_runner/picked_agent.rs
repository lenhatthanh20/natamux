//! The agent a person picks for a stage that stopped takes the place of the one before it.

use natamux_daemon::shared::event_bus::DaemonMessage;
use natamux_daemon::stages::act::StageActionInput;
use natamux_daemon::stages::picked_agent::{OTHER_AGENT_NOTE, Pick};
use natamux_daemon::stages::shells::LAUNCH_GRACE_MS;
use natamux_proto::tasks::task::{Task, TaskState};
use natamux_stages::actions::StageAction;
use serde_json::{Value, json};

use crate::context::{act_to, launches_of, payloads_of, report};
use crate::kept_shell::docs_pipeline;
use crate::resume_helpers::{ev, lanes_of, resume, script_has};
use crate::running_agent_prompt::failed_spec;
use crate::shells_come_back::{restart, shell};
use crate::{FakePty, Fixture};

pub(crate) fn start<'a>(f: &Fixture, id: &str, pick: impl Into<Pick<'a>>) -> Task {
    let run = &f.runner.run;
    run.start_by_hand(id, pick, None, None).unwrap();
    f.settle();
    f.task(id)
}

fn resumes(f: &Fixture, id: &str) -> Vec<Value> {
    payloads_of(f, id, "agent.resumed")
}

/// Claude Code works on the spec in Terminal 1.
pub(crate) fn spec(f: &Fixture) -> Task {
    let made = f.created(json!({ "title": "Export tasks", "agent": "claude-code" }));
    let task = f.with_workspace(&made.id);
    f.pty(0).set_program(Some("node"));
    task
}

/// Codex, the agent of Write docs, failed in Terminal 7.
pub(crate) fn failed_docs(f: &Fixture) -> Task {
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

// The pick was ignored: Natamux had started Claude Code last, so it looked like the same agent.
#[test]
fn a_pick_takes_over_from_another_agent_that_a_person_started_by_hand() {
    for kind in ["agent.finished", "agent.failed"] {
        let f = Fixture::new();
        let task = spec(&f);
        let payload = json!({ "stage": "spec", "sessionId": "s-1" });
        ev(&f, &task.id, "agent", kind, payload);
        f.pty(0).state().command_lines = Some(vec!["node /usr/local/bin/codex".into()]);

        let after = start(&f, &task.id, "claude-code");

        assert_eq!(after.state, TaskState::Running, "{kind}");
        assert!(f.pty(0).killed(), "{kind}");
        let script = f.launch_script(&task.id, "1");
        assert!(script.starts_with("claude "), "{kind}: {script}");
        assert!(script.contains("--resume 's-1'"), "{kind}: {script}");
        assert!(script.contains(OTHER_AGENT_NOTE), "{kind}: {script}");
        assert_eq!(launches_of(&f, &task.id, "claude-code").len(), 2, "{kind}");
    }
}

// Its hooks name no agent, so its session read as the one of Claude Code.
#[test]
fn a_pick_does_not_resume_the_session_of_the_agent_started_by_hand() {
    let mut f = Fixture::new();
    let task = spec(&f);
    let session = |id: &str| json!({ "stage": "spec", "sessionId": id });
    ev(&f, &task.id, "agent", "agent.finished", session("s-1"));
    let open = [shell("1", Some("claude-code"), Some("s-1"))];
    let shells = restart(&mut f, &task.id, &open);
    f.runner.run.resume_agents();
    f.settle();
    let pty = f.ptys().pop().unwrap();
    pty.set_program(Some("node"));
    pty.state().command_lines = Some(vec!["node /usr/local/bin/codex".into()]);
    shells.note_session(&task.id, "1", "codex", "x-1");
    ev(&f, &task.id, "agent", "agent.resumed", session("x-1"));
    ev(&f, &task.id, "agent", "agent.finished", session("x-1"));

    start(&f, &task.id, "claude-code");

    assert!(pty.killed());
    let script = f.launch_script(&task.id, "1");
    assert!(script.contains("--resume 's-1'"), "{script}");
}

// The second start waited only for the stage that was resumed last, and launched the other again.
#[test]
fn a_second_start_waits_for_each_stage_that_the_first_one_resumed() {
    let f = Fixture::new();
    let task = f.implementing("build");
    for stage in ["implement", "test-spec"] {
        let payload = json!({ "stage": stage, "sessionId": "s-1" });
        ev(&f, &task.id, "agent", "agent.failed", payload);
    }
    f.terminals.close(&task.id);
    // Test spec is resumed first. Its shell takes longer to start.
    f.fail_spawn(|_, terminal| {
        if terminal == "2" {
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
        false
    });

    let run = &f.runner.run;
    run.start_by_hand(&task.id, "codex", None, None).unwrap();
    run.start_by_hand(&task.id, "codex", None, None).unwrap();
    f.settle();

    let running = json!({ "implement": "running", "test-spec": "running" });
    assert_eq!(lanes_of(&f, &task.id), running);
    assert_eq!(launches_of(&f, &task.id, "codex").len(), 2);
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

/// Codex, picked for the failed Implement of the group, reported it done in Terminal 1.
fn codex_implemented(f: &Fixture) -> (Task, FakePty) {
    let task = f.implementing("build");
    for pty in f.ptys() {
        pty.set_program(Some("node"));
    }
    let payload = json!({ "stage": "implement", "sessionId": "s-1" });
    ev(f, &task.id, "agent", "agent.failed", payload);
    let pick = Pick {
        agent: Some("codex"),
        stage: Some("implement"),
    };
    let after = start(f, &task.id, pick);
    assert_eq!(after.agent.as_deref(), Some("claude-code"));
    assert!(f.launch_script(&task.id, "1").starts_with("codex "));
    let codex = f.ptys().pop().unwrap();
    codex.set_program(Some("node"));
    report(f, &task.id, "1");
    f.settle();
    assert_eq!(f.task(&task.id).lanes["implement"], "done");
    assert!(!codex.killed());
    (task, codex)
}

// The next stage got its prompt pasted into the agent that was picked for the group's stage.
#[test]
fn the_stage_after_a_group_starts_the_task_agent_not_the_picked_one() {
    let f = Fixture::new();
    let (task, codex) = codex_implemented(&f);

    let test_spec = StageActionInput {
        stage: Some("test-spec".into()),
        ..StageActionInput::default()
    };
    let run = &f.runner.run;
    run.act(&task.id, StageAction::Skip, &test_spec).unwrap();
    f.settle();

    assert_eq!(f.task(&task.id).stage, "testing");
    assert!(codex.killed());
    let script = f.launch_script(&task.id, "1");
    assert!(script.starts_with("claude "), "{script}");
}

#[test]
fn a_stage_of_a_group_sent_back_starts_the_task_agent_not_the_picked_one() {
    let f = Fixture::new();
    let (task, codex) = codex_implemented(&f);

    let reason = Some("Fix the export");
    act_to(&f, &task.id, StageAction::Reopen, Some("implement"), reason);

    assert_eq!(f.task(&task.id).lanes["implement"], "running");
    assert!(codex.killed());
    let script = f.launch_script(&task.id, "1");
    assert!(script.starts_with("claude "), "{script}");
    assert!(script.contains("Fix the export"), "{script}");
}

/// The agent in this shell quit: only the shell is left.
fn quits(f: &Fixture, pty: &FakePty) {
    pty.set_program(Some("zsh"));
    f.advance(LAUNCH_GRACE_MS + 1);
}

// The pick was only in the log of the launch: Claude Code took over again after a restart.
#[test]
fn a_pick_for_a_group_stage_at_work_whose_agent_is_gone_stands_after_a_restart() {
    let mut f = Fixture::new();
    let task = f.implementing("build");
    f.pty(0).set_program(Some("node"));
    quits(&f, &f.pty(1));

    let after = start(&f, &task.id, "codex");

    assert_eq!(after.agent.as_deref(), Some("claude-code"));
    assert!(f.launch_script(&task.id, "1").starts_with("codex "));
    assert!(resumes(&f, &task.id).is_empty());

    let payload = json!({ "stage": "implement", "sessionId": "x-1" });
    ev(&f, &task.id, "agent", "agent.finished", payload);
    let open = [
        shell("1", Some("codex"), Some("x-1")),
        shell("2", Some("claude-code"), Some("s-2")),
    ];
    restart(&mut f, &task.id, &open);
    f.runner.run.resume_agents();
    f.settle();

    let script = f.launch_script(&task.id, "1");
    assert!(script.starts_with("codex resume "), "{script}");
    assert!(script.contains("'x-1'"), "{script}");
    let mut claude = launches_of(&f, &task.id, "claude-code");
    claude.retain(|launch| launch["terminal"] == "1");
    assert_eq!(claude.len(), 1, "{claude:?}");
}

#[test]
fn a_pick_for_a_stage_at_work_with_its_own_agent_stands_for_the_round() {
    let mut f = Fixture::new();
    docs_pipeline(&f, Some("--model gpt-5"), false);
    let task = f.implementing("implement");
    report(&f, &task.id, "1");
    f.settle();
    let pty = f.ptys().pop().unwrap();
    quits(&f, &pty);

    start(&f, &task.id, "claude-code");

    let script = f.launch_script(&task.id, "7");
    assert!(script.starts_with("claude "), "{script}");
    let payload = json!({ "stage": "write-docs", "sessionId": "s-7" });
    ev(&f, &task.id, "agent", "agent.finished", payload);

    // Restart agent names none.
    quits(&f, &pty);
    start(&f, &task.id, Pick::default());
    let script = f.launch_script(&task.id, "7");
    assert!(script.contains("--resume 's-7'"), "{script}");
    assert!(!script.contains("gpt-5"), "{script}");

    let open = [shell("7", Some("claude-code"), Some("s-8"))];
    restart(&mut f, &task.id, &open);
    f.runner.run.resume_agents();
    f.settle();
    let script = f.launch_script(&task.id, "7");
    assert!(script.contains("--resume 's-8'"), "{script}");
    assert_eq!(launches_of(&f, &task.id, "codex").len(), 1);
}

/// Regression test: the call answered as if Codex had started, and Claude Code went on.
#[test]
fn a_pick_for_a_stage_that_went_on_meanwhile_says_that_its_agent_did_not_start() {
    let f = Fixture::new();
    let task = f.implementing("build");
    for stage in ["implement", "test-spec"] {
        let failed = json!({ "stage": stage, "sessionId": "s-1" });
        ev(&f, &task.id, "agent", "agent.failed", failed);
    }
    // The planned resume of Implement comes in while the pick resumes Test spec.
    let (tasks, id) = (f.tasks.clone(), task.id.clone());
    f.bus.subscribe(move |message| {
        if let DaemonMessage::TaskUpdated { event, .. } = message
            && event.kind == "agent.resumed"
            && event.source == "human"
        {
            let payload = json!({ "stage": "implement" });
            let input = json!({ "source": "system", "type": "agent.resumed", "payload": payload });
            tasks.apply_event(&id, Some(&input)).unwrap();
        }
    });

    let run = &f.runner.run;
    let refused = run.start_by_hand(&task.id, "codex", None, None);
    f.settle();

    let why = refused.unwrap_err().to_string();
    let expected = "the implement stage went on already, so codex was not started";
    assert!(why.contains(expected), "{why}");
    assert_eq!(launches_of(&f, &task.id, "codex").len(), 1);
}
