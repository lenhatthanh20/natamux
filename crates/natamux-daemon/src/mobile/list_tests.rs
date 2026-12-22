use natamux_proto::tasks::task::PullRequestStatus;

use super::*;

fn task(id: &str, state: TaskState, repo: Option<&str>, at: &str) -> Task {
    Task {
        id: id.into(),
        title: format!("Title {id}"),
        repo: repo.map(Into::into),
        stage: "implement".into(),
        state,
        updated_at: at.into(),
        ..Task::default()
    }
}

fn made(created: &str, task: Task) -> Task {
    Task {
        created_at: created.into(),
        ..task
    }
}

/// The phone list keeps its names, groups and keys. T-0513: needs-you first, then newest created
/// (ties by id desc), as the desktop's `newest_first`; the update time does not move a row.
#[test]
fn the_task_list_keeps_its_shape_and_order() {
    let names = HashMap::from([
        ("default".to_string(), "Main".to_string()),
        ("other".to_string(), "Other".to_string()),
    ]);
    let rows = [
        made("c05", task("T-0001", TaskState::Running, None, "t10")),
        made(
            "c01",
            task("T-0002", TaskState::NeedsInput, Some("other"), "t09"),
        ),
        made(
            "c05",
            task("T-0003", TaskState::Running, Some("gone"), "t01"),
        ),
        made("c07", task("T-0004", TaskState::Running, None, "t02")),
    ]
    .iter()
    .map(row_of)
    .collect();
    let body = list_body(rows, &names);
    let want = json!({ "tasks": [
        {
            "id": "T-0002", "title": "Title T-0002", "project": "Other",
            "stage": "implement", "state": "needs-input", "group": "needs-you", "waits": null,
            "parentId": null,
            "since": "t09", "createdAt": "c01", "updatedAt": "t09",
        },
        {
            "id": "T-0004", "title": "Title T-0004", "project": "Main",
            "stage": "implement", "state": "running", "group": "working", "waits": null,
            "parentId": null,
            "since": "t02", "createdAt": "c07", "updatedAt": "t02",
        },
        {
            "id": "T-0003", "title": "Title T-0003", "project": "",
            "stage": "implement", "state": "running", "group": "working", "waits": null,
            "parentId": null,
            "since": "t01", "createdAt": "c05", "updatedAt": "t01",
        },
        {
            "id": "T-0001", "title": "Title T-0001", "project": "Main",
            "stage": "implement", "state": "running", "group": "working", "waits": null,
            "parentId": null,
            "since": "t10", "createdAt": "c05", "updatedAt": "t10",
        },
    ] });
    assert_eq!(body, want);
}

/// Regression: the phone listed open tasks without a workspace, which the sidebar hides.
#[test]
fn lists_only_tasks_the_sidebar_shows() {
    let with = |state| Task {
        workspace: Some("/w".into()),
        ..task("T-0001", state, None, "t1")
    };
    assert!(listed(&with(TaskState::Ready)));
    assert!(!listed(&task("T-0002", TaskState::Ready, None, "t1")));
    assert!(!listed(&with(TaskState::Done)));
    assert!(!listed(&with(TaskState::Cancelled)));
}

#[test]
fn the_pull_request_has_a_link_only_over_https() {
    let with = |url: &str, pr_status| Task {
        pr: Some(url.into()),
        pr_status,
        ..task("T-0001", TaskState::Review, None, "t1")
    };
    let failing = PullRequestStatus {
        state: "open".into(),
        checks: "failing".into(),
        ..PullRequestStatus::default()
    };
    let url = "https://github.com/o/r/pull/851";
    assert_eq!(
        pr_view(&with(url, Some(failing))),
        Some(json!({ "number": 851, "url": url, "state": "open", "checks": "failing" }))
    );
    assert_eq!(
        pr_view(&with("http://example.com/o/r", None)),
        Some(json!({ "number": null, "url": null, "state": null, "checks": null }))
    );
    assert_eq!(
        pr_view(&task("T-0002", TaskState::Review, None, "t1")),
        None
    );
}

/// T-0489: a task that waits for approval needs the user on the phone, first in the list.
#[test]
fn a_task_in_review_waits_for_approve_in_needs_you() {
    assert_eq!(group(TaskState::Review), "needs-you");
    let rows = [
        task("T-0001", TaskState::Running, None, "t10"),
        task("T-0002", TaskState::Review, None, "t01"),
    ]
    .iter()
    .map(row_of)
    .collect();
    let body = list_body(rows, &HashMap::new());
    let first = &body["tasks"][0];
    assert_eq!(first["id"], "T-0002");
    assert_eq!(first["group"], "needs-you");
    assert_eq!(first["waits"], "approve");
    assert_eq!(body["tasks"][1]["waits"], Value::Null);
}
