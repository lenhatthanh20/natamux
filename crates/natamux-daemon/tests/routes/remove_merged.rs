//! `removeMergedWorkspacesDays`: which workspaces of merged tasks the daily run removes, and which
//! it keeps.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use natamux_daemon::workspaces::remove_merged::{MergedReport, run_once};
use natamux_git::test_support::run_git;
use natamux_proto::tasks::task::PullRequestStatus;

use crate::git_repo::{delete_folder, git_daemon};
use crate::privacy::{
    DAY_MS, audit_lines, audit_on, events_of, now_ms, set_done, task_with_workspace,
};
use crate::server::TestDaemon;

/// One run on a blocking thread, as the daemon's own thread runs it.
async fn run(d: &TestDaemon, days: u32, now: i64) -> MergedReport {
    let state = Arc::clone(&d.daemon.state);
    tokio::task::spawn_blocking(move || run_once(&state, days, now))
        .await
        .unwrap()
}

/// What GitHub says about the pull request of a task; `head`: its newest commit.
fn set_pull_request(d: &TestDaemon, id: &str, state: &str, head: Option<&str>) {
    let status = PullRequestStatus {
        state: state.into(),
        checks: "passing".into(),
        head: head.map(str::to_string),
        ..PullRequestStatus::default()
    };
    let tasks = &d.daemon.state.tasks;
    tasks.record_pull_request_status(id, status).unwrap();
}

/// A done task with a merged pull request and its worktree.
async fn merged_task(d: &TestDaemon, title: &str) -> (String, PathBuf) {
    let (id, workspace) = task_with_workspace(d, title).await;
    set_pull_request(d, &id, "merged", None);
    set_done(d, &id).await;
    (id, workspace)
}

fn why<'a>(report: &'a MergedReport, id: &str) -> &'a str {
    let kept = report.kept.iter().find(|(kept, _)| kept == id);
    kept.map_or("", |(_, reason)| reason.as_str())
}

fn head_of(workspace: &Path) -> String {
    run_git(workspace, &["rev-parse", "HEAD"])
        .trim()
        .to_string()
}

#[tokio::test(flavor = "multi_thread")]
async fn removes_only_old_merged_workspaces_with_nothing_to_lose_and_keeps_the_task() {
    let d = git_daemon("remove-merged").await;
    audit_on(&d).await;
    let ignore = ".env\nnode_modules/\n.natamux-task/\n";
    std::fs::write(d.repo().join(".gitignore"), ignore).unwrap();
    run_git(&d.repo(), &["add", ".gitignore"]);
    run_git(&d.repo(), &["commit", "-m", "ignore"]);
    let (clean, clean_ws) = merged_task(&d, "Clean one").await;
    let (dirty, dirty_ws) = merged_task(&d, "Dirty one").await;
    let (ahead, ahead_ws) = merged_task(&d, "Ahead one").await;
    let (ignored, ignored_ws) = merged_task(&d, "Ignored one").await;
    let (shots, shots_ws) = merged_task(&d, "Shots one").await;
    let (_, gone_ws) = merged_task(&d, "Folder gone").await;
    let (_, open_ws) = task_with_workspace(&d, "Not done").await;
    let (closed, closed_ws) = task_with_workspace(&d, "Not merged").await;
    set_pull_request(&d, &closed, "closed", None);
    set_done(&d, &closed).await;
    // Build output does not count as something to lose.
    std::fs::create_dir(clean_ws.join("node_modules")).unwrap();
    std::fs::write(clean_ws.join("node_modules/a.js"), "x").unwrap();
    std::fs::write(dirty_ws.join("notes.txt"), "never added").unwrap();
    run_git(&ahead_ws, &["commit", "--allow-empty", "-m", "work"]);
    std::fs::write(ignored_ws.join(".env"), "SECRET=1").unwrap();
    // The archive of the stage files keeps `spec.md` and no folder.
    std::fs::create_dir_all(clean_ws.join(".natamux-task")).unwrap();
    std::fs::write(clean_ws.join(".natamux-task/spec.md"), "spec").unwrap();
    std::fs::create_dir_all(shots_ws.join(".natamux-task/shots")).unwrap();
    std::fs::write(shots_ws.join(".natamux-task/shots/a.png"), "png").unwrap();
    delete_folder(&gone_ws);
    let later = now_ms() + 15 * DAY_MS;

    assert_eq!(run(&d, 0, later).await, MergedReport::default());
    assert_eq!(run(&d, 14, now_ms()).await, MergedReport::default());

    let report = run(&d, 14, later).await;
    assert_eq!(report.removed, std::slice::from_ref(&clean));
    assert!(!clean_ws.exists());
    let (status, body) = d.get(&format!("/tasks/{clean}")).await;
    assert_eq!(status, 200, "the task stays: {body}");
    assert_eq!(body["task"]["state"], "done");
    assert!(body["task"]["workspace"].is_null(), "{body}");
    assert_eq!(report.kept.len(), 4, "{report:?}");
    assert!(why(&report, &dirty).contains("not committed"), "{report:?}");
    assert!(
        why(&report, &ahead).contains("only its branch"),
        "{report:?}"
    );
    assert!(why(&report, &ignored).contains("git ignores"), "{report:?}");
    assert!(why(&report, &shots).contains("git ignores"), "{report:?}");
    for kept in [&dirty_ws, &ahead_ws, &ignored_ws, &open_ws, &closed_ws] {
        assert!(kept.exists(), "{}", kept.display());
    }
    assert!(shots_ws.join(".natamux-task/shots/a.png").exists());
    assert!(dirty_ws.join("notes.txt").exists());
    assert!(ignored_ws.join(".env").exists());

    let again = run(&d, 14, later).await;
    assert!(again.removed.is_empty(), "{again:?}");
    assert_eq!(again.kept.len(), 4);
    let audited = events_of(&audit_lines(&d), "workspace.auto-remove");
    assert!(audited.contains(&(clean, "ok".to_string())));
    assert!(audited.contains(&(dirty, "refused".to_string())));
}

