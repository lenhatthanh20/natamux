//! The group 'updateTask'.

use natamux_proto::tasks::task::TaskState;
use natamux_store::task_files::{serialize_task, task_file_path};

use super::*;

fn update(service: &TaskService, id: &str, input: Value) -> TaskResult<Task> {
    service.update_task(id, Some(&input))
}

#[test]
fn keeps_the_id_when_the_new_title_starts_with_an_id() {
    let fx = Fixture::new();
    let task = create(&fx.service, "First");

    let updated = update(&fx.service, &task.id, json!({ "title": "Task-9: x" })).unwrap();

    assert_eq!(
        (updated.id.as_str(), updated.title.as_str()),
        ("T-0001", "Task-9: x")
    );
}

#[test]
fn changes_the_details_and_logs_which_fields_changed() {
    let fx = Fixture::new();
    let task = create(&fx.service, "First");

    let updated = update(
        &fx.service,
        &task.id,
        json!({ "title": "Better title", "description": "Notes", "priority": "high", "labels": ["ui"] }),
    )
    .unwrap();

    assert_eq!(updated.title, "Better title");
    assert_eq!(updated.description, "Notes");
    assert_eq!(updated.priority, "high");
    assert_eq!(updated.labels, ["ui"]);
    assert_eq!(updated.state, TaskState::Draft);
    assert_eq!(file_task(&fx, &task.id), Some(updated));
    let event = last_event(&fx.service, &task.id).event;
    assert_eq!(
        (event.kind.as_str(), event.source.as_str()),
        ("task.edited", "human")
    );
    assert_eq!(
        event.payload["fields"],
        json!(["title", "description", "priority", "labels"])
    );
    match last_message(&fx) {
        DaemonMessage::TaskUpdated { task, .. } => assert_eq!(task.title, "Better title"),
        other => panic!("not task.updated: {other:?}"),
    }
}

#[test]
fn writes_nothing_when_nothing_changed() {
    let fx = Fixture::new();
    let task = create_with(&fx.service, json!({ "title": "First", "labels": ["a"] }));
    let count = fx.service.list_events(&task.id).unwrap().len();

    let same = update(
        &fx.service,
        &task.id,
        json!({ "title": "First", "labels": ["a"] }),
    )
    .unwrap();

    assert_eq!(same, task);
    assert_eq!(fx.service.list_events(&task.id).unwrap().len(), count);
}

#[test]
fn sets_and_clears_the_model_and_logs_it() {
    let fx = Fixture::new();
    let task = create(&fx.service, "First");

    let set = update(&fx.service, &task.id, json!({ "model": "opus" })).unwrap();
    assert_eq!(set.model.as_deref(), Some("opus"));
    let event = last_event(&fx.service, &task.id).event;
    assert_eq!(event.payload["fields"], json!(["model"]));
    assert_eq!(file_task(&fx, &task.id), Some(set));

    let count = fx.service.list_events(&task.id).unwrap().len();
    update(&fx.service, &task.id, json!({ "model": "opus" })).unwrap();
    assert_eq!(fx.service.list_events(&task.id).unwrap().len(), count);

    let cleared = update(&fx.service, &task.id, json!({ "model": "" })).unwrap();
    assert_eq!(cleared.model, None);
    let event = last_event(&fx.service, &task.id).event;
    assert_eq!(event.payload["fields"], json!(["model"]));
}

#[test]
fn a_task_without_a_model_has_none_after_an_empty_model() {
    let fx = Fixture::new();
    let task = create(&fx.service, "First");
    let count = fx.service.list_events(&task.id).unwrap().len();

    let same = update(&fx.service, &task.id, json!({ "model": null })).unwrap();

    assert_eq!(same, task);
    assert_eq!(fx.service.list_events(&task.id).unwrap().len(), count);
}

