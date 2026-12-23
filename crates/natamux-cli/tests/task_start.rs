//! T-0506: `task create --start --stages` (design 6.1, 6.5, 6.6).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod support;

use natamux_cli::command::{Command, NewTask, parse_command};
use natamux_cli::run::{EXIT_FAILED, EXIT_OK, EXIT_USAGE, Env};
use natamux_proto::tasks::task::Task;
use serde_json::{Value, json};
use support::*;

const URL: &str = "http://127.0.0.1:4317";

fn parsed(argv: &[&str]) -> NewTask {
    let argv: Vec<String> = argv.iter().map(|arg| arg.to_string()).collect();
    let Ok(Command::TaskCreate(task)) = parse_command(&argv) else {
        panic!("not task.create: {argv:?}");
    };
    task
}

/// The parent T-0001 with `agent`, the new subtask T-0002, and its start.
fn daemon(agent: Option<&'static str>) -> impl Fn(&Call) -> Reply {
    move |call| match (call.method.as_str(), call.url.trim_start_matches(URL)) {
        ("GET", "/tasks/T-0001") => {
            let parent = make_task_with(|task| task.agent = agent.map(String::from));
            task_reply(&parent)
        }
        ("POST", "/tasks") => task_created(&child()),
        ("POST", "/tasks/T-0002/agent") => task_reply(&started()),
        _ => json_status(404, json!({"message": "unexpected call"})),
    }
}

fn child() -> Task {
    make_task_with(|task| {
        task.id = "T-0002".into();
        task.title = "Part".into();
        task.parent_id = Some("T-0001".into());
    })
}

fn started() -> Task {
    make_task_with(|task| {
        task.id = "T-0002".into();
        task.title = "Part".into();
        task.agent = Some("gemini".into());
        task.workspace = Some("/work/T-0002".into());
    })
}

const START: [&str; 8] = [
    "task",
    "create",
    "Part",
    "--parent",
    "T-0001",
    "--start",
    "--stages",
    "implement,agent-review",
];

/// L1.
#[test]
fn reads_start_and_stages() {
    let task = parsed(&START);
    assert!(task.start);
    assert_eq!(
        task.stages,
        Some(vec!["implement".to_string(), "agent-review".to_string()])
    );
    let task = parsed(&[
        "task",
        "create",
        "x",
        "--stages",
        " implement , agent-review ",
    ]);
    assert_eq!(
        task.stages,
        Some(vec!["implement".to_string(), "agent-review".to_string()])
    );
    let task = parsed(&["task", "create", "x"]);
    assert!(!task.start);
    assert_eq!(task.stages, None);
}

/// L1: an empty id is a usage error.
#[test]
fn refuses_an_empty_stage_id() {
    let wanted = "Give stage ids: --stages implement,agent-review";
    for stages in ["a,,b", "implement,"] {
        let result = run(&["task", "create", "x", "--stages", stages], |_| {
            json_reply(json!({}))
        });
        assert_eq!(result.code, EXIT_USAGE, "{stages:?}");
        assert!(
            result.stderr.contains(wanted),
            "{stages:?}: {}",
            result.stderr
        );
        assert!(result.calls.is_empty());
    }
}

/// L2: the parent's agent, the stages, then the start with no base or branch.
#[test]
fn starts_the_subtask_with_the_agent_of_its_parent() {
    let result = run(&START, daemon(Some("gemini")));
    assert_eq!(result.code, EXIT_OK, "{}", result.stderr);
    assert_eq!(
        result.lines(),
        [
            format!("GET {URL}/tasks/T-0001"),
            format!("POST {URL}/tasks"),
            format!("POST {URL}/tasks/T-0002/agent"),
        ]
    );
    let created = result.calls[1].json().unwrap();
    assert_has(
        &created,
        &json!({
            "parentId": "T-0001",
            "agent": "gemini",
            "stages": ["implement", "agent-review"],
        }),
    );
    let start = result.calls[2].json().unwrap();
    assert_eq!(start, json!({"agent": "gemini"}));
    assert_eq!(
        result.stdout,
        "Created T-0002  Part\nStarted gemini in the terminal of T-0002\n"
    );
}

