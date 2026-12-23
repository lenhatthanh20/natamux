//! What a task can start while the cleanup script of its workspace runs.

use std::time::{Duration, Instant};

use natamux_daemon::terminals::types::{DEFAULT_SIZE, TerminalError};
use natamux_git::test_support::run_git;
use serde_json::json;

use crate::git_repo::git_daemon;
use crate::privacy::task_with_workspace;
use crate::server::TestDaemon;

/// Commits `script` as the cleanup script of the default project and approves it.
pub fn approved_script(d: &TestDaemon, script: &str) {
    std::fs::write(d.repo().join(".natamux-cleanup"), script).unwrap();
    run_git(&d.repo(), &["add", ".natamux-cleanup"]);
    run_git(&d.repo(), &["commit", "-m", "cleanup"]);
    let repos = &d.daemon.state.repos;
    let hash = repos.trust_view("default").unwrap().hash;
    repos.approve("default", &hash).unwrap();
}

/// Regression test: a terminal opened in these minutes lived on in a folder that was gone.
#[tokio::test(flavor = "multi_thread")]
async fn no_terminal_and_no_agent_starts_while_the_script_runs() {
    let d = git_daemon("remove-cleanup-starts").await;
    let (begun, go_on) = (d.root.join("begun"), d.root.join("go-on"));
    let script = format!(
        "echo x > '{}'\nwhile [ ! -e '{}' ]; do sleep 0.1; done\n",
        begun.display(),
        go_on.display()
    );
    approved_script(&d, &script);
    let (id, workspace) = task_with_workspace(&d, "Has a site").await;
    let terminals = &d.daemon.state.terminals;
    let (removal, agent) = (
        format!("/tasks/{id}/workspace?deleteBranch=true"),
        format!("/tasks/{id}/agent"),
    );

    let meanwhile = async {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !begun.exists() && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let begins = begun.exists();
        let shell = terminals.run(&id, "ls", "1", DEFAULT_SIZE);
        let started = d.post(&agent, &json!({ "agent": "claude-code" })).await;
        // Before any assert: a script that waits would hold up the end of a failed test.
        std::fs::write(&go_on, "").unwrap();
        (begins, shell, started)
    };
    let (removed, (begins, shell, started)) = tokio::join!(d.delete(&removal), meanwhile);

    assert!(begins, "the script did not run");
    assert_eq!(shell, Err(TerminalError::Removing(id.clone())));
    assert_eq!(started.0, 409, "{}", started.1);
    let why = started.1["message"].as_str().unwrap();
    assert!(why.contains("is being removed"), "{why}");
    assert_eq!(removed.0, 200, "{}", removed.1);
    assert!(!workspace.exists());
    assert!(d.ptys().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_workspace_that_stays_opens_terminals_again() {
    let d = git_daemon("remove-cleanup-stays").await;
    approved_script(&d, "exit 1\n");
    let (id, workspace) = task_with_workspace(&d, "Has a site").await;

    let (status, body) = d.delete(&format!("/tasks/{id}/workspace")).await;

    assert_eq!(status, 409, "{body}");
    assert!(workspace.exists());
    let terminals = &d.daemon.state.terminals;
    terminals.run(&id, "ls", "1", DEFAULT_SIZE).unwrap();
}