#[test]
fn refuses_what_a_person_may_not_change() {
    let inputs = [
        json!({ "title": "  " }),
        json!({ "priority": "someday" }),
        json!({ "state": "done" }),
        json!({ "workspace": "/tmp" }),
    ];
    for input in inputs {
        let fx = Fixture::new();
        let task = create(&fx.service, "First");
        assert!(
            update(&fx.service, &task.id, input.clone()).is_err(),
            "{input}"
        );
    }
}

#[test]
fn takes_dependencies_on_tasks_that_exist_and_refuses_unknown_ones_and_loops() {
    let fx = Fixture::new();
    let first = create(&fx.service, "First");
    let second = create(&fx.service, "Second");

    let updated = update(&fx.service, &second.id, json!({ "dependsOn": [first.id] })).unwrap();
    assert_eq!(updated.depends_on, std::slice::from_ref(&first.id));
    assert!(
        err_text(update(
            &fx.service,
            &second.id,
            json!({ "dependsOn": ["T-0099"] })
        ))
        .contains("T-0099")
    );
    assert!(
        err_text(update(
            &fx.service,
            &first.id,
            json!({ "dependsOn": [second.id] })
        ))
        .contains("loop")
    );
}

#[test]
fn refuses_a_task_that_depends_on_itself() {
    let fx = Fixture::new();
    let task = create(&fx.service, "First");
    assert!(
        err_text(update(
            &fx.service,
            &task.id,
            json!({ "dependsOn": [task.id] })
        ))
        .contains("itself")
    );
}

/// A task whose file holds labels the limits would refuse, as a task made before them does.
fn with_old_labels(fx: &Fixture, labels: Vec<String>) -> (TaskService, String) {
    let task = create(&fx.service, "First");
    let old = Task {
        labels,
        ..task.clone()
    };
    fs::write(task_file_path(fx.data(), &task.id), serialize_task(&old)).unwrap();
    (fx.started_on(fx.memory_index(), None), task.id)
}

#[test]
fn a_title_edit_of_a_task_with_an_old_long_label_works_and_logs_only_the_title() {
    let fx = Fixture::new();
    let long = "x".repeat(30);
    let (service, id) = with_old_labels(&fx, vec![long.clone()]);

    let updated = update(&service, &id, json!({ "title": "Better" })).unwrap();

    assert_eq!(updated.labels, [long.as_str()]);
    assert_eq!(
        last_event(&service, &id).event.payload["fields"],
        json!(["title"])
    );
    let added = update(&service, &id, json!({ "labels": [long.clone(), "ui"] })).unwrap();
    assert_eq!(added.labels, [long, "ui".to_string()]);
}

#[test]
fn a_new_label_over_the_length_limit_is_still_refused_on_a_task_with_old_labels() {
    let fx = Fixture::new();
    let long = "x".repeat(30);
    let (service, id) = with_old_labels(&fx, vec![long.clone()]);

    let text = err_text(update(
        &service,
        &id,
        json!({ "labels": [long, "y".repeat(30)] }),
    ));

    assert!(text.contains("<=24 characters"), "{text}");
}

#[test]
fn a_task_with_twelve_old_labels_may_keep_or_lose_some_but_not_gain_any() {
    let fx = Fixture::new();
    let twelve: Vec<String> = (0..12).map(|number| format!("l{number}")).collect();
    let (service, id) = with_old_labels(&fx, twelve.clone());

    let fewer = update(&service, &id, json!({ "labels": &twelve[..11] })).unwrap();
    assert_eq!(fewer.labels.len(), 11);

    let other = Fixture::new();
    let (service, id) = with_old_labels(&other, twelve.clone());
    let mut more = twelve;
    more.push("l12".into());
    let text = err_text(update(&service, &id, json!({ "labels": more })));
    assert!(text.contains("<=10 items"), "{text}");
}

#[test]
fn more_than_a_thousand_labels_are_refused_before_any_dedupe() {
    let fx = Fixture::new();
    let task = create(&fx.service, "First");
    let same = vec!["a"; 1001];

    let text = err_text(update(&fx.service, &task.id, json!({ "labels": same })));

    assert!(text.contains("<=1000 items"), "{text}");
}