/// Regression test: the answer said "Started" while the agent still waited for the setup script.
#[test]
fn says_that_a_start_waits_for_the_setup_script() {
    let waits = |call: &Call| {
        if call.url.ends_with("/agent") {
            json_reply(json!({ "task": started(), "waitsForSetup": true }))
        } else {
            daemon(Some("gemini"))(call)
        }
    };
    let wait = "gemini starts in the terminal of T-0002 when the setup script is done.";
    let result = run(&START, waits);
    assert_eq!(result.code, EXIT_OK, "{}", result.stderr);
    assert_eq!(result.stdout, format!("Created T-0002  Part\n{wait}\n"));

    let argv = ["agent", "start", "T-0002", "--agent", "gemini"];
    assert_eq!(run(&argv, waits).stdout, format!("{wait}\n"));
    let mut argv = argv.to_vec();
    argv.push("--json");
    let printed: Value = serde_json::from_str(&run(&argv, waits).stdout).unwrap();
    assert_eq!(printed["next"], wait);
    assert_eq!(printed["id"], "T-0002");
}

#[test]
fn says_that_a_start_waits_for_a_free_agent_slot() {
    let result = run(&START, |call| {
        if call.url.ends_with("/agent") {
            return json_reply(json!({ "task": started(), "waitsForSlot": true }));
        }
        daemon(Some("gemini"))(call)
    });
    assert_eq!(result.code, EXIT_OK, "{}", result.stderr);
    let wait = "gemini starts in the terminal of T-0002 when fewer agents work \
                (agents.maxRunningAgents).";
    assert_eq!(result.stdout, format!("Created T-0002  Part\n{wait}\n"));
}

/// Regression test: the answer said "Started" for a prompt that waits for the agent at work.
#[test]
fn says_that_a_prompt_for_an_agent_at_work_is_queued() {
    let argv = ["agent", "start", "T-0002", "--prompt", "Use the v2 API"];
    let result = run(&argv, |_| {
        json_reply(json!({ "task": started(), "queued": true }))
    });
    assert_eq!(result.code, EXIT_OK, "{}", result.stderr);
    assert_eq!(
        result.stdout,
        "Queued for T-0002. Typed at the next idle of its agent.\n"
    );
}

/// Regression test: the answer said only "Queued" for a start that made the workspace.
#[test]
fn says_that_the_agent_started_when_only_its_prompt_is_queued() {
    let mut argv = vec!["agent", "start", "T-0002", "--agent", "codex"];
    argv.extend(["--prompt", "Use the v2 API"]);
    let result = run(&argv, |_| {
        json_reply(json!({ "task": started(), "queued": true, "started": true }))
    });
    assert_eq!(result.code, EXIT_OK, "{}", result.stderr);
    assert_eq!(
        result.stdout,
        "Started codex in the terminal of T-0002. Your prompt is typed at its next idle.\n"
    );
}

/// L3: `--agent` wins, and the parent is not read.
#[test]
fn an_agent_option_wins_over_the_parent() {
    let mut argv = START.to_vec();
    argv.extend(["--agent", "codex"]);
    let result = run(&argv, daemon(Some("gemini")));
    assert_eq!(result.code, EXIT_OK, "{}", result.stderr);
    assert_eq!(
        result.lines(),
        [
            format!("POST {URL}/tasks"),
            format!("POST {URL}/tasks/T-0002/agent"),
        ]
    );
    assert_has(&result.calls[0].json().unwrap(), &json!({"agent": "codex"}));
    assert_eq!(result.calls[1].json().unwrap(), json!({"agent": "codex"}));
    let tail = "Started codex in the terminal of T-0002\n";
    assert!(result.stdout.ends_with(tail));
}

/// L4: a parent with no agent and no `--agent`: nothing is made.
#[test]
fn a_parent_without_an_agent_is_a_usage_error() {
    let result = run(&START, daemon(None));
    assert_eq!(result.code, EXIT_USAGE);
    assert_eq!(
        result.stderr,
        "T-0001 has no agent to copy. Add --agent <name>.\n"
    );
    assert_eq!(result.lines(), [format!("GET {URL}/tasks/T-0001")]);
}

/// L5: no parent and no `--agent`: no call.
#[test]
fn a_start_without_a_parent_needs_an_agent() {
    let result = run(&["task", "create", "x", "--start"], |_| {
        json_reply(json!({}))
    });
    assert_eq!(result.code, EXIT_USAGE);
    let wanted = "Add --agent <name> to start a task that has no parent.";
    assert!(result.stderr.contains(wanted));
    assert!(result.calls.is_empty());
}

