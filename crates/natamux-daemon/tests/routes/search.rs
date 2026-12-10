//! Search and replace in files (T-0432): `POST /tasks/:id/search` and `POST /tasks/:id/replace`.

use std::path::PathBuf;

use hyper::Method;
use serde_json::{Value, json};

use crate::git_repo::git_daemon;
use crate::server::{TOKEN, TestDaemon};

async fn with_workspace(name: &str) -> (TestDaemon, PathBuf) {
    let d = git_daemon(name).await;
    let workspace = d.task_with_workspace().await;
    (d, workspace)
}

async fn search(d: &TestDaemon, body: Value) -> (u16, Value) {
    d.post("/tasks/T-0001/search", &body).await
}

#[tokio::test(flavor = "multi_thread")]
async fn finds_the_term_in_the_files_of_the_worktree() {
    let (d, workspace) = with_workspace("search-find").await;
    let src = workspace.join("src");
    std::fs::create_dir(&src).unwrap();
    std::fs::write(src.join("a.rs"), "let foo = 1;\nfoo();\n").unwrap();

    let (status, answer) = search(&d, json!({ "term": "foo", "folder": "src" })).await;

    assert_eq!(status, 200, "{answer}");
    assert_eq!(answer["matchCount"], 2);
    assert_eq!(answer["fileCount"], 1);
    assert_eq!(answer["truncated"], Value::Null);
    let file = &answer["files"][0];
    assert_eq!(file["path"], "src/a.rs");
    assert_eq!(
        file["matches"][0],
        json!({
            "line": 1, "column": 5, "start": 4, "end": 7, "lineStart": 0,
            "lineText": "let foo = 1;", "ranges": [[4, 7]], "starts": [4],
        })
    );
    let (_, none) = search(&d, json!({ "term": "foo", "folder": "nope" })).await;
    assert_eq!(none["files"], json!([]));
}

#[tokio::test(flavor = "multi_thread")]
async fn refuses_a_bad_term_mask_or_folder_with_400() {
    let (d, _) = with_workspace("search-400").await;

    let (status, body) = search(&d, json!({ "term": "(", "regex": true })).await;
    assert_eq!(status, 400);
    assert_eq!(body["error"], "bad_regex");
    let long = "a".repeat(1001);
    for bad in [
        json!({ "term": "" }),
        json!({ "term": long }),
        json!({ "term": "a", "mask": long }),
        json!({ "term": "a", "folder": "../x" }),
        json!({ "term": "a", "folder": "/etc" }),
        json!({ "term": "a", "folder": ".git" }),
        json!({ "matchCase": true }),
    ] {
        assert_eq!(search(&d, bad.clone()).await.0, 400, "{bad}");
    }
    let (status, _) = search(&d, json!({ "term": "a".repeat(1000) })).await;
    assert_eq!(status, 200);
}

#[tokio::test(flavor = "multi_thread")]
async fn answers_404_for_an_unknown_task_and_409_without_a_workspace() {
    let d = git_daemon("search-409").await;
    d.make_task("Fix the bug").await;
    let body = json!({ "term": "foo" });

    assert_eq!(d.post("/tasks/T-0001/search", &body).await.0, 409);
    assert_eq!(d.post("/tasks/T-0099/search", &body).await.0, 404);
    let replace = json!({ "term": "foo", "files": [{ "path": "a.rs", "version": "v" }] });
    assert_eq!(d.post("/tasks/T-0001/replace", &replace).await.0, 409);
    assert_eq!(d.post("/tasks/T-0099/replace", &replace).await.0, 404);
}

#[tokio::test(flavor = "multi_thread")]
async fn replaces_the_matches_the_search_found() {
    let (d, workspace) = with_workspace("replace-files").await;
    std::fs::write(workspace.join("a.rs"), "foo foo\n").unwrap();
    std::fs::write(workspace.join("b.rs"), "foo\n").unwrap();
    let (_, found) = search(&d, json!({ "term": "foo", "mask": "*.rs" })).await;
    let a = &found["files"][0];
    let b = &found["files"][1];

    let body = json!({
        "term": "foo", "with": "bar",
        "files": [
            { "path": "a.rs", "version": a["version"], "starts": [4] },
            { "path": "b.rs", "version": "not the version" },
        ],
    });
    let (status, answer) = d.post("/tasks/T-0001/replace", &body).await;

    assert_eq!(status, 200, "{answer}");
    assert_eq!(answer["files"][0]["replaced"], 1);
    assert_eq!(answer["files"][0]["skipped"], Value::Null);
    assert_eq!(answer["files"][1]["skipped"], "changed");
    assert_ne!(b["version"], Value::Null);
    let a_text = std::fs::read_to_string(workspace.join("a.rs")).unwrap();
    assert_eq!(a_text, "foo bar\n");
    let b_text = std::fs::read_to_string(workspace.join("b.rs")).unwrap();
    assert_eq!(b_text, "foo\n");
}

#[tokio::test(flavor = "multi_thread")]
async fn refuses_a_replace_with_no_files_too_many_or_a_path_that_leaves() {
    let (d, _) = with_workspace("replace-400").await;
    let file = json!({ "path": "a.rs", "version": "v" });
    let many: Vec<Value> = (0..1001).map(|_| file.clone()).collect();

    for files in [
        json!([]),
        json!(many),
        json!([{ "path": "../a.rs", "version": "v" }]),
    ] {
        let body = json!({ "term": "foo", "files": files });
        let (status, answer) = d.post("/tasks/T-0001/replace", &body).await;
        assert_eq!(status, 400, "{answer}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_token_may_not_search_or_replace() {
    let (d, _) = with_workspace("search-agent").await;
    let agent = d.agent_token("T-0001");
    let body = json!({ "term": "foo", "files": [{ "path": "a.rs", "version": "v" }] });

    for path in ["/tasks/T-0001/search", "/tasks/T-0001/replace"] {
        let (status, _) = d.send(Method::POST, path, Some(&agent), &body).await;
        assert_eq!(status, 403, "{path}");
    }
    let (status, _) = d
        .send(Method::POST, "/tasks/T-0001/search", Some(TOKEN), &body)
        .await;
    assert_eq!(status, 200);
}
