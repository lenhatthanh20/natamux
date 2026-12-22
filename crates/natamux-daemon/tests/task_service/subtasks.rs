//! The group 'subtasks'.

use natamux_daemon::tasks::errors::TaskError;

use super::*;

#[test]
fn makes_a_subtask_of_a_task() {
    let fx = Fixture::new();
    let parent = create(&fx.service, "Release 1.0");
    let child = create_with(
        &fx.service,
        json!({ "title": "Write the notes", "parentId": parent.id }),
    );

    assert_eq!(child.parent_id.as_deref(), Some(parent.id.as_str()));
    assert_eq!(create(&fx.service, "Top").parent_id, None);
}

// Security T-0346 (F-01): a subtask in another project would start there with that project's trust.
#[test]
fn puts_a_subtask_in_the_project_of_its_parent_and_refuses_another() {
    let fx = Fixture::new();
    let parent = create_with(
        &fx.service,
        json!({ "title": "Release 1.0", "repo": "shop" }),
    );

    let notes = create_with(
        &fx.service,
        json!({ "title": "Notes", "parentId": parent.id }),
    );
    let null = create_with(
        &fx.service,
        json!({ "title": "Null", "parentId": parent.id, "repo": null }),
    );
    let same = create_with(
        &fx.service,
        json!({ "title": "Same", "parentId": parent.id, "repo": "shop" }),
    );
    let other = json!({ "title": "Site", "parentId": parent.id, "repo": "site" });
    let before = fx.service.list_tasks(None).unwrap().len();

    assert_eq!(notes.repo.as_deref(), Some("shop"));
    assert_eq!(null.repo.as_deref(), Some("shop"));
    assert_eq!(same.repo.as_deref(), Some("shop"));
    assert_eq!(
        err_text(fx.service.create_task(Some(&other), &[], true)),
        "A subtask is in its parent's project"
    );
    assert_eq!(fx.service.list_tasks(None).unwrap().len(), before);
}

#[test]
fn refuses_an_unknown_parent_and_a_second_level() {
    let fx = Fixture::new();
    let parent = create(&fx.service, "Release 1.0");
    let child = create_with(
        &fx.service,
        json!({ "title": "Write the notes", "parentId": parent.id }),
    );
    let create_under = |parent: &str| {
        fx.service.create_task(
            Some(&json!({ "title": "x", "parentId": parent })),
            &[],
            true,
        )
    };

    assert!(err_text(create_under("T-0099")).contains("T-0099"));
    assert!(err_text(create_under(&child.id)).contains("subtask"));
}

#[test]
fn refuses_a_subtask_that_depends_on_its_parent() {
    let fx = Fixture::new();
    let parent = create(&fx.service, "Release 1.0");
    let other = create(&fx.service, "Other");
    let input = json!({ "title": "Notes", "parentId": parent.id, "dependsOn": [parent.id] });
    assert_eq!(
        err_text(fx.service.create_task(Some(&input), &[], true)),
        "A subtask cannot depend on its parent"
    );

    let child = create_with(
        &fx.service,
        json!({ "title": "Notes", "parentId": parent.id }),
    );
    assert_eq!(
        err_text(
            fx.service
                .update_task(&child.id, Some(&json!({ "dependsOn": [parent.id] })))
        ),
        "A subtask cannot depend on its parent"
    );
    let updated = fx
        .service
        .update_task(&child.id, Some(&json!({ "dependsOn": [other.id] })))
        .unwrap();
    assert_eq!(updated.depends_on, [other.id]);
}

const CAP_TEXT: &str = "T-0001 has 5 open subtasks, the most a task may have. \
                        Wait until one is done or cancelled.";

fn open_subtasks(service: &TaskService, parent: &str, count: usize) -> Vec<Task> {
    (0..count)
        .map(|number| {
            create_with(
                service,
                json!({ "title": format!("Sub {number}"), "parentId": parent }),
            )
        })
        .collect()
}

/// T-0506 C1: the sixth open subtask is a conflict and makes no task.
#[test]
fn refuses_a_sixth_open_subtask_with_a_conflict() {
    let fx = Fixture::new();
    let parent = create(&fx.service, "Release 1.0");
    open_subtasks(&fx.service, &parent.id, 5);
    let before = fx.service.list_tasks(None).unwrap().len();

    let result = fx.service.create_task(
        Some(&json!({ "title": "Sub 6", "parentId": parent.id })),
        &[],
        true,
    );

    let error = result.unwrap_err();
    assert!(matches!(error, TaskError::Conflict(_)));
    assert_eq!(error.to_string(), CAP_TEXT);
    assert_eq!(fx.service.list_tasks(None).unwrap().len(), before);
}