/// L6: the task is made, the start fails: exit 1 with how to start it by hand.
#[test]
fn says_how_to_start_a_task_that_did_not_start() {
    let result = run(&START, |call| {
        if call.url.ends_with("/agent") {
            return json_status(409, json!({"message": "The branch is in use"}));
        }
        daemon(Some("gemini"))(call)
    });
    assert_eq!(result.code, EXIT_FAILED);
    assert_eq!(result.stdout, "Created T-0002  Part\n");
    assert_eq!(
        result.stderr,
        "Error: T-0002 was made but did not start: The branch is in use. \
         Start it with natamux agent start T-0002 --agent gemini.\n"
    );
}

/// L7: without `--start`, one call and no `stages` key.
#[test]
fn without_start_only_makes_the_task() {
    let result = run(
        &["task", "create", "Part", "--parent", "T-0001"],
        daemon(Some("gemini")),
    );
    assert_eq!(result.code, EXIT_OK);
    assert_eq!(result.lines(), [format!("POST {URL}/tasks")]);
    let body = result.calls[0].json().unwrap();
    assert!(body.get("stages").is_none());
    assert!(body.get("agent").is_none());
    assert_eq!(result.stdout, "Created T-0002  Part\n");
}

/// L8: `--json --start` prints the started task only.
#[test]
fn prints_the_started_task_with_json() {
    let mut argv = START.to_vec();
    argv.push("--json");
    let result = run(&argv, daemon(Some("gemini")));
    assert_eq!(result.code, EXIT_OK, "{}", result.stderr);
    let printed: Value = serde_json::from_str(&result.stdout).unwrap();
    assert_eq!(printed, serde_json::to_value(started()).unwrap());
}

const MAKE: [&str; 5] = ["task", "create", "Part", "--parent", "T-0001"];

fn env_of(task: &'static str, terminal: &'static str) -> Env {
    Env::from([
        ("NATAMUX_TOKEN", "secret"),
        ("NATAMUX_TASK_ID", task),
        ("NATAMUX_TERMINAL", terminal),
    ])
}

/// T-0511 8: from the parent's own terminal the request names it, and the text says where the
/// notices go.
#[test]
fn sends_the_terminal_of_the_parent_and_says_where_notices_come() {
    let result = run_with(&MAKE, env_of("T-0001", "8"), b"", daemon(Some("gemini")));

    assert_eq!(result.code, EXIT_OK, "{}", result.stderr);
    assert_has(
        &result.calls[0].json().unwrap(),
        &json!({"parentId": "T-0001", "terminal": "8"}),
    );
    assert_eq!(
        result.stdout,
        "Created T-0002  Part\n\
         Notices for T-0002 come to this terminal. \
         Run natamux done only after your subtasks are done or cancelled.\n"
    );
}

#[test]
fn puts_the_notice_line_in_next_with_json() {
    let mut argv = MAKE.to_vec();
    argv.push("--json");
    let result = run_with(&argv, env_of("T-0001", "8"), b"", daemon(Some("gemini")));

    assert_eq!(result.code, EXIT_OK, "{}", result.stderr);
    let mut printed: Value = serde_json::from_str(&result.stdout).unwrap();
    let next = printed.as_object_mut().unwrap().remove("next").unwrap();
    assert_eq!(
        next,
        "Notices for T-0002 come to this terminal. \
         Run natamux done only after your subtasks are done or cancelled."
    );
    assert_eq!(printed, serde_json::to_value(child()).unwrap());
}

/// T-0511 8: a terminal of another task, or no terminal, sends none and prints no line.
#[test]
fn sends_no_terminal_from_another_task_or_without_one() {
    let other = run_with(&MAKE, env_of("T-0009", "8"), b"", daemon(Some("gemini")));
    let none = run(&MAKE, daemon(Some("gemini")));

    for result in [other, none] {
        assert_eq!(result.code, EXIT_OK, "{}", result.stderr);
        assert!(result.calls[0].json().unwrap().get("terminal").is_none());
        assert_eq!(result.stdout, "Created T-0002  Part\n");
    }
}

/// `daemon` in the security mode `strict` with these grants.
fn guarded(strict: bool, grants: &'static str) -> impl Fn(&Call) -> Reply {
    move |call| {
        if call.url.ends_with("/security") {
            let grants = json!({ "value": grants, "blocked": false, "reason": null });
            let body = json!({ "strict": strict, "keys": { "agentApi.grants": grants } });
            return json_reply(body);
        }
        daemon(Some("gemini"))(call)
    }
}

