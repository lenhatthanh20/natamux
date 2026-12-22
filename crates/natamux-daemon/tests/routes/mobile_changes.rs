//! The phone lists the files the whole branch changed, with their line counts and no code.

use natamux_git::test_support::commit_a_file;
use serde_json::json;

use crate::git_repo::git_daemon;
use crate::mobile::{pair, turn_on};

const PATH: &str = "/tasks/T-0001/changes";

#[tokio::test(flavor = "multi_thread")]
async fn lists_the_committed_and_the_new_files_of_the_branch_without_their_text() {
    let d = git_daemon("mobile-changes").await;
    let workspace = d.task_with_workspace().await;
    commit_a_file(&workspace, "done.txt");
    std::fs::write(workspace.join("notes.txt"), "SECRET-LINE\nmore\n").unwrap();
    // The default branch went on: not the work of the task.
    commit_a_file(&d.repo(), "later.txt");
    let phone = turn_on(&d).await;
    let (cookie, _) = pair(&d, &phone).await;

    let answer = phone.get(PATH, &cookie).await;

    let body = answer.json();
    assert_eq!(answer.status, 200, "{body}");
    let expected = json!({
        "files": 2, "added": 3, "removed": 0,
        "changes": [
            { "path": "done.txt", "status": "A", "originalPath": null, "added": 1, "removed": 0 },
            { "path": "notes.txt", "status": "U", "originalPath": null, "added": 2, "removed": 0 },
        ],
    });
    assert_eq!(body, expected);
    // One file's text stays on the computer: there is no route for it.
    let file = format!("{PATH}/file?path=notes.txt");
    assert_eq!(phone.get(&file, &cookie).await.status, 404);
}

#[tokio::test(flavor = "multi_thread")]
async fn answers_409_without_a_workspace_and_404_for_an_unknown_task() {
    let d = git_daemon("mobile-changes-none").await;
    d.make_task("Fix the bug").await;
    let phone = turn_on(&d).await;
    let (cookie, _) = pair(&d, &phone).await;

    let none = phone.get(PATH, &cookie).await;
    assert_eq!(none.status, 409);
    // The page shows this sentence.
    assert!(none.json()["message"].is_string(), "{}", none.json());
    let unknown = phone.get("/tasks/T-0099/changes", &cookie).await;
    assert_eq!(unknown.status, 404);
}
