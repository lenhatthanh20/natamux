//! T-0422: the stage files of every type, and the raw bytes of one for the Docs image view.

use hyper::Method;
use serde_json::json;

use crate::server::{TOKEN, TestDaemon, bare};

const PNG: [u8; 9] = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0];

async fn raw(d: &TestDaemon, name: &str) -> (u16, hyper::HeaderMap, Vec<u8>) {
    let path = format!("/tasks/T-0001/files/{name}/raw");
    d.exchange(Method::GET, &path, Some(TOKEN), None).await
}

#[tokio::test(flavor = "multi_thread")]
async fn lists_reads_and_writes_files_that_are_not_markdown() {
    let d = bare("stage-any").await;
    d.make_task("A").await;
    let stage = d.give_workspace("T-0001").join(".natamux-task");
    std::fs::create_dir_all(&stage).unwrap();
    std::fs::write(stage.join("report.html"), "<p>r</p>").unwrap();
    std::fs::write(stage.join("spec.md"), "s").unwrap();
    std::fs::write(stage.join(".DS_Store"), "x").unwrap();

    let (_, list) = d
        .call(Method::GET, "/tasks/T-0001/files", Some(TOKEN))
        .await;
    let names: Vec<&str> = list["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| file["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["report.html", "spec.md"]);
    let (status, file) = d
        .call(Method::GET, "/tasks/T-0001/files/report.html", Some(TOKEN))
        .await;
    assert_eq!((status, file["text"].as_str()), (200, Some("<p>r</p>")));
    let body = json!({ "text": "new" });
    let (status, _) = d
        .send(
            Method::PUT,
            "/tasks/T-0001/files/notes.txt",
            Some(TOKEN),
            &body,
        )
        .await;
    assert_eq!(status, 200);
    assert_eq!(
        std::fs::read_to_string(stage.join("notes.txt")).unwrap(),
        "new"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn sends_the_raw_bytes_of_an_image_with_its_type() {
    let d = bare("stage-raw").await;
    d.make_task("A").await;
    let stage = d.give_workspace("T-0001").join(".natamux-task");
    std::fs::create_dir_all(&stage).unwrap();
    std::fs::write(stage.join("shot.png"), PNG).unwrap();

    let (status, headers, bytes) = raw(&d, "shot.png").await;

    assert_eq!(status, 200);
    assert_eq!(headers["content-type"], "image/png");
    assert!(headers.get("content-disposition").is_none());
    assert_eq!(headers["x-content-type-options"], "nosniff");
    assert_eq!(bytes, PNG);
}

#[tokio::test(flavor = "multi_thread")]
async fn sends_a_page_only_as_a_download_and_refuses_a_missing_or_large_file() {
    let d = bare("stage-raw-page").await;
    d.make_task("A").await;
    let stage = d.give_workspace("T-0001").join(".natamux-task");
    std::fs::create_dir_all(&stage).unwrap();
    std::fs::write(stage.join("report.html"), "<script>1</script>").unwrap();
    let big = std::fs::File::create(stage.join("big.png")).unwrap();
    big.set_len(20_000_001).unwrap();

    let (status, headers, _) = raw(&d, "report.html").await;
    assert_eq!(status, 200);
    assert_eq!(headers["content-type"], "application/octet-stream");
    assert_eq!(
        headers["content-disposition"],
        "attachment; filename=\"report.html\""
    );
    assert_eq!(raw(&d, "none.png").await.0, 404);
    assert_eq!(raw(&d, "big.png").await.0, 400);
    assert_eq!(raw(&d, "a%20b.png").await.0, 400);
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn never_follows_a_link_for_the_raw_bytes() {
    let d = bare("stage-raw-link").await;
    d.make_task("A").await;
    let work = d.give_workspace("T-0001");
    let stage = work.join(".natamux-task");
    std::fs::create_dir_all(&stage).unwrap();
    std::fs::write(work.join("secret.png"), PNG).unwrap();
    std::os::unix::fs::symlink(work.join("secret.png"), stage.join("shot.png")).unwrap();

    assert_eq!(raw(&d, "shot.png").await.0, 404);
}
