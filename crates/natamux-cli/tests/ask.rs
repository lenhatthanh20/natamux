//! `natamux ask --to parent` and `natamux reply` (design-delegation 5.1, 5.4).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod support;

use natamux_cli::ask_command::ESCALATE_ALONE;
use natamux_cli::command::{Command, parse_command};
use natamux_cli::run::{EXIT_FAILED, EXIT_OK, EXIT_USAGE, Env};
use natamux_proto::tasks::task::Task;
use serde_json::{Value, json};
use support::*;

fn parse(argv: &[&str]) -> Result<Command, String> {
    let argv: Vec<String> = argv.iter().map(|arg| arg.to_string()).collect();
    parse_command(&argv).map_err(|error| error.0)
}

fn child_env() -> Env {
    Env::from([
        ("NATAMUX_TOKEN", "secret"),
        ("NATAMUX_TASK_ID", "T-0512"),
        ("NATAMUX_TERMINAL", "1"),
    ])
}

/// T-0512, a subtask of T-0500.
fn child() -> Task {
    make_task_with(|task| {
        task.id = "T-0512".into();
        task.parent_id = Some("T-0500".into());
    })
}

#[test]
fn reads_ask_to_parent_with_or_without_escalate() {
    let argv = ["ask", "--to", "parent", "Which", "API?"];
    let Command::AgentAsk {
        question,
        to_parent,
        escalate,
        ..
    } = parse(&argv).unwrap()
    else {
        panic!("not ask");
    };
    assert_eq!(question, "Which API?");
    assert!(to_parent && !escalate);
    let argv = ["ask", "--to", "parent", "--escalate", "Which API?"];
    let Command::AgentAsk { escalate, .. } = parse(&argv).unwrap() else {
        panic!("not ask");
    };
    assert!(escalate);
}

#[test]
fn refuses_escalate_without_to_parent_and_any_other_receiver() {
    let alone = parse(&["ask", "--escalate", "Which API?"]).unwrap_err();
    assert_eq!(alone, ESCALATE_ALONE);
    let other = parse(&["ask", "--to", "owner", "Which API?"]).unwrap_err();
    assert!(other.contains("--to takes only parent"), "{other}");
}

#[test]
fn reads_reply_and_refuses_a_missing_or_bad_id_or_a_missing_answer() {
    assert_eq!(
        parse(&["reply", "T-0512/q3", "Use", "REST"]).unwrap(),
        Command::Reply {
            question: "T-0512/q3".into(),
            answer: Some("Use REST".into()),
            json: false,
        }
    );
    assert_eq!(
        parse(&["reply", "T-0512/q3", "--to-owner"]).unwrap(),
        Command::Reply {
            question: "T-0512/q3".into(),
            answer: None,
            json: false,
        }
    );
    let both = parse(&["reply", "T-0512/q3", "REST", "--to-owner"]).unwrap_err();
    assert!(both.contains("takes no answer"), "{both}");
    let no_id = parse(&["reply"]).unwrap_err();
    assert!(no_id.contains("question id is required"), "{no_id}");
    let no_answer = parse(&["reply", "T-0512/q3"]).unwrap_err();
    assert!(no_answer.contains("answer is required"), "{no_answer}");
    let bad = parse(&["reply", "T-0512", "REST"]).unwrap_err();
    assert!(bad.contains("is not a question id"), "{bad}");
}

#[test]
fn ask_without_to_still_asks_the_owner_and_sends_message_and_question() {
    let handler = |_: &Call| json_reply(json!({ "task": make_task(), "accepted": true }));
    let result = run_with(&["ask", "Which API?"], child_env(), b"", handler);
    assert_eq!(result.code, EXIT_OK, "{}", result.stderr);
    let call = &result.calls[0];
    assert_eq!(call.url, "http://127.0.0.1:4317/tasks/T-0512/events");
    let body = call.json().unwrap();
    assert_eq!(body["type"], "agent.asked");
    assert_eq!(
        body["payload"],
        json!({ "message": "Which API?", "question": "Which API?", "terminal": "1" })
    );
}

#[test]
fn ask_to_parent_posts_the_question_and_says_to_end_the_turn() {
    let handler = |call: &Call| {
        if call.method == "POST" {
            json_status(201, json!({ "question": { "id": "T-0512/q3" } }))
        } else {
            task_reply(&child())
        }
    };
    let argv = ["ask", "--to", "parent", "--escalate", "Which API?"];
    let result = run_with(&argv, child_env(), b"", handler);
    assert_eq!(result.code, EXIT_OK, "{}", result.stderr);
    assert_eq!(
        result.lines(),
        [
            "POST http://127.0.0.1:4317/tasks/T-0512/questions",
            "GET http://127.0.0.1:4317/tasks/T-0512",
        ]
    );
    assert_eq!(
        result.calls[0].json().unwrap(),
        json!({ "message": "Which API?", "to": "parent", "escalate": true, "terminal": "1" })
    );
    assert_eq!(
        result.stdout,
        "Asked T-0500 (T-0512/q3). End your turn now; the answer comes as your next prompt.\n"
    );
}

