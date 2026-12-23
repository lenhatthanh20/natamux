//! What starts while the workspace of a task is removed, which a cleanup script makes long.

use natamux_proto::tasks::task::TaskState;
use serde_json::json;

use crate::Fixture;
use crate::group::at_build;
use crate::resume_helpers::{ev, shells};
use crate::subtasks::{fixture, start};

fn at_work(f: &Fixture, id: &str) -> usize {
    let lanes = f.task(id).lanes;
    let running = json!("running");
    lanes.values().filter(|lane| **lane == running).count()
}

/// Regression test: the removal ended the agent of one lane before the cleanup script, and that
/// free slot started the other lane in the folder that was about to go.
#[test]
fn a_lane_that_waits_for_a_slot_does_not_start_while_the_workspace_is_removed() {
    let f = Fixture::new();
    f.settings.lock().unwrap().agents.max_running_agents = Some(1);
    let task = at_build(&f);
    assert_eq!(at_work(&f, &task.id), 1);
    let run = &f.runner.run;

    run.hold_starts(&task.id, true);
    f.terminals.close(&task.id);
    f.tasks.stop_agents(&task.id).unwrap();
    f.settle();

    assert_eq!(at_work(&f, &task.id), 0);
    assert!(shells(&f, &task.id).is_empty());

    // The script failed, so the workspace stays.
    run.hold_starts(&task.id, false);
    f.settle();
    assert_eq!(at_work(&f, &task.id), 1);
    assert_eq!(shells(&f, &task.id).len(), 1);
}

#[test]
fn a_start_by_a_person_is_refused_while_the_workspace_is_removed() {
    let f = fixture();
    let task = f.created(json!({ "title": "Export", "agent": "claude-code" }));
    f.with_workspace(&task.id);
    let run = &f.runner.run;
    run.hold_starts(&task.id, true);

    let refused = run.start_by_hand(&task.id, "claude-code", None, None);

    let text = refused.unwrap_err().to_string();
    assert!(text.contains("is being removed"), "{text}");
    assert!(shells(&f, &task.id).is_empty());
}

#[test]
fn a_stage_that_is_due_during_a_refused_removal_starts_after_it_with_its_reason() {
    let f = fixture();
    let task = f.created(json!({ "title": "Export", "agent": "claude-code" }));
    let review = json!({ "to": "review", "stage": "review" });
    ev(&f, &task.id, "human", "state.overridden", review);
    f.with_workspace(&task.id);
    let run = &f.runner.run;
    run.hold_starts(&task.id, true);
    let reason = json!({ "reason": "Fix the dates" });
    ev(&f, &task.id, "human", "review.changes-requested", reason);
    assert_eq!(f.task(&task.id).state, TaskState::Ready);
    assert!(shells(&f, &task.id).is_empty());

    run.hold_starts(&task.id, false);
    f.settle();

    assert_eq!(f.task(&task.id).state, TaskState::Running);
    let script = f.launch_script(&task.id, "1");
    assert!(script.contains("What to change: Fix the dates"), "{script}");
}

#[test]
fn a_stage_that_is_due_during_a_removal_waits_for_the_next_workspace() {
    let f = fixture();
    let task = f.created(json!({ "title": "Export", "agent": "claude-code" }));
    f.with_workspace(&task.id);
    let run = &f.runner.run;
    run.hold_starts(&task.id, true);
    start(&f, &task.id);
    f.remove_workspace(&task.id);
    run.hold_starts(&task.id, false);
    f.settle();
    assert!(f.ptys().is_empty());

    f.with_workspace(&task.id);

    assert_eq!(f.task(&task.id).state, TaskState::Running);
}
