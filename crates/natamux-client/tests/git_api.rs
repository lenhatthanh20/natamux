//! The routes of the Changes and History tabs: method, path, query, body and answer, and the
//! errors of the image route.

// Test code: a failed unwrap is a failed test. clippy.toml allows it only inside #[test] fns.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod support;

use natamux_client::ClientError;
use natamux_proto::workspaces::changes::{ChangeScope, ChangeStatus, DraftSource, ImageSide};
use serde_json::json;
use support::{exchange, ok};

const UNCOMMITTED: ChangeScope = ChangeScope::Uncommitted;
const TASK: &str =
    r#"{"id":"T-0009","title":"Fix it","state":"draft","updatedAt":"2026-10-22T00:00:00.000Z"}"#;

#[test]
fn the_two_reads_ask_for_fresh_data_only_when_told() {
    let changes = r#"{"changes":[{"path":"a.ts","status":"U","added":1,"removed":0}]}"#;
    let (list, _) = ok("GET /tasks/T-0009/changes?fresh=1", changes, |client| {
        client.list_changes("T-0009", UNCOMMITTED, true)
    });
    assert_eq!(list[0].status, ChangeStatus::Untracked);
    let graph = r#"{"head":"abc","commits":[{"hash":"abc","parents":["def"],"author":"A","date":"2026-10-22T00:00:00Z","subject":"Fix","refs":["HEAD"],"onBranch":true}],"truncated":false}"#;
    let (graph, _) = ok("GET /tasks/T-0009/graph?fresh=1", graph, |client| {
        client.graph("T-0009", true)
    });
    assert_eq!(graph.commits[0].parents, ["def"]);
    assert!(graph.commits[0].on_branch);
    let (_, _) = ok("GET /tasks/T-0009/graph", r#"{"head":"abc"}"#, |client| {
        client.graph("T-0009", false)
    });
}

#[test]
fn reads_the_diff_of_a_file_with_its_path_encoded() {
    let body = r#"{"path":"src/a b.ts","status":"M","original":"old","modified":"new","binary":false,"tooLarge":false}"#;
    let (diff, sent) = ok(
        "GET /tasks/T-0009/changes/file?path=src%2Fa%20b.ts",
        body,
        |client| client.file_diff("T-0009", UNCOMMITTED, "src/a b.ts"),
    );
    assert_eq!(diff.original.as_deref(), Some("old"));
    assert_eq!(diff.modified.as_deref(), Some("new"));
    assert_eq!(sent, serde_json::Value::Null);
}

#[test]
fn the_reads_of_the_whole_branch_name_their_scope() {
    const BRANCH: ChangeScope = ChangeScope::Branch;
    let list = r#"{"changes":[]}"#;
    ok("GET /tasks/T-0009/changes?scope=branch", list, |client| {
        client.list_changes("T-0009", BRANCH, false)
    });
    let fresh = "GET /tasks/T-0009/changes?fresh=1&scope=branch";
    ok(fresh, list, |client| {
        client.list_changes("T-0009", BRANCH, true)
    });
    let diff = r#"{"path":"a.ts","status":"D","original":"old","modified":null,"binary":false,"tooLarge":false}"#;
    ok(
        "GET /tasks/T-0009/changes/file?path=a.ts&scope=branch",
        diff,
        |client| client.file_diff("T-0009", BRANCH, "a.ts"),
    );
    ok(
        "GET /tasks/T-0009/changes/image?path=a.png&side=original&scope=branch",
        "bytes",
        |client| client.file_image("T-0009", BRANCH, "a.png", ImageSide::Original),
    );
    ok(
        "GET /tasks/T-0009/blame?path=a.ts&side=original&scope=branch",
        r#"{"path":"a.ts","tracked":true,"commits":[],"runs":[]}"#,
        |client| client.blame("T-0009", BRANCH, "a.ts", ImageSide::Original),
    );
}

#[test]
fn marks_a_file_as_viewed_and_takes_the_mark_away() {
    let body = r#"{"files":[{"path":"a.ts","changed":true}]}"#;
    let (files, _) = ok("GET /tasks/T-0009/viewed-files", body, |client| {
        client.viewed_files("T-0009")
    });
    assert_eq!(files[0].path, "a.ts");
    assert!(files[0].changed);
    let route = "PUT /tasks/T-0009/viewed-files";
    for (seen, sent_id) in [(Some("abc"), json!("abc")), (None, json!(null))] {
        let (files, sent) = ok(route, body, |client| {
            client.mark_viewed("T-0009", "a.ts", seen.map(str::to_owned))
        });
        assert_eq!(files.len(), 1);
        assert_eq!(sent, json!({ "path": "a.ts", "contentId": sent_id }));
    }
}

#[test]
fn reads_the_ignored_files() {
    let body = r#"{"names":[".env","logs/"],"total":2}"#;
    let (found, _) = ok("GET /tasks/T-0009/ignored-files", body, |client| {
        client.ignored_files("T-0009")
    });
    assert_eq!(found.names, [".env", "logs/"]);
    assert_eq!(found.total, 2);
}

