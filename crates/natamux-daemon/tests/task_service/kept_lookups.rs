//! The lookups the store keeps next to the tasks (B-K5, B-W3 of the performance audit): they must
//! give what the old pass over every task gave.

use natamux_core::tasks::dependencies::{open_subtasks, waiting_on};
use natamux_daemon::tasks::store::Blockers;

use super::*;

#[test]
fn the_next_id_after_a_restart_counts_the_task_files_and_a_delete() {
    let fx = Fixture::new();
    for title in ["One", "Two", "Three"] {
        create(&fx.service, title);
    }
    let started = fx.started(None);

    assert_eq!(create(&started, "Four").id, "T-0004");
    started.delete_task("T-0004").unwrap();
    assert_eq!(create(&started, "Four again").id, "T-0004");
    started.delete_task("T-0002").unwrap();
    assert_eq!(create(&started, "Five").id, "T-0005");
}

#[test]
fn a_delete_changes_only_the_subtasks_and_the_dependents() {
    let fx = Fixture::new();
    let parent = create(&fx.service, "Parent");
    let child = create_with(
        &fx.service,
        json!({ "title": "Child", "parentId": parent.id }),
    );
    let after = create_with(
        &fx.service,
        json!({ "title": "After", "dependsOn": [parent.id] }),
    );
    let other = create(&fx.service, "Other");
    fx.clear_messages();

    let changed = fx.service.delete_task(&parent.id).unwrap();

    let mut changed_ids = ids(&changed);
    changed_ids.sort();
    assert_eq!(changed_ids, [child.id.clone(), after.id.clone()]);
    assert_eq!(fx.service.get_task(&child.id).unwrap().parent_id, None);
    assert!(
        fx.service
            .get_task(&after.id)
            .unwrap()
            .depends_on
            .is_empty()
    );
    assert_eq!(fx.service.get_task(&other.id).unwrap(), other);
    assert_eq!(event_kinds(&fx.service, &other.id), ["task.created"]);
    // Two edits, then the delete.
    assert_eq!(fx.messages().len(), 3);
}

#[test]
fn the_blockers_are_what_the_list_versions_give() {
    let fx = Fixture::new();
    let first = create(&fx.service, "First");
    let task = create_with(
        &fx.service,
        json!({ "title": "Task", "dependsOn": [first.id] }),
    );
    let child = create_with(
        &fx.service,
        json!({ "title": "Child", "parentId": task.id }),
    );

    let all = fx.service.list_tasks(None).unwrap();
    let blockers = fx.service.blockers(&task).unwrap();
    assert_eq!(
        blockers,
        Blockers {
            waiting_on: waiting_on(&task, &all),
            open_subtasks: open_subtasks(&task, &all),
            unmerged_subtasks: Vec::new(),
            done_subtasks: Vec::new(),
        }
    );
    assert_eq!(blockers.open_subtasks, [child.id]);
    assert_eq!(fx.service.blockers_of(&task.id).unwrap(), Some(blockers));
    assert_eq!(fx.service.blockers_of("T-0098").unwrap(), None);
    // The first task has no blockers.
    let free = fx.service.blockers_of(&first.id).unwrap().unwrap();
    assert!(free.waiting_on.is_empty() && free.open_subtasks.is_empty());
}
