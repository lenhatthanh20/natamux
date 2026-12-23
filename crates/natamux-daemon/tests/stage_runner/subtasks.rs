//! `describe('a parent with subtasks')` of `stage-runner.test.ts`.

use natamux_daemon::stages::act::StageActionInput;
use natamux_proto::stages::schema::{Gate, Stage, StageKind};
use natamux_proto::tasks::task::{PullRequestStatus, Task, TaskState};
use natamux_stages::actions::StageAction;
use serde_json::json;

use crate::context::{payloads_of, set_stages};
use crate::shells_come_back::restart;
use crate::{Fixture, run_git};

/// The `beforeEach` of the group.
pub fn fixture() -> Fixture {
    let f = Fixture::new();
    set_stages(
        &f,
        vec![
            Stage::new("implement", StageKind::Agent, Gate::Manual),
            Stage::new("review", StageKind::Review, Gate::Manual),
        ],
    );
    f
}

pub fn start(f: &Fixture, id: &str) -> Task {
    f.runner
        .run
        .act(id, StageAction::Start, &StageActionInput::default())
        .unwrap()
}

/// A parent whose Implement waits to start in its workspace, and one draft subtask.
pub fn waiting_parent(f: &Fixture) -> (Task, Task) {
    let task = f.created(json!({ "title": "Export", "agent": "claude-code" }));
    let child = f
        .tasks
        .create_task(
            Some(&json!({ "title": "Part A", "parentId": task.id })),
            &[],
            true,
        )
        .unwrap();
    f.with_workspace(&task.id);
    let parent = start(f, &task.id);
    f.settle();
    (f.task(&parent.id), child)
}

pub fn finish(f: &Fixture, id: &str) {
    f.apply(
        id,
        json!({ "source": "human", "type": "state.overridden", "payload": { "to": "done" } }),
    );
}

/// The remote copy of the parent's branch got a merged subtask.
fn merged_on_remote(f: &Fixture, parent: &Task) {
    let origin = f.add_bare_origin();
    let workspace = std::path::PathBuf::from(parent.workspace.as_deref().unwrap());
    let branch = parent.branch.as_deref().unwrap();
    run_git(&workspace, &["push", "-u", "origin", branch]);
    let other = f.dir.0.join("other");
    let origin_text = origin.to_string_lossy().into_owned();
    let other_text = other.to_string_lossy().into_owned();
    run_git(
        &f.dir.0,
        &["clone", "--branch", branch, &origin_text, &other_text],
    );
    run_git(&other, &["commit", "--allow-empty", "-m", "merged subtask"]);
    run_git(&other, &["push", "origin", branch]);
}

#[test]
fn starts_a_new_stage_once_its_open_subtasks_are_done() {
    let f = fixture();
    let (parent, child) = waiting_parent(&f);
    assert_eq!(
        (parent.stage.as_str(), parent.state),
        ("implement", TaskState::Draft)
    );
    assert!(f.ptys().is_empty());

    // A summary does not end the subtask: the parent still waits.
    f.tasks
        .record_summary(&child.id, "Did part A.", "implement", false, "agent")
        .unwrap();
    f.bus.deliver_all();
    f.settle();
    assert_eq!(f.task(&parent.id).state, TaskState::Draft);
    assert!(f.ptys().is_empty());

    finish(&f, &child.id);

    assert_eq!(f.task(&parent.id).state, TaskState::Running);
    assert_eq!(f.ptys().len(), 1);
}

#[test]
fn stops_waiting_when_its_subtask_is_cancelled_or_deleted() {
    let f = fixture();
    let (parent, child) = waiting_parent(&f);
    let other = f
        .tasks
        .create_task(
            Some(&json!({ "title": "Part B", "parentId": parent.id })),
            &[],
            true,
        )
        .unwrap();

    f.apply(
        &child.id,
        json!({ "source": "human", "type": "task.cancelled" }),
    );
    assert_eq!(f.task(&parent.id).state, TaskState::Draft);

    f.tasks.delete_task(&other.id).unwrap();
    f.bus.deliver_all();
    f.settle();
    assert_eq!(f.task(&parent.id).state, TaskState::Running);
}

#[test]
fn does_not_stop_a_stage_that_runs_when_a_subtask_is_added() {
    let f = fixture();
    let task = f.created(json!({ "title": "Export", "agent": "claude-code" }));
    f.with_workspace(&task.id);
    start(&f, &task.id);
    f.settle();
    assert_eq!(f.task(&task.id).state, TaskState::Running);
    f.tasks
        .create_task(
            Some(&json!({ "title": "Part A", "parentId": task.id })),
            &[],
            true,
        )
        .unwrap();
    f.bus.deliver_all();
    f.settle();

    assert_eq!(f.task(&task.id).state, TaskState::Running);
    assert!(!f.pty(0).killed());
}

