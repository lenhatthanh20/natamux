//! The files a person marked as viewed (`/tasks/:id/viewed-files`): a mark holds while the file
//! has the content that was read, in both scopes, and says when it changed.

use std::path::{Path, PathBuf};

use hyper::Method;
use natamux_git::test_support::run_git;
use serde_json::{Value, json};

use crate::git_repo::git_daemon;
use crate::server::{TOKEN, TestDaemon};

const MARKS: &str = "/tasks/T-0001/viewed-files";
const NOTES: &str = "notes.txt";

/// A task whose worktree has a new `notes.txt`.
async fn with_notes(name: &str) -> (TestDaemon, PathBuf) {
    let d = git_daemon(name).await;
    let workspace = d.task_with_workspace().await;
    write(&workspace, "hello\n");
    (d, workspace)
}

fn write(workspace: &Path, text: &str) {
    std::fs::write(workspace.join(NOTES), text).unwrap();
}

/// The `contentId` of the diff the app would show now. `scope` is empty or `&scope=branch`.
async fn content_id(d: &TestDaemon, path: &str, scope: &str) -> String {
    let base = "/tasks/T-0001/changes";
    let (status, list) = d.get(&format!("{base}?fresh=1{scope}")).await;
    assert_eq!(status, 200, "{list}");
    let (status, diff) = d.get(&format!("{base}/file?path={path}{scope}")).await;
    assert_eq!(status, 200, "{diff}");
    diff["contentId"].as_str().unwrap().to_string()
}

async fn put(d: &TestDaemon, body: Value) -> (u16, Value) {
    d.send(Method::PUT, MARKS, Some(TOKEN), &body).await
}

/// Marks `path` with `id`, and gives whether the answer says that the file changed since.
async fn mark(d: &TestDaemon, path: &str, id: &str) -> bool {
    let (status, body) = put(d, json!({ "path": path, "contentId": id })).await;
    assert_eq!(status, 200, "{body}");
    changed(&body, path)
}

fn changed(list: &Value, path: &str) -> bool {
    let files = list["files"].as_array().unwrap();
    let file = files.iter().find(|file| file["path"] == path).unwrap();
    file["changed"].as_bool().unwrap()
}

async fn changed_now(d: &TestDaemon, path: &str) -> bool {
    changed(&d.get(MARKS).await.1, path)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mark_holds_until_the_file_changes_and_again_when_the_change_is_undone() {
    let (d, workspace) = with_notes("viewed-mark").await;
    assert_eq!(d.get(MARKS).await, (200, json!({ "files": [] })));

    let id = content_id(&d, NOTES, "").await;
    assert!(!mark(&d, NOTES, &id).await);
    let marked = json!({ "files": [{ "path": NOTES, "changed": false }] });
    assert_eq!(d.get(MARKS).await, (200, marked));

    write(&workspace, "hello again\n");
    assert!(changed_now(&d, NOTES).await);
    write(&workspace, "hello\n");
    assert!(!changed_now(&d, NOTES).await);

    let (status, body) = put(&d, json!({ "path": NOTES, "contentId": null })).await;
    assert_eq!((status, body), (200, json!({ "files": [] })));
    assert_eq!(d.get(MARKS).await.1, json!({ "files": [] }));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mark_of_uncommitted_holds_in_the_whole_branch_after_the_commit() {
    let (d, workspace) = with_notes("viewed-scopes").await;
    let id = content_id(&d, NOTES, "").await;
    mark(&d, NOTES, &id).await;

    run_git(&workspace, &["add", NOTES]);
    run_git(&workspace, &["commit", "-m", "Add notes"]);

    assert!(!changed_now(&d, NOTES).await);
    assert_eq!(content_id(&d, NOTES, "&scope=branch").await, id);
}

// Between the read of the diff and the click, the agent wrote the file again.
#[tokio::test(flavor = "multi_thread")]
async fn a_mark_stands_for_the_text_that_was_read_not_for_the_file_now() {
    let (d, workspace) = with_notes("viewed-late").await;
    let id = content_id(&d, NOTES, "").await;
    write(&workspace, "hello again\n");

    assert!(mark(&d, NOTES, &id).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn marks_a_deleted_file_and_a_file_too_large_to_show() {
    let (d, workspace) = with_notes("viewed-kinds").await;
    std::fs::remove_file(workspace.join("README.md")).unwrap();
    let big = workspace.join("big.bin");
    std::fs::write(&big, vec![b'x'; 5_000_001]).unwrap();

    for path in ["README.md", "big.bin"] {
        let id = content_id(&d, path, "").await;
        assert!(!mark(&d, path, &id).await, "{path}");
    }
    std::fs::write(workspace.join("README.md"), "back\n").unwrap();
    std::fs::write(&big, vec![b'x'; 5_000_002]).unwrap();
    for path in ["README.md", "big.bin"] {
        assert!(changed_now(&d, path).await, "{path}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn refuses_a_bad_body_a_task_without_a_workspace_and_an_agent() {
    let (d, _) = with_notes("viewed-refused").await;
    for body in [
        json!({ "path": NOTES }),
        json!({ "path": NOTES, "contentId": "" }),
        json!({ "path": NOTES, "contentId": "x".repeat(101) }),
        json!({ "path": "", "contentId": null }),
        json!({ "contentId": null }),
    ] {
        assert_eq!(put(&d, body.clone()).await.0, 400, "{body}");
    }
    assert_eq!(d.get("/tasks/T-0099/viewed-files").await.0, 404);
    d.make_task("No workspace").await;
    assert_eq!(d.get("/tasks/T-0002/viewed-files").await.0, 409);

    let agent = d.agent_token("T-0001");
    let body = json!({ "path": NOTES, "contentId": "x" });
    let asked = d.call(Method::GET, MARKS, Some(&agent)).await;
    assert_eq!(asked.0, 403);
    let asked = d.send(Method::PUT, MARKS, Some(&agent), &body).await;
    assert_eq!(asked.0, 403);
    assert_eq!(d.get(MARKS).await.1, json!({ "files": [] }));
}
