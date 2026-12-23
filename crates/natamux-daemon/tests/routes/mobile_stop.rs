//! The phone stops the turn of a working Codex with one Esc, and only while its hooks say that the
//! turn goes on.

use serde_json::{Value, json};

use crate::mobile::{Phone, pair, turn_on};
use crate::server::{TOKEN, TestDaemon, daemon};
use crate::socket::Socket;

const TERMINAL_1: [(&str, &str); 2] = [("x-natamux-task", "T-0001"), ("x-natamux-terminal", "1")];
const PATH: &str = "/tasks/T-0001/interrupt";

/// T-0001, running, with `program` in Terminal 1, and a paired phone. The socket keeps the shell.
async fn running(name: &str, program: &str) -> (TestDaemon, Phone, String, Socket) {
    let d = daemon(name, true).await;
    let phone = turn_on(&d).await;
    let (token, _) = pair(&d, &phone).await;
    let mut desk = d.open("cols=80&rows=24").await;
    desk.until(|socket| socket.replayed()).await;
    d.ptys()[0].set_program(program);
    d.ptys()[0].set_commands(&[program]);
    (d, phone, token, desk)
}

async fn hook(d: &TestDaemon, agent: &str, event: &str) {
    let body = json!({
        "hook_event_name": event, "session_id": "s-1", "transcript_path": "/none/s-1.jsonl",
    });
    let (status, answer) = d.hook(agent, "", &TERMINAL_1, Some(TOKEN), &body).await;
    assert_eq!(status, 200, "{event}: {answer}");
}

async fn terminal_1(phone: &Phone, token: &str) -> Value {
    let task = phone.get("/tasks/T-0001", token).await.json();
    task["terminals"][0].clone()
}

async fn stop(phone: &Phone, token: &str) -> u16 {
    let body = json!({ "terminal": "1" });
    phone.post(PATH, token, &body).await.status
}

/// The result of each `interrupt` line of the audit log.
fn audited(d: &TestDaemon) -> Vec<String> {
    let audit = std::fs::read_to_string(d.root.join("data/mobile/audit.log")).unwrap_or_default();
    audit
        .lines()
        .filter(|line| line.contains(" interrupt device="))
        .filter_map(|line| line.split_once("task=T-0001 len=- result="))
        .map(|(_, result)| result.to_string())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn stop_sends_one_esc_to_a_working_codex_and_its_hook_ends_the_turn() {
    let (d, phone, token, _desk) = running("mobile-stop-codex", "codex").await;
    // The task runs, but no hook says that a turn goes on.
    assert_eq!(terminal_1(&phone, &token).await["stop"], false);
    assert_eq!(stop(&phone, &token).await, 409);

    hook(&d, "codex", "UserPromptSubmit").await;
    let shown = terminal_1(&phone, &token).await;
    assert_eq!(shown["stop"], true, "{shown}");
    assert_eq!(stop(&phone, &token).await, 200);
    assert_eq!(d.ptys()[0].written(), ["\x1b"]);
    // Sent is not stopped: only the hook says so.
    assert_eq!(terminal_1(&phone, &token).await["stop"], true);

    hook(&d, "codex", "Interrupt").await;
    let shown = terminal_1(&phone, &token).await;
    assert_eq!(shown["stop"], false, "{shown}");
    assert_eq!(shown["group"], "idle", "{shown}");
    assert_eq!(stop(&phone, &token).await, 409);
    assert_eq!(d.ptys()[0].written(), ["\x1b"]);
    assert_eq!(audited(&d), ["refused", "ok", "refused"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_codex_that_waits_for_the_user_or_has_quit_gets_no_esc() {
    let (d, phone, token, _desk) = running("mobile-stop-asks", "codex").await;
    hook(&d, "codex", "UserPromptSubmit").await;
    // Esc would reject what it asks.
    hook(&d, "codex", "PermissionRequest").await;
    let shown = terminal_1(&phone, &token).await;
    assert_eq!(shown["group"], "needs-you", "{shown}");
    assert_eq!(shown["stop"], false, "{shown}");
    assert_eq!(stop(&phone, &token).await, 409);

    // Its turn is open in the hooks, but only the shell is left.
    hook(&d, "codex", "UserPromptSubmit").await;
    assert_eq!(terminal_1(&phone, &token).await["stop"], true);
    d.ptys()[0].set_program("bash");
    d.ptys()[0].set_commands(&["-bash"]);
    assert_eq!(stop(&phone, &token).await, 409);
    assert!(d.ptys()[0].written().is_empty());
}

// The button is for Codex for now: a Claude Code before 2.1.335 sends no hook on Esc, so the task
// would go on as running.
#[tokio::test(flavor = "multi_thread")]
async fn another_agent_cannot_be_stopped() {
    let (d, phone, token, _desk) = running("mobile-stop-claude", "claude").await;
    hook(&d, "claude-code", "UserPromptSubmit").await;
    let shown = terminal_1(&phone, &token).await;
    assert_eq!(shown["agent"], "claude-code", "{shown}");
    assert_eq!(shown["group"], "working", "{shown}");
    assert_eq!(shown["stop"], false, "{shown}");
    assert_eq!(stop(&phone, &token).await, 409);
    assert!(d.ptys()[0].written().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bad_stop_is_refused() {
    let (d, phone, token, _desk) = running("mobile-stop-bad", "codex").await;
    hook(&d, "codex", "UserPromptSubmit").await;
    let odd = json!({ "terminal": "x!" });
    assert_eq!(phone.post(PATH, &token, &odd).await.status, 400);
    let closed = json!({ "terminal": "9" });
    assert_eq!(phone.post(PATH, &token, &closed).await.status, 409);
    assert_eq!(audited(&d), ["refused", "refused"]);
    let main = json!({ "terminal": "1" });
    let unknown = phone.post("/tasks/T-9999/interrupt", &token, &main).await;
    assert_eq!(unknown.status, 404);
    // No device: 401 and no line.
    let stranger = phone.post(PATH, "not-a-token", &main).await;
    assert_eq!(stranger.status, 401);
    assert_eq!(audited(&d).len(), 2);
    assert!(d.ptys()[0].written().is_empty());
}