/// T-0506 C2: a cancelled or a done subtask no longer counts toward the cap.
#[test]
fn makes_a_new_subtask_after_one_is_cancelled_or_done() {
    for finish in ["cancelled", "done"] {
        let fx = Fixture::new();
        let parent = create(&fx.service, "Release 1.0");
        let children = open_subtasks(&fx.service, &parent.id, 5);
        if finish == "cancelled" {
            human(&fx.service, &children[0].id, "task.cancelled");
        } else {
            override_to(&fx.service, &children[0].id, "done", None);
        }

        let one_more = create_with(
            &fx.service,
            json!({ "title": "Sub 6", "parentId": parent.id }),
        );

        assert_eq!(
            one_more.parent_id.as_deref(),
            Some(parent.id.as_str()),
            "{finish}"
        );
    }
}

fn with_key(parent: &str, title: &str, key: &str) -> Value {
    json!({ "title": title, "parentId": parent, "key": key })
}

/// A retry after a lost answer made a twin. The cap does not refuse it, as nothing is made.
#[test]
fn gives_back_the_open_subtask_made_with_the_same_key() {
    let fx = Fixture::new();
    let parent = create(&fx.service, "Release 1.0");
    let first = create_with(&fx.service, with_key(&parent.id, "Notes", "notes"));
    open_subtasks(&fx.service, &parent.id, 4);
    let before = fx.service.list_tasks(None).unwrap().len();

    let again = create_with(&fx.service, with_key(&parent.id, "Notes", "notes"));

    assert_eq!(again.id, first.id);
    assert_eq!(fx.service.list_tasks(None).unwrap().len(), before);
    let events = fx.service.list_events(&first.id).unwrap();
    assert_eq!(events[0].event.payload["key"], "notes");
    let other = with_key(&parent.id, "Site", "site");
    let refused = fx.service.create_task(Some(&other), &[], true).unwrap_err();
    assert!(matches!(refused, TaskError::Conflict(_)));
}

/// The maker was told that its new piece was created, but got the old one.
#[test]
fn refuses_the_key_of_an_open_subtask_with_another_title() {
    let fx = Fixture::new();
    let parent = create(&fx.service, "Release 1.0");
    create_with(&fx.service, with_key(&parent.id, "Api", "part-1"));
    let before = fx.service.list_tasks(None).unwrap().len();

    let docs = with_key(&parent.id, "Docs", "part-1");
    let error = fx.service.create_task(Some(&docs), &[], true).unwrap_err();

    assert!(matches!(error, TaskError::Conflict(_)));
    assert_eq!(
        error.to_string(),
        "The open subtask T-0002 (Api) has this key, so nothing was made. Use another key for \
         another piece."
    );
    assert_eq!(fx.service.list_tasks(None).unwrap().len(), before);
}

#[test]
fn makes_a_new_subtask_for_another_parent_or_after_the_first_one_ended() {
    let fx = Fixture::new();
    let parent = create(&fx.service, "Release 1.0");
    let other = create(&fx.service, "Release 2.0");
    let first = create_with(&fx.service, with_key(&parent.id, "Notes", "notes"));

    let elsewhere = create_with(&fx.service, with_key(&other.id, "Notes", "notes"));
    human(&fx.service, &first.id, "task.cancelled");
    let next = create_with(&fx.service, with_key(&parent.id, "Notes", "notes"));

    assert_ne!(elsewhere.id, first.id);
    assert_ne!(next.id, first.id);
    assert_eq!(next.parent_id.as_deref(), Some(parent.id.as_str()));
}

#[test]
fn takes_the_limit_of_open_subtasks_from_the_project() {
    let fx = Fixture::new();
    let parent = create(&fx.service, "Release 1.0");
    open_subtasks(&fx.service, &parent.id, 2);
    let one_more = |limit: usize| {
        fx.service
            .with(|store| {
                store.subtask_limit_of = Some(Arc::new(move |_| limit));
                Ok(())
            })
            .unwrap();
        let input = json!({ "title": "One more", "parentId": parent.id });
        fx.service.create_task(Some(&input), &[], true)
    };

    let at_limit = err_text(one_more(2));
    assert!(
        at_limit.contains("2 open subtasks, the most a"),
        "{at_limit}"
    );
    let lowered = err_text(one_more(1));
    assert!(
        lowered.contains("2 open subtasks, more than a"),
        "{lowered}"
    );
    assert!(one_more(3).is_ok());
}
