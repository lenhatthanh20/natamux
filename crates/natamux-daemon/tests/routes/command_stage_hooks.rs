//! T-0512: a testing stage with a command is pinned to Terminal 1, but its command runs in a
//! terminal of its own. Hooks of the task's agent in Terminal 1 must not move the task, and the
//! script's ticketed pass must still go through.

use hyper::Method;
use natamux_proto::tasks::task::TaskState;
use serde_json::{Value, json};

use crate::server::{TOKEN, TestDaemon, bare};

const TERMINAL_1: [(&str, &str); 2] = [("x-natamux-task", "T-0001"), ("x-natamux-terminal", "1")];

/// A task at the testing stage of `stages`, running. The stage runner is off, so the state is
/// set by hand.
async fn at_testing(name: &str, stages: Value) -> TestDaemon {
    let d = bare(name).await;
    // A save by the user: the daemon sees a written file only a second later, and the save also
    // approves the commands (repo trust).
    let body = json!({ "stages": stages });
    let (status, answer) = d
        .send(Method::PUT, "/repos/default/settings", Some(TOKEN), &body)
        .await;
    assert_eq!(status, 200, "{answer}");
    d.make_task("Example").await;
    d.give_workspace("T-0001");
    let body = json!({
        "source": "human", "type": "state.overridden",
        "payload": { "to": "running", "stage": "testing" },
    });
    let (status, answer) = d
        .send(Method::POST, "/tasks/T-0001/events", Some(TOKEN), &body)
        .await;
    assert_eq!(status, 200, "{answer}");
    d
}

/// An agent stage, a testing stage with a command (no `ownShell`), then an agent stage. The
/// stage after the context stage must be an agent stage.
async fn at_command_stage() -> TestDaemon {
    let stages = json!([
        { "id": "context", "kind": "context", "gate": "auto" },
        { "id": "implement", "kind": "agent", "gate": "auto" },
        { "id": "testing", "kind": "testing", "gate": "auto", "command": "make test" },
        { "id": "release", "kind": "agent", "gate": "auto" },
    ]);
    at_testing("command-stage-hooks", stages).await
}

async fn task_of(d: &TestDaemon) -> Value {
    let (_, body) = d.call(Method::GET, "/tasks/T-0001", Some(TOKEN)).await;
    body["task"].clone()
}

async fn hook(d: &TestDaemon, payload: Value) {
    let (status, _) = d
        .hook("claude-code", "", &TERMINAL_1, Some(TOKEN), &payload)
        .await;
    assert_eq!(status, 200);
}

fn shell_of_terminal_1(d: &TestDaemon) -> Option<TaskState> {
    d.daemon.state.hooks.shell_state("T-0001", "1")
}

/// `natamux stage pass` as the script of `stage` sends it, with its ticket.
async fn pass_with(d: &TestDaemon, stage: &str, ticket: &str) -> (u16, String) {
    let agent_token = d.agent_token("T-0001");
    let body = json!({ "action": "pass", "stage": stage });
    let headers = [("x-natamux-stage-ticket", ticket)];
    let path = "/tasks/T-0001/stage";
    let (status, _, answer) = d
        .exchange_with(
            Method::POST,
            path,
            Some(&agent_token),
            &headers,
            Some(&body),
        )
        .await;
    (status, String::from_utf8_lossy(&answer).into_owned())
}

#[tokio::test(flavor = "multi_thread")]
async fn hooks_from_terminal_1_leave_a_command_stage_alone() {
    let d = at_command_stage().await;

    // The shell of Terminal 1 gets its own state, as an agent on no stage.
    hook(&d, json!({ "hook_event_name": "Stop" })).await;
    assert_eq!(shell_of_terminal_1(&d), Some(TaskState::Idle));
    hook(&d, json!({ "hook_event_name": "PermissionRequest" })).await;
    assert_eq!(shell_of_terminal_1(&d), Some(TaskState::NeedsInput));
    let edit = json!({
        "hook_event_name": "PreToolUse", "tool_name": "Edit", "tool_input": { "file_path": "a.ts" },
    });
    hook(&d, edit).await;
    assert_eq!(shell_of_terminal_1(&d), Some(TaskState::Running));

    let task = task_of(&d).await;
    assert_eq!(task["stage"], "testing", "{task}");
    assert_eq!(task["state"], "running", "{task}");
    let moving = ["agent.finished", "agent.asked", "agent.resumed"];
    let events = d.events_of("T-0001").await;
    let moved: Vec<_> = events
        .iter()
        .filter(|(kind, _)| moving.contains(&kind.as_str()))
        .collect();
    assert!(moved.is_empty(), "{moved:?}");

    // The script's report still goes through with its ticket.
    let tickets = &d.daemon.state.stages.run.options.stage_tickets;
    let ticket = tickets.issue("T-0001", "testing");
    let (status, answer) = pass_with(&d, "testing", &ticket).await;
    assert_eq!(status, 200, "{answer}");
    assert_eq!(task_of(&d).await["stage"], "release");
}

/// The ticket the launcher wrote into the script of the command stage `stage`.
/// Unix only: the launcher writes no stage-command script on Windows.
#[cfg(unix)]
fn ticket_in_script(d: &TestDaemon, stage: &str) -> String {
    let script = d.root.join("data/stage-command-T-0001.sh");
    let text = std::fs::read_to_string(&script).unwrap();
    let line = text
        .lines()
        .find(|line| line.contains(&format!("stage pass T-0001 --stage {stage}")))
        .unwrap_or_else(|| panic!("no pass line in {text}"));
    let word = line.split_whitespace().next().unwrap();
    word.split_once('=').unwrap().1.to_string()
}

// C8 / AC 7: the accepted pass starts the next command stage, which issues a new ticket while
// the report is applied. Spending the old ticket must keep the new one.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn an_accepted_pass_keeps_the_ticket_of_the_next_command_stage() {
    let stages = json!([
        { "id": "context", "kind": "context", "gate": "auto" },
        { "id": "implement", "kind": "agent", "gate": "auto" },
        { "id": "testing", "kind": "testing", "gate": "auto", "command": "make test" },
        { "id": "lint", "kind": "testing", "gate": "auto", "command": "make lint" },
        { "id": "release", "kind": "agent", "gate": "auto" },
    ]);
    let d = at_testing("command-stage-next-ticket", stages).await;
    d.start_runner();
    tokio::task::block_in_place(|| d.daemon.state.stages.settle());

    let tickets = &d.daemon.state.stages.run.options.stage_tickets;
    let old = tickets.issue("T-0001", "testing");
    let (status, answer) = pass_with(&d, "testing", &old).await;
    assert_eq!(status, 200, "{answer}");
    tokio::task::block_in_place(|| d.daemon.state.stages.settle());

    let task = task_of(&d).await;
    assert_eq!(task["stage"], "lint", "{task}");
    let new = ticket_in_script(&d, "lint");
    assert_ne!(new, old);
    assert!(tickets.holds("T-0001", "lint", &new));
    assert_eq!(pass_with(&d, "testing", &old).await.0, 403);
    let (status, answer) = pass_with(&d, "lint", &new).await;
    assert_eq!(status, 200, "{answer}");
}
