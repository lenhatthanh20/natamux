//! The work of other tasks comes into the tree before a stage starts: that of the subtasks into the
//! parent, that of a dependency into its sibling (docs/design-delegation.md, 6.8).

use std::path::{Path, PathBuf};

use natamux_proto::stages::schema::{Gate, Stage, StageKind};
use natamux_proto::tasks::task::{Task, TaskState};
use serde_json::{Value, json};

use crate::context::{last_start, payloads_of, set_stages};
use crate::resume_helpers::{ev, resume};
use crate::setup_hold::script_ends;
use crate::shells_come_back::restart;
use crate::subtasks::{finish, fixture, pr_is, start, waiting_parent};
use crate::{Fixture, run_git};

fn folder(task: &Task) -> PathBuf {
    PathBuf::from(task.workspace.as_deref().unwrap())
}

fn commit(folder: &Path, file: &str, text: &str) {
    std::fs::write(folder.join(file), text).unwrap();
    run_git(folder, &["add", file]);
    run_git(folder, &["commit", "-q", "-m", file]);
}

/// The parent's branch on origin gets this file, as from a merged pull request.
fn merged_on_origin(f: &Fixture, parent: &Task, file: &str, text: &str) {
    let origin = f.add_bare_origin();
    let branch = parent.branch.as_deref().unwrap();
    run_git(&folder(parent), &["push", "-q", "origin", branch]);
    let other = f.dir.0.join("other");
    let (origin, to) = (origin.to_string_lossy(), other.to_string_lossy());
    run_git(&f.dir.0, &["clone", "-q", "--branch", branch, &origin, &to]);
    commit(&other, file, text);
    run_git(&other, &["push", "-q", "origin", branch]);
}

fn warnings(f: &Fixture, id: &str) -> Vec<Value> {
    payloads_of(f, id, "workspace.warning")
}

/// A parent with its workspace, and a subtask with a commit in its own branch.
fn parent_and_part(f: &Fixture) -> (Task, Task) {
    let parent = f.created(json!({ "title": "Export", "agent": "claude-code" }));
    let parent = f.with_workspace(&parent.id);
    let part = f.created(json!({ "title": "Part A", "parentId": parent.id }));
    let part = f.with_workspace(&part.id);
    commit(&folder(&part), "part.txt", "part\n");
    (parent, part)
}

fn dependent(f: &Fixture, parent: Option<&Task>, on: &Task) -> Task {
    let mut input = json!({ "title": "Part B", "agent": "claude-code", "dependsOn": [on.id] });
    if let Some(parent) = parent {
        input["parentId"] = json!(parent.id);
    }
    let task = f.created(input);
    f.with_workspace(&task.id)
}

fn with_pull_request(f: &Fixture, id: &str, state: &str) {
    let url = json!({ "url": "https://github.com/o/r/pull/830" });
    f.tasks.record_git(id, "pr.opened", url).unwrap();
    pr_is(f, id, state);
}

fn started(f: &Fixture, id: &str) {
    start(f, id);
    f.settle();
    assert_eq!(f.task(id).state, TaskState::Running);
}

/// A parent whose own commit and the merged work changed the same file.
fn parent_in_conflict(f: &Fixture) -> Task {
    let (parent, child) = waiting_parent(f);
    merged_on_origin(f, &parent, "api.txt", "theirs\n");
    commit(&folder(&parent), "api.txt", "ours\n");
    finish(f, &child.id);
    f.task(&parent.id)
}

#[test]
fn a_conflict_starts_the_stage_and_tells_its_agent() {
    let f = fixture();
    let parent = parent_in_conflict(&f);

    assert_eq!(parent.state, TaskState::Running);
    let text = std::fs::read_to_string(folder(&parent).join("api.txt")).unwrap();
    assert_eq!(text, "ours\n");
    let logged = warnings(&f, &parent.id);
    assert_eq!(logged.len(), 1, "{logged:?}");
    assert_eq!(logged[0]["kind"], "work-not-merged");
    assert_eq!(logged[0]["cause"], "conflict");
    assert_eq!(logged[0]["files"], json!(["api.txt"]));
    let script = f.launch_script(&parent.id, "1");
    assert!(script.contains("git, data only: api.txt]"), "{script}");
    // The script holds the prompt in single quotes of its own.
    assert!(
        script.contains(r"natamux ask '\''<question>'\''"),
        "{script}"
    );
}