#[tokio::test(flavor = "multi_thread")]
async fn keeps_a_workspace_with_an_open_terminal_until_it_closes() {
    let d = git_daemon("remove-merged-terminal").await;
    let (id, workspace) = merged_task(&d, "Open one").await;
    assert_eq!(id, "T-0001", "the task the test socket opens");
    let mut socket = d.open("cols=80&rows=24").await;
    socket.until(|socket| socket.replayed()).await;
    let later = now_ms() + 15 * DAY_MS;

    let report = run(&d, 14, later).await;
    assert!(why(&report, &id).contains("open terminal"), "{report:?}");
    assert!(workspace.exists());
    let terminals = &d.daemon.state.terminals;
    assert_eq!(terminals.list(&id).len(), 1, "the terminal is not ended");

    terminals.close(&id);
    assert_eq!(run(&d, 14, later).await.removed, [id]);
    assert!(!workspace.exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_squash_merge_whose_branch_is_gone_on_github_counts_up_to_the_merged_commit() {
    let d = git_daemon("remove-merged-squash").await;
    let (id, workspace) = merged_task(&d, "Squashed").await;
    run_git(&workspace, &["commit", "--allow-empty", "-m", "work"]);
    set_pull_request(&d, &id, "merged", Some(&head_of(&workspace)));
    run_git(&workspace, &["commit", "--allow-empty", "-m", "after it"]);
    let later = now_ms() + 15 * DAY_MS;

    let report = run(&d, 14, later).await;
    assert!(why(&report, &id).contains("only its branch"), "{report:?}");
    assert!(workspace.exists());

    run_git(&workspace, &["reset", "--hard", "HEAD~1"]);
    assert_eq!(run(&d, 14, later).await.removed, std::slice::from_ref(&id));
    assert!(!workspace.exists());
    // Git cannot tell that a squash merged it, so the branch stays, as with Remove workspace.
    let branches = run_git(&d.repo(), &["branch", "--list"]);
    assert_eq!(branches.lines().count(), 2, "{branches}");
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_cleanup_script_that_fails_keeps_the_workspace_for_one_run() {
    let d = git_daemon("remove-merged-cleanup").await;
    crate::remove_cleanup::approved_script(&d, "exit 3\n");
    let (id, workspace) = merged_task(&d, "Has a site").await;
    let later = now_ms() + 15 * DAY_MS;

    let report = run(&d, 14, later).await;
    assert!(why(&report, &id).contains("exit code 3"), "{report:?}");
    assert!(workspace.exists());

    assert_eq!(run(&d, 14, later).await.removed, [id]);
    assert!(!workspace.exists());
}
