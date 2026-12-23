//! T-0506 F2, F4, F5: the start route (`POST /tasks/:id/agent`) on a subtask, which the parent's
//! agent calls through `natamux task create --start`. F3 is in `tests/stage_runner/subtasks.rs`.

use hyper::Method;
use natamux_git::test_support::run_git;
use serde_json::{Value, json};

use crate::git_repo::git_daemon;
use crate::server::{TOKEN, TestDaemon, bare};

/// A parent (T-0001) and its subtask (T-0002).
async fn with_subtask(d: &TestDaemon) {
    d.make_task("Parent").await;
    let body = json!({ "title": "Child", "parentId": "T-0001" });
    let (status, made) = d.send(Method::POST, "/tasks", Some(TOKEN), &body).await;
    assert_eq!(status, 201, "{made}");
}

async fn start_child(d: &TestDaemon) -> (u16, Value) {
    let body = json!({ "agent": "claude-code" });
    d.send(Method::POST, "/tasks/T-0002/agent", Some(TOKEN), &body)
        .await
}

/// Waits for the work that the stage runner does on its own threads.
fn settle(d: &TestDaemon) {
    tokio::task::block_in_place(|| d.daemon.state.stages.settle());
}

async fn task(d: &TestDaemon, id: &str) -> Value {
    let (_, body) = d
        .call(Method::GET, &format!("/tasks/{id}"), Some(TOKEN))
        .await;
    body["task"].clone()
}

/// T-0506 F2: no workspace can be made, so the start answers an error, nothing moves and
/// `workspace.failed` is in the log.
#[tokio::test(flavor = "multi_thread")]
async fn leaves_the_subtask_as_it_was_when_its_workspace_cannot_be_made() {
    // The default project of `bare` is no git repository.
    let d = bare("subtask-no-workspace").await;
    with_subtask(&d).await;
    let before = task(&d, "T-0002").await;

    let (status, answer) = start_child(&d).await;

    assert!(status >= 400, "{status} {answer}");
    let after = task(&d, "T-0002").await;
    assert!(after["workspace"].is_null());
    assert_eq!(after["stage"], before["stage"]);
    assert_eq!(after["state"], before["state"]);
    assert!(d.ptys().is_empty());
    let events = d.get("/tasks/T-0002/events").await.1["events"].clone();
    let failed = events.to_string().contains("\"workspace.failed\"");
    assert!(failed, "{events}");
}

/// An agent that is not known is refused before any workspace is made, so nothing is left half
/// done.
#[tokio::test(flavor = "multi_thread")]
async fn refuses_an_unknown_agent_for_a_subtask_before_it_makes_a_workspace() {
    let d = git_daemon("subtask-bad-agent").await;
    with_subtask(&d).await;

    let body = json!({ "agent": "nope" });
    let (status, _) = d
        .send(Method::POST, "/tasks/T-0002/agent", Some(TOKEN), &body)
        .await;

    assert_eq!(status, 404);
    assert!(task(&d, "T-0002").await["workspace"].is_null());
    assert!(d.ptys().is_empty());
}

/// T-0506 F4: a subtask left to a person has `withoutAgent`; the start route clears it.
#[tokio::test(flavor = "multi_thread")]
async fn clears_without_agent_of_a_subtask_when_it_is_started() {
    let d = git_daemon("subtask-without-agent").await;
    with_subtask(&d).await;
    assert!(task(&d, "T-0002").await["withoutAgent"].is_null());
    d.daemon.state.stages.run.leave_to_person("T-0002").unwrap();
    assert_eq!(task(&d, "T-0002").await["withoutAgent"], true);

    let (status, answer) = start_child(&d).await;

    assert_eq!(status, 200, "{answer}");
    assert!(task(&d, "T-0002").await["withoutAgent"].is_null());
}

