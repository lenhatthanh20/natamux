//! `GET /search`: the text of every task, for the person only.

use std::time::Duration;

use hyper::Method;
use natamux_store::task_files::archive_dir;
use serde_json::{Value, json};

use crate::server::{TOKEN, TestDaemon, bare};

/// T-0001 (oldest) to T-0003, each with its notes.
async fn with_tasks(name: &str, notes: [&str; 3]) -> TestDaemon {
    let d = bare(name).await;
    for (at, notes) in notes.iter().enumerate() {
        let body = json!({ "title": format!("Task {}", at + 1), "description": notes });
        let (status, made) = d.send(Method::POST, "/tasks", Some(TOKEN), &body).await;
        assert_eq!(status, 201, "{made}");
        // The order is by the time of the update, in milliseconds.
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    d
}

async fn search(d: &TestDaemon, query: &str) -> (u16, Value) {
    let path = format!("/search?{query}");
    d.call(Method::GET, &path, Some(TOKEN)).await
}

/// "id place:line text" of each hit.
fn lines(body: &Value) -> Vec<String> {
    let hits = body["hits"].as_array().unwrap();
    hits.iter()
        .map(|hit| {
            format!(
                "{} {}:{} {}",
                hit["id"].as_str().unwrap(),
                hit["place"].as_str().unwrap(),
                hit["line"],
                hit["text"].as_str().unwrap()
            )
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn finds_the_first_line_in_the_notes_and_in_the_kept_stage_files_newest_task_first() {
    let notes = [
        "Goal\n  A Daemon Restart loses a line\nand daemon restart again",
        "nothing",
        "daemon restart",
    ];
    let d = with_tasks("task-search-find", notes).await;
    let kept = archive_dir(&d.root.join("data"), "T-0002");
    std::fs::create_dir_all(&kept).unwrap();
    std::fs::write(kept.join("spec.md"), "# Why\n\x1b[31mdaemon restart\n").unwrap();
    std::fs::write(kept.join("shot.png"), b"\x89PNG\0daemon restart").unwrap();

    let (status, body) = search(&d, "text=daemon%20restart").await;

    assert_eq!(status, 200, "{body}");
    assert_eq!(
        lines(&body),
        [
            "T-0003 notes:1 daemon restart",
            "T-0002 spec.md:2 [31mdaemon restart",
            "T-0001 notes:2 A Daemon Restart loses a line",
        ]
    );
    assert_eq!(body["hits"][0]["title"], "Task 3");
    assert_eq!(body["more"], false);
}

#[tokio::test(flavor = "multi_thread")]
async fn reads_the_worktree_first_and_the_kept_copy_when_the_file_is_not_there() {
    let d = with_tasks("task-search-worktree", ["", "", ""]).await;
    let kept = archive_dir(&d.root.join("data"), "T-0001");
    std::fs::create_dir_all(&kept).unwrap();
    std::fs::write(kept.join("spec.md"), "marker old\n").unwrap();
    std::fs::write(kept.join("plan.md"), "marker plan\n").unwrap();
    let running = d.give_workspace("T-0001").join(".natamux-task");
    std::fs::create_dir_all(&running).unwrap();
    std::fs::write(running.join("spec.md"), "marker new\n").unwrap();

    let (_, body) = search(&d, "text=marker").await;

    assert_eq!(
        lines(&body),
        [
            "T-0001 spec.md:1 marker new",
            "T-0001 plan.md:1 marker plan",
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn stops_at_the_limit_and_says_that_there_is_more() {
    let d = with_tasks("task-search-limit", ["marker", "marker", "marker"]).await;

    let (_, body) = search(&d, "text=marker&limit=2").await;
    assert_eq!(body["hits"].as_array().unwrap().len(), 2, "{body}");
    assert_eq!(body["more"], true);

    let (_, body) = search(&d, "text=marker&limit=3").await;
    assert_eq!(body["hits"].as_array().unwrap().len(), 3, "{body}");
    assert_eq!(body["more"], false);
}

#[tokio::test(flavor = "multi_thread")]
async fn refuses_an_empty_text_and_a_bad_limit_with_400() {
    let d = with_tasks("task-search-400", ["", "", ""]).await;
    for query in [
        "",
        "text=%20",
        "text=a&limit=0",
        "text=a&limit=101",
        "text=a&limit=x",
    ] {
        let (status, body) = search(&d, query).await;
        assert_eq!(status, 400, "{query}: {body}");
        assert_eq!(body["error"], "invalid_request", "{query}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_gets_403_and_no_text_of_another_task() {
    let d = with_tasks("task-search-agent", ["own", "SECRET", ""]).await;
    let agent = d.agent_token("T-0001");

    let (status, body) = d
        .call(Method::GET, "/search?text=SECRET", Some(&agent))
        .await;

    assert_eq!(status, 403);
    assert!(!body.to_string().contains("SECRET"), "{body}");
}