#[test]
fn ask_to_parent_says_why_the_question_is_not_typed_yet() {
    for (held, why) in [
        ("running", "T-0500 yet: the agent is working."),
        // Never typed later: the question went to the owner.
        ("finished", "T-0500: the task is finished."),
    ] {
        let handler = move |call: &Call| {
            if call.method == "POST" {
                let question = json!({ "id": "T-0512/q3" });
                json_status(201, json!({ "question": question, "held": held }))
            } else {
                task_reply(&child())
            }
        };
        let argv = ["ask", "--to", "parent", "Which API?"];
        let result = run_with(&argv, child_env(), b"", handler);
        let last = result.stdout.lines().next_back();
        assert_eq!(last, Some(format!("Not typed into {why}").as_str()));
    }
}

#[test]
fn ask_to_parent_shows_the_daemon_s_words_for_a_task_without_a_parent() {
    let message = "T-0512 has no parent task. Ask the owner with natamux ask \"<question>\".";
    let refused = json!({ "error": "conflict", "message": message });
    let handler = move |_: &Call| json_status(409, refused.clone());
    let argv = ["ask", "--to", "parent", "Why?"];
    let result = run_with(&argv, child_env(), b"", handler);
    assert_eq!(result.code, EXIT_FAILED);
    assert!(result.stderr.contains(message), "{}", result.stderr);
}

fn reply_with(answered: bool, by: &'static str) -> Outcome {
    let handler = move |call: &Call| {
        if call.method == "POST" {
            json_reply(json!({ "answered": answered, "by": by }))
        } else {
            task_reply(&child())
        }
    };
    run(&["reply", "T-0512/q3", "Use REST"], handler)
}

#[test]
fn reply_sends_the_answer_to_the_parent_and_says_so() {
    let result = reply_with(true, "parent");
    assert_eq!(result.code, EXIT_OK, "{}", result.stderr);
    assert_eq!(
        result.lines(),
        [
            "GET http://127.0.0.1:4317/tasks/T-0512",
            "POST http://127.0.0.1:4317/tasks/T-0500/answers",
        ]
    );
    assert_eq!(
        result.calls[1].json().unwrap(),
        json!({ "question": "T-0512/q3", "answer": "Use REST" })
    );
    assert_eq!(
        result.stdout,
        "Answered T-0512/q3. Sent; typed at its next idle.\n"
    );
}

#[test]
fn reply_with_json_has_the_next_step_only_when_the_answer_was_sent() {
    let sent = json!("Sent; typed at its next idle.");
    for (answered, next) in [(true, sent), (false, Value::Null)] {
        let handler = move |call: &Call| {
            if call.method == "POST" {
                json_reply(json!({ "answered": answered, "by": "parent" }))
            } else {
                task_reply(&child())
            }
        };
        let result = run(&["reply", "T-0512/q3", "REST", "--json"], handler);
        let printed: Value = serde_json::from_str(&result.stdout).unwrap();
        assert_eq!(printed["next"], next);
        assert_eq!(printed["answered"], answered);
    }
}

#[test]
fn reply_to_owner_passes_the_question_on_and_says_what_comes_next() {
    let passed = |argv: &[&str], answer: Value| {
        let handler = move |call: &Call| {
            if call.method == "POST" {
                json_reply(answer.clone())
            } else {
                task_reply(&child())
            }
        };
        run(argv, handler)
    };
    let argv = ["reply", "T-0512/q3", "--to-owner"];
    let went = json!({ "answered": false, "toOwner": true });
    let result = passed(&argv, went.clone());
    assert_eq!(result.code, EXIT_OK, "{}", result.stderr);
    assert_eq!(
        result.calls[1].json().unwrap(),
        json!({ "question": "T-0512/q3", "toOwner": true })
    );
    let next = "The subtask gets the answer; do not ask the question again yourself.";
    assert_eq!(
        result.stdout,
        format!("T-0512/q3 went to the owner. {next}\n")
    );
    let result = passed(&["reply", "T-0512/q3", "--to-owner", "--json"], went);
    let printed: Value = serde_json::from_str(&result.stdout).unwrap();
    assert_eq!(printed["next"], next);
    let late = passed(&argv, json!({ "answered": false, "by": "owner" }));
    let expected = "T-0512/q3 was already answered by the owner; nothing sent.\n";
    assert_eq!(late.stdout, expected);
}

#[test]
fn reply_names_who_answered_first_and_sends_nothing_more() {
    for (by, who) in [
        ("parent", "the parent"),
        ("owner", "the owner"),
        ("terminal", "the owner"),
    ] {
        let result = reply_with(false, by);
        assert_eq!(result.code, EXIT_OK, "{}", result.stderr);
        let expected = format!("T-0512/q3 was already answered by {who}; nothing sent.\n");
        assert_eq!(result.stdout, expected);
    }
}

#[test]
fn reply_refuses_a_task_without_a_parent_and_a_bad_id() {
    let orphan = make_task_with(|task| task.id = "T-0512".into());
    let handler = move |_: &Call| task_reply(&orphan);
    let result = run(&["reply", "T-0512/q3", "REST"], handler);
    assert_eq!(result.code, EXIT_FAILED);
    assert_eq!(result.calls.len(), 1);
    let said = result.stderr.contains("T-0512 has no parent task");
    assert!(said, "{}", result.stderr);
    let bad = run(&["reply", "nope", "REST"], |_| json_reply(json!({})));
    assert_eq!(bad.code, EXIT_USAGE);
    assert!(bad.calls.is_empty());
}