/// T-0506 F5: the workspace of a started subtask branches from the branch of its parent.
#[tokio::test(flavor = "multi_thread")]
async fn starts_the_branch_of_a_subtask_from_the_branch_of_its_parent() {
    let d = git_daemon("subtask-branch").await;
    with_subtask(&d).await;
    let (status, made) = d.post_empty("/tasks/T-0001/workspace").await;
    assert_eq!(status, 201, "{made}");
    let parent_folder = made["task"]["workspace"].as_str().unwrap().to_string();
    run_git(
        std::path::Path::new(&parent_folder),
        &["commit", "--allow-empty", "-m", "parent work"],
    );

    let (status, answer) = start_child(&d).await;

    assert_eq!(status, 200, "{answer}");
    let child_folder = answer["task"]["workspace"].as_str().unwrap().to_string();
    let head = |folder: &str| run_git(std::path::Path::new(folder), &["rev-parse", "HEAD"]);
    assert_eq!(head(&child_folder).trim(), head(&parent_folder).trim());
}

/// Regression test: the prompt of a parent's agent was typed into the turn of the subtask's agent.
#[tokio::test(flavor = "multi_thread")]
async fn the_prompt_of_a_parent_for_a_working_subtask_is_queued() {
    let d = git_daemon("subtask-prompt").await;
    with_subtask(&d).await;
    d.start_runner();
    let (status, answer) = start_child(&d).await;
    assert_eq!(status, 200, "{answer}");
    settle(&d);
    assert_eq!(task(&d, "T-0002").await["state"], "running");

    let parent = d.agent_token("T-0001");
    let body = json!({ "agent": "claude-code", "prompt": "Use the v2 API" });
    let (status, answer) = d
        .send(Method::POST, "/tasks/T-0002/agent", Some(&parent), &body)
        .await;

    assert_eq!(status, 200, "{answer}");
    assert_eq!(answer["queued"], true, "{answer}");
    let events = d.get("/tasks/T-0002/events").await.1["events"].clone();
    let events = events.as_array().unwrap();
    let of_kind = |kind: &str| events.iter().find(|each| each["event"]["type"] == kind);
    assert_eq!(
        of_kind("task.messaged").unwrap()["event"]["payload"],
        json!({ "text": "Use the v2 API", "terminal": "1", "by": "parent", "from": "T-0001" })
    );
    // Nothing started.
    assert!(answer["started"].is_null(), "{answer}");
    assert!(of_kind("subtask.started").is_none());
}

/// Regression test: the first start of a subtask was not in its log when its prompt was queued
/// behind the stage prompt.
#[tokio::test(flavor = "multi_thread")]
async fn a_first_start_with_a_prompt_logs_the_start_and_the_message() {
    let d = git_daemon("subtask-first-prompt").await;
    // Before the subtask is made, so its stage waits for a workspace.
    d.start_runner();
    with_subtask(&d).await;
    tokio::task::block_in_place(|| d.daemon.state.bus.deliver_all());
    settle(&d);
    assert!(task(&d, "T-0002").await["workspace"].is_null());

    let parent = d.agent_token("T-0001");
    let body = json!({ "agent": "claude-code", "prompt": "Use the v2 API" });
    let (status, answer) = d
        .send(Method::POST, "/tasks/T-0002/agent", Some(&parent), &body)
        .await;

    assert_eq!(status, 200, "{answer}");
    assert_eq!(answer["queued"], true, "{answer}");
    assert_eq!(answer["started"], true, "{answer}");
    let events = d.get("/tasks/T-0002/events").await.1["events"].clone();
    let events = events.as_array().unwrap();
    let of_kind = |kind: &str| events.iter().find(|each| each["event"]["type"] == kind);
    let started = &of_kind("subtask.started").unwrap()["event"]["payload"];
    assert_eq!(
        *started,
        json!({ "agent": "claude-code", "by": "parent", "from": "T-0001" })
    );
    let message = &of_kind("task.messaged").unwrap()["event"]["payload"];
    assert_eq!(message["text"], "Use the v2 API");
}

/// The agent of the subtask failed. Returns its workspace.
async fn failed_subtask(d: &TestDaemon) -> Value {
    with_subtask(d).await;
    // It starts the stage in the new workspace, so that the stage can fail.
    d.start_runner();
    let (status, answer) = start_child(d).await;
    assert_eq!(status, 200, "{answer}");
    settle(d);
    assert_eq!(task(d, "T-0002").await["state"], "running");
    let workspace = answer["task"]["workspace"].clone();
    let failed = json!({ "source": "system", "type": "agent.failed", "payload": {
        "reason": "The agent did not start", "terminal": "1",
    } });
    let (_, answer) = d.post("/tasks/T-0002/events", &failed).await;
    assert_eq!(answer["accepted"], true, "{answer}");
    assert_eq!(answer["task"]["state"], "failed", "{answer}");
    workspace
}