/// In Strict mode the start got a 403 after the create, so a draft stayed behind for each try.
#[test]
fn without_the_grant_in_strict_mode_a_start_makes_nothing() {
    for grants in ["", "agent.start.own, tasks.list"] {
        let env = env_of("T-0001", "1");
        let result = run_with(&START, env, b"", guarded(true, grants));

        assert_eq!(result.code, EXIT_FAILED);
        assert_eq!(result.stdout, "");
        assert!(result.stderr.contains("grant subtask.start"));
        assert!(result.calls.iter().all(|call| call.method == "GET"));
    }
}

#[test]
fn starts_with_the_grant_or_in_personal_mode_and_says_to_end_the_turn() {
    for (strict, grants) in [(true, "tasks.list, subtask.start"), (false, "")] {
        let env = env_of("T-0001", "1");
        let result = run_with(&START, env, b"", guarded(strict, grants));

        assert_eq!(result.code, EXIT_OK, "{}", result.stderr);
        let tail = "Started gemini in the terminal of T-0002\n\
             After your last start, end your turn; notices and questions come to this terminal.\n";
        assert!(result.stdout.ends_with(tail), "{}", result.stdout);
    }
}

#[test]
fn a_start_with_json_has_the_next_step() {
    let mut argv = START.to_vec();
    argv.push("--json");
    let result = run_with(&argv, env_of("T-0001", "1"), b"", guarded(false, ""));
    let printed: Value = serde_json::from_str(&result.stdout).unwrap();
    assert_eq!(printed["id"], "T-0002");
    let next = printed["next"].as_str().unwrap();
    assert!(next.contains("end your turn"), "{next}");
}

/// The error told the agent to start it by hand, but the daemon starts it.
#[test]
fn a_start_that_waits_for_another_task_is_no_failure() {
    let result = run(&START, |call| {
        if call.url.ends_with("/agent") {
            let message = "T-0002 waits for T-0009 to be done";
            return json_status(409, json!({ "message": message }));
        }
        daemon(Some("gemini"))(call)
    });
    assert_eq!(result.code, EXIT_OK, "{}", result.stderr);
    assert_eq!(
        result.stdout,
        "Created T-0002  Part\nT-0002 waits for T-0009 to be done. It starts by itself then.\n"
    );
}

#[test]
fn sends_the_key_and_does_not_start_again_what_was_started() {
    let mut argv = START.to_vec();
    argv.extend(["--key", "api"]);
    let first = run(&argv, daemon(Some("gemini")));
    assert_eq!(first.code, EXIT_OK, "{}", first.stderr);
    assert_has(&first.calls[1].json().unwrap(), &json!({ "key": "api" }));
    assert_eq!(first.calls.len(), 3);

    let again = run(&argv, |call| match call.method.as_str() {
        "POST" => task_created(&started()),
        _ => daemon(Some("gemini"))(call),
    });
    assert_eq!(again.code, EXIT_OK, "{}", again.stderr);
    assert_eq!(again.calls.len(), 2);
    let said = "T-0002 was made before with this key";
    assert!(again.stdout.contains(said), "{}", again.stdout);
}

const NOTE: &str = "The model opus is not used in these stages: implement.";

/// `--model` goes to the daemon, and its note comes back in the receipt.
#[test]
fn sends_the_model_and_says_which_stages_do_not_get_it() {
    let noted = |_: &Call| json_status(201, json!({ "task": child(), "modelNote": NOTE }));
    let mut argv = MAKE.to_vec();
    argv.extend(["--model", "opus"]);
    let result = run(&argv, noted);
    assert_eq!(result.code, EXIT_OK, "{}", result.stderr);
    assert_has(
        &result.calls[0].json().unwrap(),
        &json!({ "model": "opus" }),
    );
    assert_eq!(result.stdout, format!("Created T-0002  Part\n{NOTE}\n"));

    argv.push("--json");
    let result = run(&argv, noted);
    let printed: Value = serde_json::from_str(&result.stdout).unwrap();
    assert_eq!(printed, serde_json::to_value(child()).unwrap());
    assert_eq!(result.stderr, format!("{NOTE}\n"));
}

#[test]
fn says_the_note_of_the_model_before_the_start() {
    let mut argv = START.to_vec();
    argv.extend(["--model", "opus"]);
    let result = run(&argv, |call| match call.url.trim_start_matches(URL) {
        "/tasks" => json_status(201, json!({ "task": child(), "modelNote": NOTE })),
        _ => daemon(Some("gemini"))(call),
    });
    assert_eq!(result.code, EXIT_OK, "{}", result.stderr);
    assert_eq!(
        result.stdout,
        format!("Created T-0002  Part\n{NOTE}\nStarted gemini in the terminal of T-0002\n")
    );
}
