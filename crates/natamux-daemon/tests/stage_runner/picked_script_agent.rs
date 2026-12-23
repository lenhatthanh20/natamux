//! An agent that is a shell script has only a shell in front, as a terminal with no agent has. It
//! ends before another agent starts in its terminal, too.

use natamux_daemon::stages::picked_agent::OTHER_AGENT_NOTE;
use natamux_daemon::stages::shells::LAUNCH_GRACE_MS;
use natamux_proto::tasks::task::{Task, TaskState};
use natamux_stages::actions::StageAction;
use serde_json::json;

use crate::context::{act_to, report};
use crate::picked_agent::{failed_docs, spec, start};
use crate::resume_helpers::ev;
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
