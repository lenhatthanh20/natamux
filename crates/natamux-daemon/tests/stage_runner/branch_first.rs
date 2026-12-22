//! A task whose first step is a branch, as `--stages route` makes it (T-0515 M150, M151).

use super::*;

const YES: &str = "test -f .yes";

// Plan, then a branch with a condition and an Otherwise path. The command exits with `code`.
fn route(code: i32) -> Fixture {
    let f = Fixture::new();
    f.set_stages(json!([
        plan(),
        { "id": "route", "paths": [
            {
                "id": "yes",
                "when": { "type": "command", "run": YES },
                "stages": [{ "id": "inner", "kind": "agent", "gate": "auto" }],
            },
            { "id": "other", "stages": [{ "id": "notes", "kind": "agent", "gate": "auto" }] },
        ] },
    ]));
    f.set_run_command(move |_, _| Ran {
        code,
        output: String::new(),
    });
    f
}

fn routed(f: &Fixture) -> Task {
    f.created(json!({ "title": "Export", "agent": "claude-code", "stages": ["route"] }))
}

#[test]
fn takes_the_path_whose_condition_holds_when_an_agent_starts_the_task() {
    for (code, path, stage) in [(0, "yes", "inner"), (1, "other", "notes")] {
        let f = route(code);
        let task = routed(&f);
        assert_eq!(
            (task.stage.as_str(), task.state),
            ("route", TaskState::Draft)
        );
        let make = || {
            f.with_workspace(&task.id);
            Ok(())
        };

        let run = &f.runner.run;
        let after = run
            .start_by_hand(&task.id, "codex", None, Some(&make))
            .unwrap();
        f.settle();

        assert_eq!(
            (after.stage.as_str(), after.state, after.agent.as_deref()),
            (stage, TaskState::Running, Some("codex"))
        );
        assert_eq!(paths(&after), json!({ "route": path }));
        let passed = payload(&f, &task.id, "stage.passed");
        assert_eq!(
            (&passed["stage"], &passed["path"]),
            (&json!("route"), &json!(path))
        );
        assert_eq!(started_stages(&f, &task.id), [json!(stage)]);
    }
}

#[test]
fn waits_for_the_workspace_before_it_checks_the_conditions() {
    let f = route(0);
    let task = routed(&f);
    let early = f
        .runner
        .run
        .act(&task.id, StageAction::Skip, &StageActionInput::default())
        .unwrap_err();
    assert!(early.to_string().contains("Start it first"), "{early}");

    let waiting = act(&f, &task.id, StageAction::Start);
    assert_eq!(
        (waiting.stage.as_str(), waiting.state),
        ("route", TaskState::Draft)
    );
    f.with_workspace(&task.id);

    let now = f.task(&task.id);
    assert_eq!(
        (now.stage.as_str(), now.state),
        ("inner", TaskState::Running)
    );
    assert_eq!(started_stages(&f, &task.id), [json!("inner")]);
}
