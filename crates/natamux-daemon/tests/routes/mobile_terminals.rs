//! T-0485: the phone reads and answers any open terminal of a task, and gets styled rows.

use hyper::Method;
use natamux_daemon::terminals::types::DEFAULT_SIZE;
use serde_json::{Value, json};

use crate::mobile::{pair, turn_on};
use crate::server::{TOKEN, daemon, eventually};

/// The text of a screen answer: the runs of each line joined, one line a row.
pub(crate) fn screen_text(body: &Value) -> String {
    let line = |runs: &Value| -> String {
        let runs = runs.as_array().map(Vec::as_slice).unwrap_or_default();
        runs.iter().filter_map(|run| run["t"].as_str()).collect()
    };
    let lines = body["lines"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    lines.iter().map(line).collect::<Vec<_>>().join("\n")
}

#[tokio::test(flavor = "multi_thread")]
async fn the_screen_of_a_named_terminal_has_styles_and_a_rev() {
    let d = daemon("mobile-screen-2", true).await;
    let phone = turn_on(&d).await;
    let (token, _) = pair(&d, &phone).await;
    let mut first = d.open("cols=80&rows=24").await;
    first.until(|socket| socket.replayed()).await;
    let mut second = d.open("cols=80&rows=24&terminal=2").await;
    second.until(|socket| socket.replayed()).await;
    d.ptys()[1].emit("\x1b[31merror\x1b[0m: no such file\r\n");
    let path = "/tasks/T-0001/screen?terminal=2";
    let mut body = Value::Null;
    for _ in 0..50 {
        body = phone.get(path, &token).await.json();
        if screen_text(&body).contains("no such file") {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert_eq!(body["terminal"], "2");
    assert_eq!(
        body["lines"].as_array().unwrap().last(),
        Some(&json!([{ "t": "error", "fg": 1 }, { "t": ": no such file" }]))
    );
    assert!(body.get("text").is_none() && body.get("same").is_none());
    // The other terminal has its own screen, and is the one read when no name is given.
    let main = phone.get("/tasks/T-0001/screen", &token).await.json();
    assert_eq!(main["terminal"], "1");
    assert!(!screen_text(&main).contains("no such file"));

    // The same rev: no row is sent.
    let rev = body["rev"].as_str().unwrap().to_string();
    let same = phone.get(&format!("{path}&rev={rev}"), &token).await;
    assert_eq!(same.status, 200);
    assert_eq!(
        same.json(),
        json!({
            "terminal": "2", "rev": rev, "same": true,
            "size": { "cols": 80, "rows": 24, "alt": false },
            "max": 300,
        })
    );
    // New output: the old rev gets the rows again, under a new rev.
    d.ptys()[1].emit("more\r\n");
    let mut next = Value::Null;
    for _ in 0..50 {
        next = phone.get(&format!("{path}&rev={rev}"), &token).await.json();
        if next.get("lines").is_some() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert!(screen_text(&next).ends_with("more"), "{next}");
    assert_ne!(next["rev"], json!(rev));
    // A resize changes the rev too.
    let before = next["rev"].as_str().unwrap().to_string();
    let mut wide = d.open("cols=100&rows=30&terminal=2").await;
    wide.until(|socket| socket.replayed()).await;
    let resized = phone
        .get(&format!("{path}&rev={before}"), &token)
        .await
        .json();
    assert!(resized.get("lines").is_some(), "{resized}");
    assert!(resized["rev"].as_str().unwrap().ends_with("100x30"));

    // A bad name is refused; a shell that is not open is not found.
    for bad in ["x!", "0", "1&terminal=2"] {
        let answer = phone
            .get(&format!("/tasks/T-0001/screen?terminal={bad}"), &token)
            .await;
        assert_eq!(answer.status, 400, "{bad}");
        assert_eq!(answer.json()["error"], "invalid_request");
    }
    let closed = phone.get("/tasks/T-0001/screen?terminal=9", &token).await;
    assert_eq!(closed.status, 404);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_task_lists_its_open_terminals_with_what_runs_there() {
    let d = daemon("mobile-terminals", true).await;
    let phone = turn_on(&d).await;
    let (token, _) = pair(&d, &phone).await;
    let none = phone.get("/tasks/T-0001", &token).await.json();
    assert_eq!(none["terminals"], json!([]));
    let mut first = d.open("cols=80&rows=24").await;
    first.until(|socket| socket.replayed()).await;
    let mut second = d.open("cols=80&rows=24&terminal=2").await;
    second.until(|socket| socket.replayed()).await;
    d.ptys()[1].set_program("node");

    let task = phone.get("/tasks/T-0001", &token).await.json();
    let terminals = task["terminals"].as_array().unwrap();
    assert_eq!(terminals.len(), 2, "{task}");
    // A plain shell has no lane and no agent.
    assert_eq!(
        terminals[0],
        json!({
            "name": "1", "stage": null, "agent": null, "state": null, "group": "idle",
            "program": "bash",
        })
    );
    // With no list of its processes a program shows by its own name: a reply reaches it.
    assert_eq!(terminals[1]["name"], "2");
    assert_eq!(terminals[1]["agent"], "node");
    assert_eq!(terminals[1]["program"], "node");
    let group = terminals[1]["group"].as_str().unwrap();
    assert!(["needs-you", "working", "idle"].contains(&group), "{task}");
    assert!(task["files"].is_array());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reply_goes_to_the_terminal_it_names() {
    let d = daemon("mobile-reply-2", true).await;
    let phone = turn_on(&d).await;
    let (token, _) = pair(&d, &phone).await;
    let mut first = d.open("cols=80&rows=24").await;
    first.until(|socket| socket.replayed()).await;
    let mut second = d.open("cols=80&rows=24&terminal=2").await;
    second.until(|socket| socket.replayed()).await;
    d.ptys()[1].set_program("node");
    let reply = |text: &str, terminal: Value| json!({ "text": text, "terminal": terminal });
    let path = "/tasks/T-0001/reply";

    let bad = phone.post(path, &token, &reply("hello", json!("x!"))).await;
    assert_eq!(bad.status, 400);
    let number = phone.post(path, &token, &reply("hello", json!(2))).await;
    assert_eq!(number.status, 400);
    // Terminal 1 is a plain shell: a forced reply is refused, as before.
    let shell = phone.post(path, &token, &reply("hello", json!("1"))).await;
    assert_eq!(shell.status, 409);
    let closed = phone.post(path, &token, &reply("hello", json!("9"))).await;
    assert_eq!(closed.status, 409);
    assert!(d.ptys()[0].written().is_empty() && d.ptys()[1].written().is_empty());

    let sent = phone
        .post(path, &token, &reply("ANSWER-FOR-TWO", json!("2")))
        .await;
    assert_eq!(sent.status, 200);
    let agent = d.ptys()[1].clone();
    eventually(|| {
        let written = agent.written().join("");
        written.contains("ANSWER-FOR-TWO") && written.contains('\r')
    })
    .await;
    assert!(d.ptys()[0].written().is_empty());
}

// Regression: the page could not tell a new question of an agent on no stage from an older one.
#[tokio::test(flavor = "multi_thread")]
async fn an_agent_on_no_stage_that_asks_has_a_wait_and_takes_a_reply() {
    let d = daemon("mobile-terminal-wait", true).await;
    let phone = turn_on(&d).await;
    let (token, _) = pair(&d, &phone).await;
    let mut first = d.open("cols=80&rows=24").await;
    first.until(|socket| socket.replayed()).await;
    let mut second = d.open("cols=80&rows=24&terminal=2").await;
    second.until(|socket| socket.replayed()).await;
    for pty in d.ptys() {
        pty.set_program("claude");
        pty.set_commands(&["claude"]);
    }
    for (terminal, event) in [("1", "UserPromptSubmit"), ("2", "PermissionRequest")] {
        let headers = [
            ("x-natamux-task", "T-0001"),
            ("x-natamux-terminal", terminal),
        ];
        let body = json!({ "hook_event_name": event, "session_id": format!("s-{terminal}") });
        let (status, answer) = d
            .hook("claude-code", "", &headers, Some(TOKEN), &body)
            .await;
        assert_eq!(status, 200, "{event}: {answer}");
    }

    let task = phone.get("/tasks/T-0001", &token).await.json();
    let terminals = task["terminals"].as_array().unwrap();
    assert_eq!(terminals[0]["group"], "working", "{task}");
    assert_eq!(terminals[0].get("wait"), Some(&Value::Null), "{task}");
    assert_eq!(terminals[1]["group"], "needs-you", "{task}");
    assert!(terminals[1]["wait"].is_i64(), "{task}");
    assert!(task.get("question").is_none(), "{task}");

    let body = json!({ "text": "ANSWER-FOR-TWO", "terminal": "2" });
    let sent = phone.post("/tasks/T-0001/reply", &token, &body).await;
    assert_eq!(sent.status, 200);
    let agent = d.ptys()[1].clone();
    eventually(|| agent.written().join("").contains("ANSWER-FOR-TWO")).await;
    assert!(d.ptys()[0].written().is_empty());
}

// Regression (T-0515 M320): `sleep` in a plain shell opened the reply field, and the reply was
// typed into the shell.
#[cfg(not(windows))]
#[tokio::test(flavor = "multi_thread")]
async fn a_program_that_is_no_agent_takes_no_reply() {
    let d = daemon("mobile-reply-sleep", true).await;
    let phone = turn_on(&d).await;
    let (token, _) = pair(&d, &phone).await;
    let mut first = d.open("cols=80&rows=24").await;
    first.until(|socket| socket.replayed()).await;
    d.ptys()[0].set_program("sleep");
    d.ptys()[0].set_commands(&["sleep 100"]);

    let task = phone.get("/tasks/T-0001", &token).await.json();
    assert_eq!(task["terminals"][0]["agent"], Value::Null, "{task}");
    assert_eq!(task["terminals"][0]["program"], "sleep");
    let body = json!({ "text": "to shell" });
    let refused = phone.post("/tasks/T-0001/reply", &token, &body).await;
    assert_eq!(refused.status, 409);
    assert!(d.ptys()[0].written().is_empty());
}

// Regression (T-0515 M412): each phone and the parent could answer the same question.
#[tokio::test(flavor = "multi_thread")]
async fn the_second_answer_to_a_question_is_refused() {
    let d = daemon("mobile-answer-once", true).await;
    let phone = turn_on(&d).await;
    let (token, _) = pair(&d, &phone).await;
    let child = json!({ "title": "Child", "parentId": "T-0001" });
    let (status, made) = d.send(Method::POST, "/tasks", Some(TOKEN), &child).await;
    assert_eq!(status, 201, "{made}");
    let id = made["task"]["id"].as_str().unwrap().to_string();
    d.give_workspace(&id);
    let running = json!({
        "source": "human", "type": "state.overridden", "payload": { "to": "running" },
    });
    let path = format!("/tasks/{id}/events");
    let (status, moved) = d.send(Method::POST, &path, Some(TOKEN), &running).await;
    assert_eq!(status, 200, "{moved}");
    d.daemon
        .state
        .terminals
        .run(&id, "echo ready", "1", DEFAULT_SIZE)
        .unwrap();
    let agent = d.ptys().pop().unwrap();
    agent.set_program("node");
    let ask = json!({ "message": "Which size?", "escalate": true, "terminal": "1" });
    let path = format!("/tasks/{id}/questions");
    let (status, asked) = d.send(Method::POST, &path, Some(TOKEN), &ask).await;
    assert_eq!(status, 201, "{asked}");
    let question = asked["question"]["id"].clone();
    let task = phone.get(&format!("/tasks/{id}"), &token).await.json();
    assert_eq!(task["question"], question, "{task}");

    let path = format!("/tasks/{id}/reply");
    let reply = |text: &str| json!({ "text": text, "terminal": "1", "question": question });
    let first = phone.post(&path, &token, &reply("SIZE-ONE")).await;
    assert_eq!(first.status, 200);
    let second = phone.post(&path, &token, &reply("SIZE-FIVE")).await;
    assert_eq!(second.status, 409);
    assert_eq!(second.json()["error"], "answered");
    let late = json!({ "question": question, "answer": "large" });
    let path = "/tasks/T-0001/answers";
    let (_, parent) = d.send(Method::POST, path, Some(TOKEN), &late).await;
    assert_eq!(parent, json!({ "answered": false, "by": "owner" }));
    eventually(|| agent.written().join("").contains("SIZE-ONE")).await;
    assert!(!agent.written().join("").contains("SIZE-FIVE"));
}

/// T-0508: a read sends at most 300 lines, the newest last, and says so in `max`.
#[tokio::test(flavor = "multi_thread")]
async fn a_screen_read_sends_the_last_300_lines_and_its_max() {
    let d = daemon("mobile-screen-300", true).await;
    let phone = turn_on(&d).await;
    let (token, _) = pair(&d, &phone).await;
    let mut desk = d.open("cols=80&rows=24").await;
    desk.until(|socket| socket.replayed()).await;
    let path = "/tasks/T-0001/screen";

    // A short shell: fewer lines, the same max.
    d.ptys()[0].emit("short-1\r\nshort-2");
    let mut short = Value::Null;
    for _ in 0..50 {
        short = phone.get(path, &token).await.json();
        if screen_text(&short).contains("short-2") {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert!(screen_text(&short).contains("short-2"), "{short}");
    assert!(short["lines"].as_array().unwrap().len() < 300, "{short}");
    assert_eq!(short["max"], 300);

    // No newline after the last line, so no blank cursor row follows it.
    let many: Vec<String> = (1..=400).map(|n| format!("line-{n:03}")).collect();
    d.ptys()[0].emit(&format!("\r\n{}", many.join("\r\n")));
    let mut body = Value::Null;
    for _ in 0..50 {
        body = phone.get(path, &token).await.json();
        if screen_text(&body).ends_with("line-400") {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let text = screen_text(&body);
    let rows: Vec<&str> = text.lines().collect();
    assert_eq!(rows.len(), 300, "{body}");
    assert_eq!(rows.first().map(|r| r.trim_end()), Some("line-101"));
    assert_eq!(rows.last().map(|r| r.trim_end()), Some("line-400"));
    assert_eq!(body["max"], 300);
}

/// T-0498: a phone read never sizes the shell. A page from before sends its grid and `fit`: they
/// are ignored, with no error.
#[tokio::test(flavor = "multi_thread")]
async fn a_screen_read_never_resizes_the_shell() {
    let d = daemon("mobile-screen-size", true).await;
    let phone = turn_on(&d).await;
    let (token, _) = pair(&d, &phone).await;
    let mut desk = d.open("cols=120&rows=32").await;
    desk.until(|socket| socket.replayed()).await;
    let path = "/tasks/T-0001/screen";
    let before = d.ptys()[0].sizes();

    let size = json!({ "cols": 120, "rows": 32, "alt": false });
    for query in [
        "",
        "?cols=44&rows=38",
        "?cols=44&rows=38&fit=1",
        "?cols=0&rows=x",
    ] {
        let answer = phone.get(&format!("{path}{query}"), &token).await;
        assert_eq!(answer.status, 200, "{query}");
        let body = answer.json();
        assert_eq!(body["size"], size, "{query}");
        assert!(body["rev"].as_str().unwrap().ends_with("120x32"), "{body}");
    }
    assert_eq!(d.ptys()[0].sizes(), before);
}

// Regression (T-0502): on Windows no foreground program is known, so an agent a person started in
// a terminal they opened by hand showed "No agent runs in this terminal" and took no reply.
#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
async fn on_windows_an_agent_started_by_hand_is_listed_and_takes_a_reply() {
    let d = daemon("mobile-windows-hand", true).await;
    let phone = turn_on(&d).await;
    let (token, _) = pair(&d, &phone).await;
    let mut first = d.open("cols=80&rows=24").await;
    first.until(|socket| socket.replayed()).await;
    let mut second = d.open("cols=80&rows=24&terminal=2").await;
    second.until(|socket| socket.replayed()).await;
    let (shell, agent) = (d.ptys()[0].clone(), d.ptys()[1].clone());
    shell.set_program("");
    shell.set_commands(&[r#""C:\Program Files\Git\cmd\git.exe" log"#]);
    agent.set_program("");
    agent.set_commands(&[
        r#""C:\Program Files\nodejs\node.exe" "C:\Users\me\AppData\Roaming\npm\node_modules\@openai\codex\bin\codex.js""#,
    ]);

    let task = phone.get("/tasks/T-0001", &token).await.json();
    let terminals = task["terminals"].as_array().unwrap();
    assert_eq!(terminals[0]["agent"], Value::Null, "{task}");
    assert_eq!(terminals[1]["agent"], "codex", "{task}");

    let reply = |text: &str, terminal: &str| json!({ "text": text, "terminal": terminal });
    let path = "/tasks/T-0001/reply";
    let refused = phone.post(path, &token, &reply("hello", "1")).await;
    assert_eq!(refused.status, 409);
    let sent = phone
        .post(path, &token, &reply("ANSWER-ON-WINDOWS", "2"))
        .await;
    assert_eq!(sent.status, 200);
    eventually(|| agent.written().join("").contains("ANSWER-ON-WINDOWS")).await;
    assert!(shell.written().is_empty());
}
