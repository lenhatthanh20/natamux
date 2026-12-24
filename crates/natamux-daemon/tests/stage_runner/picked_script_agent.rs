//! An agent that is a shell script has only a shell in front, as a terminal with no agent has. It
//! ends before another agent starts in its terminal, too.

use natamux_daemon::stages::picked_agent::{OTHER_AGENT_NOTE, Pick};
use natamux_daemon::stages::shells::LAUNCH_GRACE_MS;
use natamux_proto::tasks::task::{Task, TaskState};
use natamux_stages::actions::StageAction;
use serde_json::json;

use crate::context::{act_to, launches_of, payloads_of, report};
use crate::picked_agent::{failed_docs, spec, start};
use crate::resume_helpers::{ev, lanes_of};
use crate::{FakePty, Fixture};

/// `program`, a shell, is in front, and the processes of the terminal are `lines`.
fn shell_in_front(f: &Fixture, pty: &FakePty, program: &str, lines: &[&str]) {
    pty.set_program(Some(program));
    pty.state().command_lines = Some(lines.iter().map(|line| line.to_string()).collect());
    f.advance(LAUNCH_GRACE_MS + 1);
}

/// Claude Code ended its turn in the spec.
fn idle_spec(f: &Fixture) -> Task {
    let task = spec(f);
    let payload = json!({ "stage": "spec", "sessionId": "s-1" });
    ev(f, &task.id, "agent", "agent.finished", payload);
    task
}

// The launch line was typed into the script, and the card said Running with no agent.
#[test]
fn a_pick_ends_an_agent_that_is_a_shell_script() {
    let f = Fixture::new();
    let task = idle_spec(&f);
    let old = f.pty(0);
    shell_in_front(&f, &old, "bash", &["sh /opt/tools/codex"]);
    let written = old.written();

    let after = start(&f, &task.id, "claude-code");

    assert_eq!(after.state, TaskState::Running);
    assert!(old.killed());
    assert_eq!(old.written(), written);
    let script = f.launch_script(&task.id, "1");
    assert!(script.starts_with("claude "), "{script}");
    assert!(script.contains(OTHER_AGENT_NOTE), "{script}");
}

#[test]
fn the_start_of_a_stage_with_its_own_agent_ends_one_that_is_a_shell_script() {
    let f = Fixture::new();
    let task = failed_docs(&f);
    start(&f, &task.id, "claude-code");
    let old = f.ptys().pop().unwrap();
    old.set_program(Some("node"));
    report(&f, &task.id, "7");
    f.settle();
    shell_in_front(&f, &old, "bash", &["sh /opt/tools/claude"]);
    let written = old.written();

    act_to(&f, &task.id, StageAction::Reopen, Some("write-docs"), None);

    assert!(old.killed());
    assert_eq!(old.written(), written);
    let script = f.launch_script(&task.id, "7");
    assert!(script.starts_with("codex "), "{script}");
}

#[test]
fn a_pick_keeps_the_shell_of_an_agent_that_is_gone() {
    let f = Fixture::new();
    let task = idle_spec(&f);
    shell_in_front(&f, &f.pty(0), "zsh", &[]);

    let after = start(&f, &task.id, "codex");

    assert_eq!(after.state, TaskState::Running);
    assert!(!f.pty(0).killed());
    assert!(f.launch_script(&task.id, "1").starts_with("codex "));
}

// Start agent with no new pick typed the launch line into the script too (T-0519 K1).
#[test]
fn a_start_with_no_new_pick_ends_an_agent_that_is_a_shell_script() {
    let own = Pick::from("claude-code");
    for (pick, script) in [
        (Pick::default(), "sh /opt/tools/codex"),
        (Pick::default(), "sh /opt/tools/claude"),
        (own, "sh /opt/tools/claude"),
    ] {
        let f = Fixture::new();
        let task = idle_spec(&f);
        let old = f.pty(0);
        shell_in_front(&f, &old, "bash", &[script]);
        let written = old.written();

        let after = start(&f, &task.id, pick);

        assert_eq!(after.state, TaskState::Running, "{script}");
        assert!(old.killed(), "{script}");
        assert_eq!(old.written(), written, "{script}");
        assert_eq!(f.terminals.list(&task.id), ["1"], "{script}");
        assert_eq!(launches_of(&f, &task.id, "claude-code").len(), 2);
        let line = f.launch_script(&task.id, "1");
        assert!(line.starts_with("claude "), "{line}");
        assert!(line.contains("--resume 's-1'"), "{line}");
    }
}

#[test]
fn a_start_with_a_prompt_ends_an_agent_that_is_a_shell_script() {
    let f = Fixture::new();
    let task = idle_spec(&f);
    let old = f.pty(0);
    shell_in_front(&f, &old, "bash", &["sh /opt/tools/codex"]);
    let written = old.written();

    let run = &f.runner.run;
    run.start_by_hand(&task.id, Pick::default(), Some("Add a test"), None)
        .unwrap();
    f.settle();

    assert!(old.killed());
    assert_eq!(old.written(), written);
    let line = f.launch_script(&task.id, "1");
    assert!(line.starts_with("claude "), "{line}");
    assert!(line.contains("Add a test"), "{line}");
}

// The script beside the picked stage ended too, and the prompt went to its terminal.
#[test]
fn a_pick_for_one_stage_of_a_group_leaves_a_script_agent_beside_it() {
    for prompt in [None, Some("Add a test")] {
        let f = Fixture::new();
        let task = f.implementing("build");
        let id = task.id.as_str();
        let in_terminal = |name: &str| {
            let mut ptys = f.ptys().into_iter();
            let found = ptys.find(|pty| pty.env("NATAMUX_TERMINAL").as_deref() == Some(name));
            found.unwrap()
        };
        let (picked, beside) = (in_terminal("2"), in_terminal("1"));
        picked.set_program(Some("node"));
        for (stage, session) in [("implement", "s-1"), ("test-spec", "s-2")] {
            let payload = json!({ "stage": stage, "sessionId": session });
            ev(&f, id, "agent", "agent.finished", payload);
        }
        shell_in_front(&f, &beside, "bash", &["sh /opt/tools/claude"]);
        let written = beside.written();
        let pick = Pick {
            agent: Some("codex"),
            stage: Some("test-spec"),
        };

        let run = &f.runner.run;
        run.start_by_hand(id, pick, prompt, None).unwrap();
        f.settle();

        let lanes = json!({ "implement": "idle", "test-spec": "running" });
        assert_eq!(lanes_of(&f, id), lanes, "{prompt:?}");
        assert!(picked.killed() && !beside.killed(), "{prompt:?}");
        assert_eq!(beside.written(), written, "{prompt:?}");
        assert!(f.launch_script(id, "2").starts_with("codex "));
        assert_eq!(launches_of(&f, id, "codex").len(), 1, "{prompt:?}");
        let messages = payloads_of(&f, id, "task.messaged");
        assert_eq!(messages.len(), usize::from(prompt.is_some()));
        assert!(messages.iter().all(|message| message["terminal"] == "2"));
    }
}
