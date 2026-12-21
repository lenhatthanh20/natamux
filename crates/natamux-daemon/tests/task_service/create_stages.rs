//! The group 'createTask with picked stages' (T-0506).

use natamux_daemon::tasks::errors::TaskError;
use natamux_proto::stages::catalog::full_pipeline;

use super::*;

fn create_picked(service: &TaskService, picked: Value) -> TaskResult<Task> {
    service.create_task(
        Some(&json!({ "title": "Export", "stages": picked })),
        &[],
        true,
    )
}

/// T-0506 S1: the task gets the picked stages only, at the first of them.
#[test]
fn gives_a_new_task_the_picked_stages_only() {
    let fx = Fixture::new();

    let task = create_picked(&fx.service, json!(["implement", "review"])).unwrap();

    assert_eq!(task.stages, [json!("implement"), json!("review")]);
    assert_eq!(task.stage, "implement");
}

/// T-0506 S2: a group id takes the whole group, with its active parallel stages.
#[test]
fn takes_a_whole_group_when_its_id_is_picked() {
    let fx = Fixture::new();
    let grouped = fx.make(Some(settings(full_pipeline())));

    let task = create_picked(&grouped, json!(["build", "testing"])).unwrap();

    assert_eq!(
        task.stages,
        [
            json!({ "id": "build", "parallel": ["test-spec", "implement"] }),
            json!("testing"),
        ]
    );
    assert_eq!(task.stage, "build");
}

/// T-0506 S3: an unknown id names the project's real stages and makes no task.
#[test]
fn refuses_an_unknown_stage_and_makes_no_task() {
    let fx = Fixture::new();

    let result = create_picked(&fx.service, json!(["implement", "deploy"]));

    assert!(matches!(result, Err(TaskError::Edit(_))));
    assert_eq!(
        err_text(create_picked(&fx.service, json!(["deploy"]))),
        "Unknown stage \"deploy\". Stages of this project: implement, review, release."
    );
    assert!(fx.service.list_tasks(None).unwrap().is_empty());
}

/// T-0506 S4: a wrong order or a repeated id gives the order text and makes no task.
#[test]
fn refuses_a_wrong_order_and_a_repeat_and_makes_no_task() {
    let fx = Fixture::new();
    let text = "Stages must keep the project order: implement, review, release.";

    let backwards = create_picked(&fx.service, json!(["review", "implement"]));
    let repeated = create_picked(&fx.service, json!(["implement", "implement"]));

    assert_eq!(err_text(backwards), text);
    assert_eq!(err_text(repeated), text);
    assert!(fx.service.list_tasks(None).unwrap().is_empty());
}

/// T-0506 S5: stages and single-agent mode do not go together.
#[test]
fn refuses_stages_with_single_agent_mode() {
    let fx = Fixture::new();
    let input = json!({ "title": "Export", "stages": ["implement"], "mode": "single-agent" });

    assert_eq!(
        err_text(fx.service.create_task(Some(&input), &[], true)),
        "Give stages or single-agent mode, not both."
    );
    assert!(fx.service.list_tasks(None).unwrap().is_empty());
}

/// T-0506 S7: with no `stages` a task gets every active step.
#[test]
fn gives_every_active_step_when_no_stages_are_picked() {
    let fx = Fixture::new();

    let task = create(&fx.service, "Export");

    assert_eq!(
        task.stages,
        [json!("implement"), json!("review"), json!("release")]
    );
}