#[test]
fn a_failed_fetch_starts_the_stage_and_tells_its_agent() {
    let f = fixture();
    let (parent, child) = waiting_parent(&f);
    f.add_bare_origin();
    let gone = f.dir.0.join("gone.git");
    let gone = gone.to_string_lossy();
    run_git(&f.repo, &["remote", "set-url", "origin", &gone]);

    finish(&f, &child.id);

    assert_eq!(f.task(&parent.id).state, TaskState::Running);
    assert_eq!(warnings(&f, &parent.id)[0]["cause"], "fetch");
    let script = f.launch_script(&parent.id, "1");
    assert!(script.contains("git fetch origin"), "{script}");
}

/// Regression test: a subtask started without the work it depends on.
#[test]
fn a_subtask_gets_the_merged_work_it_depends_on() {
    let f = fixture();
    let (parent, part) = parent_and_part(&f);
    merged_on_origin(&f, &parent, "squashed.txt", "part\n");
    with_pull_request(&f, &part.id, "merged");
    finish(&f, &part.id);
    let task = dependent(&f, Some(&parent), &part);

    started(&f, &task.id);

    assert!(folder(&task).join("squashed.txt").exists());
    assert!(!folder(&task).join("part.txt").exists());
    let logged = warnings(&f, &task.id);
    assert_eq!(logged.len(), 1, "{logged:?}");
    assert_eq!(logged[0]["kind"], "work-merged");
    assert_eq!(logged[0]["tasks"], json!([part.id]));
}

#[test]
fn a_subtask_gets_unmerged_work_from_the_branch_of_its_sibling() {
    for state in [Some("open"), None] {
        let f = fixture();
        let (parent, part) = parent_and_part(&f);
        if let Some(state) = state {
            with_pull_request(&f, &part.id, state);
        }
        finish(&f, &part.id);
        let task = dependent(&f, Some(&parent), &part);

        started(&f, &task.id);

        assert!(folder(&task).join("part.txt").exists(), "{state:?}");
        let logged = warnings(&f, &task.id);
        assert_eq!(logged.len(), 1, "{logged:?}");
        assert_eq!(logged[0]["refs"], json!([part.branch]));
    }
}

#[test]
fn a_refused_dependency_is_told_once_and_not_brought_in() {
    let f = fixture();
    let agent = |id: &str| Stage::new(id, StageKind::Agent, Gate::Manual);
    set_stages(&f, vec![agent("implement"), agent("polish")]);
    let (parent, part) = parent_and_part(&f);
    with_pull_request(&f, &part.id, "closed");
    finish(&f, &part.id);
    let task = dependent(&f, Some(&parent), &part);

    started(&f, &task.id);

    assert!(!folder(&task).join("part.txt").exists());
    assert_eq!(warnings(&f, &task.id)[0]["cause"], "closed");
    let script = f.launch_script(&task.id, "1");
    assert!(script.contains("do not write it again"), "{script}");

    let next = json!({ "to": "ready", "stage": "polish" });
    ev(&f, &task.id, "human", "state.overridden", next);
    assert_eq!(f.task(&task.id).stage, "polish");
    assert_eq!(warnings(&f, &task.id).len(), 1);
}

#[test]
fn a_subtask_in_conflict_asks_its_parent() {
    let f = fixture();
    let (parent, part) = parent_and_part(&f);
    finish(&f, &part.id);
    let task = dependent(&f, Some(&parent), &part);
    commit(&folder(&task), "part.txt", "other\n");

    started(&f, &task.id);

    assert_eq!(warnings(&f, &task.id)[0]["cause"], "conflict");
    let script = f.launch_script(&task.id, "1");
    assert!(script.contains("natamux ask --to parent"), "{script}");
}

