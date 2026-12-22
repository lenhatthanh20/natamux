//! What the watcher tells of the last status read of each project: nothing while it is good, else
//! the error and the time of the last good read.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use natamux_daemon::github::pull_request_watcher::PullRequestWatcher;
use natamux_daemon::shared::event_bus::{DaemonMessage, EventBus};
use natamux_git::gh::{GitHubError, RunGh};
use serde_json::json;

use super::pull_request_watcher::{answer_graphql, fails, options, task_with_pr};
use super::{Fx, recording};

/// A gh that answers until `down` is set.
fn gh_until(down: &Arc<AtomicBool>) -> RunGh {
    let down = Arc::clone(down);
    let (gh, _) = recording(move |call| {
        if down.load(Ordering::SeqCst) {
            let text = "error connecting to api.github.com\ncheck your internet connection";
            return Err(GitHubError::new(text));
        }
        if call.args[0] == "pr" {
            let view = json!({ "state": "OPEN", "isDraft": false, "statusCheckRollup": [] });
            return Ok(view.to_string());
        }
        Ok(answer_graphql(&[(1, "OPEN"), (2, "OPEN")], &call.args))
    });
    gh
}

/// The watcher, and how often it told the dashboards to read the projects again.
fn watching(fx: &Fx, gh: RunGh) -> (PullRequestWatcher, Arc<AtomicUsize>) {
    let bus = EventBus::new();
    let told = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&told);
    bus.subscribe(move |message| {
        if matches!(message, DaemonMessage::ReposChanged) {
            count.fetch_add(1, Ordering::SeqCst);
        }
    });
    let mut options = options(fx, gh);
    options.bus = Some(bus);
    (PullRequestWatcher::new(options), told)
}

const LINE: &str = "GitHub CLI failed: error connecting to api.github.com";

#[test]
fn tells_the_last_good_read_only_while_the_last_read_failed() {
    let fx = Fx::new();
    task_with_pr(&fx, 1, None);
    let down = Arc::new(AtomicBool::new(false));
    let (watcher, told) = watching(&fx, gh_until(&down));

    watcher.check_all();
    assert!(watcher.github_failures().is_empty());
    assert_eq!(told.load(Ordering::SeqCst), 0);

    down.store(true, Ordering::SeqCst);
    watcher.check_all();
    let failures = watcher.github_failures();
    assert_eq!(failures["default"].error, LINE);
    assert!(failures["default"].last_good_at.is_some());
    assert_eq!(told.load(Ordering::SeqCst), 1);

    // The same failure again: the time of the last good read stays, and nobody is told.
    watcher.check_all();
    assert_eq!(watcher.github_failures(), failures);
    assert_eq!(told.load(Ordering::SeqCst), 1);

    down.store(false, Ordering::SeqCst);
    watcher.check_all();
    assert!(watcher.github_failures().is_empty());
    assert_eq!(told.load(Ordering::SeqCst), 2);
}

#[test]
fn has_no_time_when_no_read_was_good_yet() {
    let fx = Fx::new();
    task_with_pr(&fx, 1, None);
    let (gh, _) = fails("gh did not finish in 60 seconds");
    let (watcher, _) = watching(&fx, gh);

    watcher.check_all();

    assert_eq!(watcher.github_failures()["default"].last_good_at, None);
}

#[test]
fn a_failure_of_one_project_is_not_told_of_another() {
    let fx = Fx::new();
    task_with_pr(&fx, 1, None);
    let web = task_with_pr(&fx, 2, Some("web"));
    let url = "https://github.com/o/web/pull/2";
    fx.tasks
        .record_git(&web.id, "pr.opened", json!({ "url": url }))
        .unwrap();
    let (gh, _) = recording(|call| {
        if call.args.contains(&"name=web".to_string()) {
            return Err(GitHubError::new("HTTP 502"));
        }
        Ok(answer_graphql(&[(1, "OPEN")], &call.args))
    });
    let (watcher, _) = watching(&fx, gh);

    watcher.check_all();

    let failures = watcher.github_failures();
    assert_eq!(failures.keys().collect::<Vec<_>>(), ["web"]);
}

#[test]
fn check_now_tells_its_failure_and_clears_it_when_it_works() {
    let fx = Fx::new();
    let task = task_with_pr(&fx, 1, None);
    let down = Arc::new(AtomicBool::new(true));
    let (watcher, told) = watching(&fx, gh_until(&down));

    assert!(watcher.check(&task.id).is_err());
    assert_eq!(watcher.github_failures()["default"].error, LINE);

    down.store(false, Ordering::SeqCst);
    assert!(watcher.check(&task.id).is_ok());
    assert!(watcher.github_failures().is_empty());
    assert_eq!(told.load(Ordering::SeqCst), 2);
}

#[test]
fn an_address_that_is_not_on_github_is_no_failure_of_the_project() {
    let fx = Fx::new();
    let task = task_with_pr(&fx, 1, None);
    let url = "https://gitlab.test/o/r/-/merge_requests/1";
    fx.tasks
        .record_git(&task.id, "pr.opened", json!({ "url": url }))
        .unwrap();
    let (gh, _) = fails("no such pull request");
    let (watcher, _) = watching(&fx, gh);

    watcher.check_all();

    assert!(watcher.github_failures().is_empty());
}

#[test]
fn the_error_for_the_app_holds_no_secret_and_is_short() {
    let fx = Fx::new();
    task_with_pr(&fx, 1, None);
    let (gh, _) = recording(|_| {
        let long = "x".repeat(500);
        let text = format!("fatal: https://user:FAKE-TOKEN@host.test/x.git {long}");
        Err(GitHubError::new(&text))
    });
    let (watcher, _) = watching(&fx, gh);

    watcher.check_all();

    let error = watcher.github_failures()["default"].error.clone();
    assert!(error.contains("https://host.test/x.git"), "{error}");
    assert!(!error.contains("FAKE"), "{error}");
    assert_eq!(error.chars().count(), 200);
}
