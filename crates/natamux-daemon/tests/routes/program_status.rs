//! What Claude Code says of itself on its terminal, from the bytes of the shell to the state of the
//! task.

use std::time::Duration;

use natamux_daemon::agents::program_status::IDLE_QUIET_MS;
use natamux_daemon::agents::runner::OwnAgent;
use natamux_proto::tasks::task::TaskState;
use serde_json::json;

use crate::server::{TOKEN, TestDaemon, daemon};
use crate::socket::eventually;

const TERMINAL_1: [(&str, &str); 2] = [("x-natamux-task", "T-0001"), ("x-natamux-terminal", "1")];
const ASKS: &str = "\x1b[?u\x1b]7501;?\x07\x1b[c";
const ANSWER: &str = "\x1b]7501;?\x1b\\";
const IDLE: &str = "\x1b]7501;state=idle\x07";

async fn prompt(d: &TestDaemon) {
    let body = json!({ "hook_event_name": "UserPromptSubmit", "session_id": "s-1" });
    let (status, answer) = d
        .hook("claude-code", "", &TERMINAL_1, Some(TOKEN), &body)
        .await;
    assert_eq!(status, 200, "{answer}");
}

fn state(d: &TestDaemon) -> TaskState {
    d.daemon.state.tasks.get_task("T-0001").unwrap().state
}

#[tokio::test(flavor = "multi_thread")]
async fn claude_code_gets_its_answer_and_its_idle_report_ends_a_stopped_turn() {
    let d = daemon("program-status", true).await;
    let own = OwnAgent::default();
    let agents = &d.daemon.state.agents;
    agents
        .start("T-0001", "claude-code", None, Some("1"), None, &own)
        .unwrap();
    let shell = d.ptys()[0].clone();
    shell.set_program("claude");
    shell.set_commands(&["claude"]);

    // The pty echoes the answer, which reads as the question again: it gets no second answer.
    shell.emit(ASKS);
    let answers = || {
        let written = shell.written();
        written.iter().filter(|text| *text == ANSWER).count()
    };
    eventually(|| answers() == 1).await;

    prompt(&d).await;
    assert_eq!(state(&d), TaskState::Running);
    shell.emit(IDLE);
    tokio::time::sleep(Duration::from_millis(IDLE_QUIET_MS / 2)).await;
    assert_eq!(state(&d), TaskState::Running);
    tokio::time::sleep(Duration::from_millis(IDLE_QUIET_MS / 2)).await;
    eventually(|| state(&d) == TaskState::Idle).await;
    assert_eq!(answers(), 1);
}

/// Any program can print the bytes, such as `cat` of a file.
#[tokio::test(flavor = "multi_thread")]
async fn a_terminal_without_claude_code_gets_no_answer_and_its_report_changes_nothing() {
    let d = daemon("program-status-forged", true).await;
    let mut socket = d.open("cols=80&rows=24").await;
    socket.until(|socket| socket.replayed()).await;
    prompt(&d).await;
    let shell = d.ptys()[0].clone();
    shell.emit(ASKS);
    shell.emit(IDLE);
    tokio::time::sleep(Duration::from_millis(IDLE_QUIET_MS + 500)).await;
    assert_eq!(state(&d), TaskState::Running);
    assert!(shell.written().is_empty());
}