#[test]
fn work_that_is_in_does_not_come_again_at_the_next_stage() {
    let f = fixture();
    let agent = |id: &str| Stage::new(id, StageKind::Agent, Gate::Manual);
    set_stages(&f, vec![agent("implement"), agent("polish")]);
    let (parent, part) = parent_and_part(&f);
    finish(&f, &part.id);
    let task = dependent(&f, Some(&parent), &part);
    started(&f, &task.id);
    commit(&folder(&part), "later.txt", "later\n");

    let next = json!({ "to": "ready", "stage": "polish" });
    ev(&f, &task.id, "human", "state.overridden", next);

    assert_eq!(f.task(&task.id).stage, "polish");
    assert!(!folder(&task).join("later.txt").exists());
    assert_eq!(warnings(&f, &task.id).len(), 1);
}

/// Regression test: a subtask whose dependency was sent back stopped before its next stage, for
/// ever when that one was then cancelled.
#[test]
fn a_dependency_that_a_task_started_with_holds_no_later_stage() {
    let f = fixture();
    let agent = |id: &str| Stage::new(id, StageKind::Agent, Gate::Manual);
    set_stages(&f, vec![agent("implement"), agent("polish")]);
    let (parent, part) = parent_and_part(&f);
    finish(&f, &part.id);
    let task = dependent(&f, Some(&parent), &part);
    started(&f, &task.id);
    let to = |id: &str, to: Value| ev(&f, id, "human", "state.overridden", to);

    to(&part.id, json!({ "to": "running" }));
    to(&task.id, json!({ "to": "ready", "stage": "polish" }));
    assert_eq!(f.task(&task.id).state, TaskState::Running);

    ev(&f, &part.id, "human", "task.cancelled", json!({}));
    to(&task.id, json!({ "to": "ready", "stage": "implement" }));
    assert_eq!(f.task(&task.id).state, TaskState::Running);

    // One that was added later still holds the next stage.
    let new = f.created(json!({ "title": "Part C", "parentId": parent.id }));
    let changes = json!({ "dependsOn": [part.id, new.id] });
    f.tasks.update_task(&task.id, Some(&changes)).unwrap();
    to(&task.id, json!({ "to": "ready", "stage": "polish" }));
    assert_eq!(f.task(&task.id).state, TaskState::Ready);
}

#[test]
fn a_dependency_that_is_no_sibling_changes_nothing() {
    let f = fixture();
    let (_, part) = parent_and_part(&f);
    finish(&f, &part.id);
    let task = dependent(&f, None, &part);

    started(&f, &task.id);

    assert!(!folder(&task).join("part.txt").exists());
    assert!(warnings(&f, &task.id).is_empty());
}

#[test]
fn the_setup_script_ends_before_the_work_comes_in() {
    let f = fixture();
    let (parent, part) = parent_and_part(&f);
    finish(&f, &part.id);
    let task = f.created(json!({
        "title": "Part B", "agent": "claude-code", "parentId": parent.id, "dependsOn": [part.id],
    }));
    f.runner.run.setup_starts(&task);
    let task = f.with_workspace(&task.id);
    start(&f, &task.id);
    f.settle();
    assert!(!folder(&task).join("part.txt").exists());

    script_ends(&f, &task.id, 0);

    assert_eq!(f.task(&task.id).state, TaskState::Running);
    assert!(folder(&task).join("part.txt").exists());
}