#[test]
fn reads_what_a_commit_changed() {
    let body = r#"{"patch":"commit abc","truncated":true}"#;
    let (shown, _) = ok("GET /tasks/T-0009/commits/0123abc", body, |client| {
        client.commit_patch("T-0009", "0123abc")
    });
    assert_eq!(shown.patch, "commit abc");
    assert!(shown.truncated);
}

#[test]
fn reads_the_blame_of_one_side() {
    let body = r#"{"path":"a b.ts","tracked":true,"commits":[{"sha":"abc","author":"Ann","time":5,"summary":"Add"}],"runs":[{"start":0,"count":2,"commit":0}]}"#;
    let (blame, _) = ok(
        "GET /tasks/T-0009/blame?path=a%20b.ts&side=original",
        body,
        |client| client.blame("T-0009", UNCOMMITTED, "a b.ts", ImageSide::Original),
    );
    assert!(blame.tracked);
    assert_eq!(blame.commits[0].author, "Ann");
    assert_eq!(blame.runs[0].count, 2);
}

#[test]
fn reads_the_bytes_of_an_image_unchanged() {
    let bytes = "\u{89}PNG\r\n\u{1a}\n\u{0}\u{7f}é";
    for (side, name) in [
        (ImageSide::Original, "original"),
        (ImageSide::Modified, "modified"),
    ] {
        let route = format!("GET /tasks/T-0009/changes/image?path=a.png&side={name}");
        let (got, _) = ok(&route, bytes, |client| {
            client.file_image("T-0009", UNCOMMITTED, "a.png", side)
        });
        assert_eq!(got, bytes.as_bytes());
    }
}

#[test]
fn an_image_that_is_too_large_or_missing_is_a_status_error() {
    let route = "GET /tasks/T-0009/changes/image?path=a.png&side=modified";
    for (status, line, message) in [
        (413, "413 Payload Too Large", "Image is larger than 5 MB"),
        (404, "404 Not Found", "No such side"),
    ] {
        let body = format!(r#"{{"message":"{message}"}}"#);
        let (answer, _) = exchange(route, line, &body, |client| {
            client.file_image("T-0009", UNCOMMITTED, "a.png", ImageSide::Modified)
        });
        assert_eq!(
            answer.unwrap_err(),
            ClientError::Status {
                status,
                message: message.into()
            }
        );
    }
}

#[test]
fn commits_with_the_message() {
    let body = format!(r#"{{"task":{TASK},"hash":"abc123"}}"#);
    let (done, sent) = ok("POST /tasks/T-0009/commit", &body, |client| {
        client.commit("T-0009", "Fix it".into())
    });
    assert_eq!(done.hash, "abc123");
    assert_eq!(done.task.id, "T-0009");
    assert_eq!(sent, json!({"message": "Fix it"}));
}

#[test]
fn asks_for_a_commit_message_with_no_body() {
    let body = r#"{"message":"Fix it","source":"agent","agent":"claude-code"}"#;
    let (draft, sent) = ok("POST /tasks/T-0009/commit-message", body, |client| {
        client.commit_message("T-0009")
    });
    assert_eq!(draft.source, DraftSource::Agent);
    assert_eq!(draft.agent, "claude-code");
    assert_eq!(sent, serde_json::Value::Null);
    let body = r#"{"message":"Update a.ts","source":"draft","agent":"","reason":"no agent"}"#;
    let (draft, _) = ok("POST /tasks/T-0009/commit-message", body, |client| {
        client.commit_message("T-0009")
    });
    assert_eq!(draft.source, DraftSource::Draft);
    assert_eq!(draft.reason.as_deref(), Some("no agent"));
}

#[test]
fn rolls_back_the_paths_and_undoes_it_with_no_body() {
    let (result, sent) = ok("POST /tasks/T-0009/rollback", r#"{"files":2}"#, |client| {
        client.rollback("T-0009", vec!["a.ts".into(), "b/c.ts".into()])
    });
    assert_eq!(result.files, 2);
    assert_eq!(sent, json!({"paths": ["a.ts", "b/c.ts"]}));
    let (result, sent) = ok(
        "POST /tasks/T-0009/rollback/undo",
        r#"{"files":2}"#,
        |client| client.undo_rollback("T-0009"),
    );
    assert_eq!(result.files, 2);
    assert_eq!(sent, serde_json::Value::Null);
}

#[test]
fn sends_text_to_the_agent() {
    let body = format!(r#"{{"task":{TASK}}}"#);
    let (task, sent) = ok("POST /tasks/T-0009/agent/message", &body, |client| {
        client.send_to_agent("T-0009", "Use a map".into())
    });
    assert_eq!(task.id, "T-0009");
    assert_eq!(sent, json!({"text": "Use a map"}));
}

#[test]
fn a_refused_write_keeps_its_status_and_message() {
    let (answer, _) = exchange(
        "POST /tasks/T-0009/commit",
        "409 Conflict",
        r#"{"message":"Nothing to commit"}"#,
        |client| client.commit("T-0009", "x".into()),
    );
    assert_eq!(
        answer.unwrap_err(),
        ClientError::Status {
            status: 409,
            message: "Nothing to commit".into()
        }
    );
}