#[test]
fn pulls_the_merged_work_of_its_subtasks_before_the_stage_starts() {
    let f = fixture();
    let (parent, child) = waiting_parent(&f);
    merged_on_remote(&f, &parent);

    finish(&f, &child.id);

    assert_eq!(f.task(&parent.id).state, TaskState::Running);
    let workspace = std::path::PathBuf::from(parent.workspace.as_deref().unwrap());
    assert_eq!(
        run_git(&workspace, &["log", "-1", "--format=%s"]).trim(),
        "merged subtask"
    );
}

#[test]
fn merges_the_work_of_its_subtasks_into_local_commits() {
    let f = fixture();
    let (parent, child) = waiting_parent(&f);
    merged_on_remote(&f, &parent);
    let workspace = std::path::PathBuf::from(parent.workspace.as_deref().unwrap());
    run_git(&workspace, &["commit", "--allow-empty", "-m", "local only"]);

    finish(&f, &child.id);

    assert_eq!(f.task(&parent.id).state, TaskState::Running);
    assert_eq!(f.ptys().len(), 1);
    let parents = run_git(&workspace, &["log", "-1", "--format=%P"]);
    assert_eq!(parents.split_whitespace().count(), 2);
    let warnings = payloads_of(&f, &parent.id, "workspace.warning");
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert_eq!(warnings[0]["kind"], "work-merged");
    assert_eq!(warnings[0]["tasks"], json!([child.id]));
}

pub fn pr_is(f: &Fixture, id: &str, state: &str) {
    let status = PullRequestStatus {
        state: state.into(),
        checks: "passing".into(),
        ..PullRequestStatus::default()
    };
    f.tasks.record_pull_request_status(id, status).unwrap();
    f.settle();
}

/// A waiting parent whose subtask is done with an open pull request, and
/// `agents.waitForMergedSubtasks`.
fn parent_with_an_unmerged_subtask(f: &Fixture, wait: bool) -> (Task, Task) {
    f.settings.lock().unwrap().agents.wait_for_merged_subtasks = wait;
    let (parent, child) = waiting_parent(f);
    let url = json!({ "url": "https://github.com/o/r/pull/830" });
    f.tasks.record_git(&child.id, "pr.opened", url).unwrap();
    pr_is(f, &child.id, "open");
    finish(f, &child.id);
    (f.task(&parent.id), child)
}

#[test]
fn an_unmerged_subtask_holds_the_next_stage_only_with_the_setting() {
    let f = fixture();
    let (parent, _) = parent_with_an_unmerged_subtask(&f, false);
    assert_eq!(parent.state, TaskState::Running);

    for end in ["merged", "closed"] {
        let f = fixture();
        let (parent, child) = parent_with_an_unmerged_subtask(&f, true);
        assert_eq!(parent.state, TaskState::Draft);
        assert!(f.ptys().is_empty());
        pr_is(&f, &child.id, end);
        assert_eq!(f.task(&parent.id).state, TaskState::Running, "{end}");
    }
}

/// Regression test: a restart forgot that a ready stage waited for its subtasks, so it never
/// started.
#[test]
fn a_ready_stage_waits_for_its_subtasks_again_after_a_restart() {
    let mut f = fixture();
    let (parent, child) = waiting_parent(&f);
    f.apply(
        &parent.id,
        json!({ "source": "human", "type": "task.readied" }),
    );
    assert_eq!(f.task(&parent.id).state, TaskState::Ready);
    restart(&mut f, &parent.id, &[]);
    f.runner.run.resume_agents();
    f.settle();
    assert_eq!(f.task(&parent.id).state, TaskState::Ready);

    finish(&f, &child.id);

    assert_eq!(f.task(&parent.id).state, TaskState::Running);
}

/// T-0506 F3 (design 6.6): `task create --start` makes the workspace, then the agent does not
/// start. The start fails, the workspace stays and no agent runs.
#[test]
fn keeps_the_workspace_of_a_subtask_whose_agent_does_not_start() {
    let f = Fixture::new();
    let parent = f.created(json!({ "title": "Export", "agent": "claude-code" }));
    let child = f.created(json!({ "title": "Part A", "parentId": parent.id }));
    f.fail_spawn(|_, _| true);
    let make = || {
        f.with_workspace(&child.id);
        Ok(())
    };

    let started = f
        .runner
        .run
        .start_by_hand(&child.id, "claude-code", None, Some(&make));
    f.settle();

    assert!(started.is_err(), "{started:?}");
    assert!(f.task(&child.id).workspace.is_some());
    assert!(!f.runner.run.agent_runs(&child.id, "1"));
}