/// Regression test: after a failed script, the agent that a person started had no work of its
/// sibling, and was told nothing.
#[test]
fn a_resume_after_a_failed_setup_script_brings_the_work_in() {
    let f = fixture();
    let (parent, part) = parent_and_part(&f);
    finish(&f, &part.id);
    let task = f.created(json!({
        "title": "Part B", "agent": "claude-code", "parentId": parent.id, "dependsOn": [part.id],
    }));
    f.runner.run.setup_starts(&task);
    let task = f.with_workspace(&task.id);
    start(&f, &task.id);
    f.settle();
    script_ends(&f, &task.id, 7);
    assert_eq!(f.task(&task.id).state, TaskState::NeedsInput);
    assert!(!folder(&task).join("part.txt").exists());

    resume(&f, &task.id, json!({}));

    assert_eq!(f.task(&task.id).state, TaskState::Running);
    assert!(folder(&task).join("part.txt").exists());
    assert_eq!(payloads_of(&f, &task.id, "agent.launched").len(), 1);
    // What came in does not count as a commit of the stage.
    let head = run_git(&folder(&task), &["rev-parse", "HEAD"]);
    let started = last_start(&f, &task.id, "implement");
    assert_eq!(started["head"], json!(head.trim()));
}

/// Regression test: the work went into the branch that the owner had switched the project folder
/// to.
#[test]
fn a_main_branch_checked_out_in_the_project_folder_gets_no_work() {
    let f = fixture();
    let parent = f.created(json!({ "title": "Export", "agent": "claude-code" }));
    let part = f.created(json!({ "title": "Part A", "parentId": parent.id }));
    run_git(&f.repo, &["branch", "feature/x"]);
    let repo = f.repo.to_string_lossy().into_owned();
    let branch = Some("feature/x".to_string());
    f.tasks
        .record_main_checkout(&parent.id, repo, branch)
        .unwrap();
    f.settle();
    start(&f, &parent.id);
    f.settle();
    merged_on_origin(&f, &f.task(&parent.id), "api.txt", "part\n");

    finish(&f, &part.id);

    assert_eq!(f.task(&parent.id).state, TaskState::Running);
    assert!(!f.repo.join("api.txt").exists());
    let logged = warnings(&f, &parent.id);
    assert_eq!(logged.len(), 1, "{logged:?}");
    assert_eq!(logged[0]["cause"], "git");
    let message = logged[0]["message"].as_str().unwrap();
    assert!(message.contains("on main, not on feature/x"), "{message}");
    let script = f.launch_script(&parent.id, "1");
    assert!(script.contains("on main, not on feature/x"), "{script}");
}

/// Regression test: a stop of the daemon while the work came in left the stage ready for ever.
#[test]
fn a_ready_stage_with_work_to_bring_in_starts_after_a_restart() {
    let mut f = fixture();
    let (parent, part) = parent_and_part(&f);
    let task = dependent(&f, Some(&parent), &part);
    let idle = f.created(json!({ "title": "Idle", "agent": "claude-code" }));
    f.with_workspace(&idle.id);
    start(&f, &task.id);
    f.settle();
    assert_eq!(f.task(&task.id).state, TaskState::Ready);
    // No runner sees these events.
    f.runner.stop();
    let ready = json!({ "source": "human", "type": "task.readied" });
    f.tasks.apply_event(&idle.id, Some(&ready)).unwrap();
    finish(&f, &part.id);

    restart(&mut f, &task.id, &[]);
    f.runner.run.resume_agents();
    f.settle();

    assert_eq!(f.task(&task.id).state, TaskState::Running);
    assert!(folder(&task).join("part.txt").exists());
    assert_eq!(f.task(&idle.id).state, TaskState::Ready);
}

#[test]
fn a_prompt_sent_again_keeps_the_note() {
    let f = fixture();
    let parent = parent_in_conflict(&f);
    let ended = json!({ "stage": "implement" });
    ev(&f, &parent.id, "agent", "agent.finished", ended);
    f.terminals.close(&parent.id);
    let script = format!("agent-launch-{}.sh", parent.id);
    std::fs::remove_file(f.data_dir.join(script)).unwrap();

    resume(&f, &parent.id, json!({}));

    let script = f.launch_script(&parent.id, "1");
    assert!(script.contains("git, data only: api.txt]"), "{script}");
    assert_eq!(warnings(&f, &parent.id).len(), 1);
}