/// The parent's agent gives the failed stage to another agent, with a prompt: the log has both.
#[tokio::test(flavor = "multi_thread")]
async fn a_prompt_for_another_agent_of_a_failed_subtask_logs_the_start_and_the_message() {
    let d = git_daemon("subtask-other-agent").await;
    failed_subtask(&d).await;

    let parent = d.agent_token("T-0001");
    let body = json!({ "agent": "codex", "prompt": "Use the v2 API" });
    let (status, answer) = d
        .send(Method::POST, "/tasks/T-0002/agent", Some(&parent), &body)
        .await;

    assert_eq!(status, 200, "{answer}");
    assert_eq!(answer["queued"], true, "{answer}");
    assert_eq!(answer["started"], true, "{answer}");
    assert_eq!(answer["task"]["agent"], "codex", "{answer}");
    let events = d.get("/tasks/T-0002/events").await.1["events"].clone();
    let events = events.as_array().unwrap();
    let of_kind = |kind: &str| events.iter().find(|each| each["event"]["type"] == kind);
    assert_eq!(
        of_kind("subtask.started").unwrap()["event"]["payload"],
        json!({ "agent": "codex", "by": "parent", "from": "T-0001" })
    );
    let message = &of_kind("task.messaged").unwrap()["event"]["payload"];
    assert_eq!(message["text"], "Use the v2 API");
}

/// A parent's agent starts a failed subtask again: it goes on in its workspace, makes no new task
/// and the log says who did it.
#[tokio::test(flavor = "multi_thread")]
async fn the_parent_starts_a_failed_subtask_again() {
    let d = git_daemon("subtask-retry").await;
    let workspace = failed_subtask(&d).await;

    let parent = d.agent_token("T-0001");
    let body = json!({ "agent": "claude-code" });
    let (status, answer) = d
        .send(Method::POST, "/tasks/T-0002/agent", Some(&parent), &body)
        .await;

    assert_eq!(status, 200, "{answer}");
    settle(&d);
    let after = task(&d, "T-0002").await;
    assert_eq!(after["state"], "running");
    assert_eq!(after["workspace"], workspace);
    let events = d.get("/tasks/T-0002/events").await.1["events"].clone();
    let started: Vec<&Value> = events
        .as_array()
        .unwrap()
        .iter()
        .filter(|stored| stored["event"]["type"] == "subtask.started")
        .collect();
    // The owner's own start before it has no such line.
    assert_eq!(started.len(), 1);
    assert_eq!(started[0]["event"]["source"], "system");
    assert_eq!(
        started[0]["event"]["payload"],
        json!({ "agent": "claude-code", "by": "parent", "from": "T-0001" })
    );
}

/// `natamux task back` through the route: the agent works in the same workspace again.
#[tokio::test(flavor = "multi_thread")]
async fn the_parent_sends_a_done_subtask_back() {
    let d = git_daemon("subtask-back").await;
    with_subtask(&d).await;
    d.start_runner();
    let (status, answer) = start_child(&d).await;
    assert_eq!(status, 200, "{answer}");
    settle(&d);
    let workspace = answer["task"]["workspace"].clone();
    let payload = json!({ "to": "done", "stage": "implement" });
    let done = json!({ "source": "human", "type": "state.overridden", "payload": payload });
    let (_, answer) = d.post("/tasks/T-0002/events", &done).await;
    assert_eq!(answer["task"]["state"], "done", "{answer}");
    settle(&d);

    let parent = d.agent_token("T-0001");
    let body = json!({ "to": "implement", "text": "Add tests" });
    let (status, answer) = d
        .send(Method::POST, "/tasks/T-0002/back", Some(&parent), &body)
        .await;

    assert_eq!(status, 200, "{answer}");
    settle(&d);
    let child = task(&d, "T-0002").await;
    assert_eq!(child["stage"], "implement", "{child}");
    assert_eq!(child["state"], "running", "{child}");
    assert_eq!(child["workspace"], workspace);
}
