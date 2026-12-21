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

const FULL_LIST: &str =
    "context, spec, plan, build (test-spec, implement), testing, agent-review, release";

fn agent(id: &str) -> Value {
    json!({ "id": id, "kind": "agent", "gate": "auto" })
}

/// plan, a branch with two paths (one has a group), a stage that is off, release.
fn branchy(fx: &Fixture) -> TaskService {
    let off = json!({ "id": "legacy", "kind": "agent", "gate": "auto", "enabled": false });
    let paths = json!([
        { "id": "small", "when": { "type": "command", "run": "true" },
          "stages": [agent("implement"), agent("docs")] },
        { "id": "big", "stages": [{ "id": "deep", "parallel": [agent("a"), agent("b")] }] }
    ]);
    let all = json!([agent("plan"), { "id": "after-plan", "paths": paths }, off, agent("release")]);
    fx.make(Some(settings(steps(all))))
}

const BRANCH_LIST: &str = "plan, after-plan (implement, docs, a, b), release";

/// T-0511 A1: a stage inside a group runs as a plain stage, not as a group of one.
#[test]
fn takes_one_stage_of_a_group_as_a_plain_stage() {
    let fx = Fixture::new();
    let grouped = fx.make(Some(settings(full_pipeline())));

    let task = create_picked(&grouped, json!(["implement", "agent-review"])).unwrap();

    assert_eq!(task.stages, [json!("implement"), json!("agent-review")]);
    assert_eq!(task.stage, "implement");
}

/// T-0511 A2: two stages of one group stay a group of the picked ones.
#[test]
fn keeps_two_stages_of_one_group_as_a_group() {
    let fx = Fixture::new();
    let grouped = fx.make(Some(settings(full_pipeline())));

    let task = create_picked(&grouped, json!(["test-spec", "implement"])).unwrap();

    assert_eq!(
        task.stages,
        [json!({ "id": "build", "parallel": ["test-spec", "implement"] })]
    );
}

/// T-0511 A3: a group id plus an id inside it is a repeat; the order of inner ids counts.
#[test]
fn refuses_a_group_with_its_own_stage_and_inner_ids_in_the_wrong_order() {
    let fx = Fixture::new();
    let grouped = fx.make(Some(settings(full_pipeline())));
    let text = format!("Stages must keep the project order: {FULL_LIST}.");

    let repeat = create_picked(&grouped, json!(["build", "implement"]));
    let backwards = create_picked(&grouped, json!(["implement", "test-spec"]));

    assert_eq!(err_text(repeat), text);
    assert_eq!(err_text(backwards), text);
    assert!(grouped.list_tasks(None).unwrap().is_empty());
}

/// T-0511 A4: a stage of a branch path runs as a plain stage with no condition.
#[test]
fn takes_a_stage_of_a_branch_path_as_a_plain_stage() {
    let fx = Fixture::new();
    let branchy = branchy(&fx);

    let one = create_picked(&branchy, json!(["plan", "docs", "release"])).unwrap();
    let two = create_picked(&branchy, json!(["implement", "docs"])).unwrap();

    assert_eq!(one.stages, [json!("plan"), json!("docs"), json!("release")]);
    assert_eq!(two.stages, [json!("implement"), json!("docs")]);
}

/// T-0511 A4: the id of a group in a path takes the whole group; inner ids come after it.
#[test]
fn takes_a_group_of_a_branch_path_whole() {
    let fx = Fixture::new();
    let branchy = branchy(&fx);

    let whole = create_picked(&branchy, json!(["deep"])).unwrap();
    let inner = create_picked(&branchy, json!(["a", "b"])).unwrap();
    let one = create_picked(&branchy, json!(["b"])).unwrap();

    let group = json!({ "id": "deep", "parallel": ["a", "b"] });
    assert_eq!(whole.stages, [group]);
    assert_eq!(inner.stages, [json!("a"), json!("b")]);
    assert_eq!(one.stages, [json!("b")]);
}

/// T-0511 A5: an unknown id and a path id give the Unknown text; the list shows inner ids.
#[test]
fn refuses_an_unknown_stage_and_a_path_id_with_the_inner_ids_listed() {
    let fx = Fixture::new();
    let grouped = fx.make(Some(settings(full_pipeline())));
    let branchy = branchy(&fx);

    assert_eq!(
        err_text(create_picked(&grouped, json!(["deploy"]))),
        format!("Unknown stage \"deploy\". Stages of this project: {FULL_LIST}.")
    );
    assert_eq!(
        err_text(create_picked(&branchy, json!(["small"]))),
        format!("Unknown stage \"small\". Stages of this project: {BRANCH_LIST}.")
    );
}

/// T-0511 A5: a stage that is off gives its own text.
#[test]
fn refuses_a_stage_that_is_off() {
    let fx = Fixture::new();
    let branchy = branchy(&fx);

    assert_eq!(
        err_text(create_picked(&branchy, json!(["legacy"]))),
        format!("Stage \"legacy\" is off in this project. Stages of this project: {BRANCH_LIST}.")
    );
    assert!(branchy.list_tasks(None).unwrap().is_empty());
}

/// T-0511 A4: ids of the same path or of two paths must still keep the project order.
#[test]
fn keeps_the_project_order_inside_a_branch() {
    let fx = Fixture::new();
    let branchy = branchy(&fx);
    let text = format!("Stages must keep the project order: {BRANCH_LIST}.");

    assert_eq!(
        err_text(create_picked(&branchy, json!(["docs", "implement"]))),
        text
    );
    assert_eq!(
        err_text(create_picked(&branchy, json!(["deep", "a"]))),
        text
    );
    assert_eq!(
        err_text(create_picked(&branchy, json!(["after-plan", "docs"]))),
        text
    );
}
