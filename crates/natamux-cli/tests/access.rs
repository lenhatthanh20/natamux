//! How a command finds the daemon with no `NATAMUX_TOKEN`: the running app, outside a task.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod support;

use natamux_cli::run::{EXIT_FAILED, EXIT_OK, EXIT_USAGE, Env};
use natamux_client::health_proof::proof_of;
use serde_json::json;
use support::*;

const URL: &str = "http://127.0.0.1:21720";

/// The folder of an app that runs on port 21720.
fn app_folder() -> TempDir {
    let folder = TempDir::new("access");
    std::fs::write(folder.join("daemon-token"), "saved\n").unwrap();
    std::fs::write(folder.join("daemon-port"), "21720").unwrap();
    folder
}

/// `task list` with the app's folder and one more variable.
fn list(name: &str, value: &str, handler: impl Fn(&Call) -> Reply + 'static) -> Outcome {
    let folder = app_folder();
    let app_dir = folder.path().to_string_lossy().into_owned();
    let env = Env::from([("NATAMUX_APP_DIR", app_dir.as_str()), (name, value)]);
    run_with(&["task", "list"], env, b"", handler)
}

/// A daemon that owns `token`, in Strict or Personal mode.
fn daemon(token: &'static str, strict: bool) -> impl Fn(&Call) -> Reply {
    move |call| {
        if let Some((_, nonce)) = call.url.split_once("/health?nonce=") {
            return json_reply(json!({ "status": "ok", "proof": proof_of(token, nonce) }));
        }
        if call.url.ends_with("/security") {
            return json_reply(json!({ "strict": strict }));
        }
        json_reply(json!({ "tasks": [] }))
    }
}

#[test]
fn finds_the_running_app_and_sends_its_token_only_after_the_proof() {
    let result = list("LANG", "C", daemon("saved", false));
    assert_eq!(result.code, EXIT_OK, "{}", result.stderr);
    assert_eq!(result.calls.len(), 3);
    let probe = format!("{URL}/health?nonce=");
    assert!(result.calls[0].url.starts_with(&probe));
    assert_eq!(result.calls[0].token, "");
    assert_eq!(result.calls[1].url, format!("{URL}/security"));
    assert_eq!(result.calls[2].url, format!("{URL}/tasks"));
    assert_eq!(result.calls[2].token, "saved");
}

#[test]
fn another_program_on_the_port_never_gets_the_token() {
    let answers: [fn(&Call) -> Reply; 3] = [
        |call| daemon("other", false)(call),
        |_| json_reply(json!({ "status": "ok" })),
        |_| raw_reply(404, "Not found"),
    ];
    for answer in answers {
        let result = list("LANG", "C", answer);
        assert_eq!(result.code, EXIT_FAILED);
        assert!(result.stderr.contains("not the Natamux app's daemon"));
        assert_eq!(result.calls.len(), 1);
        assert_eq!(result.calls[0].token, "");
    }
}

#[test]
fn says_that_natamux_is_not_running() {
    let result = list("LANG", "C", |_| Reply::Down);
    assert_eq!(result.code, EXIT_FAILED);
    assert!(result.stderr.contains("Natamux is not running"));
    assert_eq!(result.calls.len(), 1);
}

#[test]
fn strict_mode_keeps_the_saved_token_out_of_commands() {
    let result = list("LANG", "C", daemon("saved", true));
    assert_eq!(result.code, EXIT_USAGE);
    assert!(result.stderr.contains("Strict mode"));
    // The proof and the mode; the list itself was not asked.
    assert_eq!(result.calls.len(), 2);
}

#[test]
fn a_task_terminal_and_another_host_never_use_the_saved_token() {
    for (name, value) in [
        ("NATAMUX_TASK_ID", "T-0001"),
        ("NATAMUX_URL", "http://example.test:4317"),
    ] {
        let result = list(name, value, daemon("saved", false));
        assert_eq!(result.code, EXIT_USAGE, "{name}");
        assert!(result.stderr.contains("NATAMUX_TOKEN is not set"));
        assert!(result.calls.is_empty(), "{name}");
    }
}

#[test]
fn a_set_token_wins_over_the_app() {
    let result = list("NATAMUX_TOKEN", "mine", daemon("saved", true));
    assert_eq!(result.code, EXIT_OK, "{}", result.stderr);
    assert_eq!(result.lines(), ["GET http://127.0.0.1:4317/tasks"]);
    assert_eq!(result.calls[0].token, "mine");
}

#[test]
fn hook_and_statusline_never_look_for_the_app() {
    for argv in [["hook", "codex"].as_slice(), &["statusline"]] {
        let folder = app_folder();
        let app_dir = folder.path().to_string_lossy().into_owned();
        let result = run_with(
            argv,
            Env::from([("NATAMUX_APP_DIR", app_dir.as_str())]),
            br#"{"hook_event_name":"Stop","rate_limits":{"five_hour":{"used_percentage":12}}}"#,
            daemon("saved", false),
        );
        assert_eq!(result.code, EXIT_OK);
        assert_eq!(result.stderr, "");
        assert!(result.calls.is_empty(), "{argv:?}");
    }
}
