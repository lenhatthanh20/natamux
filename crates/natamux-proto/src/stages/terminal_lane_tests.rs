use super::*;
use crate::stages::catalog::full_pipeline;
use crate::stages::pipeline_rules::pipeline_issues;
use crate::stages::schema::{BranchPath, Condition, Gate, StageBranch, StageGroup};

fn agent(id: &str, gate: Gate) -> Stage {
    Stage::new(id, StageKind::Agent, gate)
}

fn step(stage: &Stage) -> Step {
    Step::Stage(stage.clone())
}

fn group(id: &str, parallel: Vec<Stage>) -> Step {
    Step::Group(StageGroup {
        id: id.into(),
        name: None,
        parallel,
    })
}

fn shells(steps: &[Step], ids: &[&str]) -> Vec<String> {
    ids.iter().map(|id| terminal_of_stage(steps, id)).collect()
}

fn writing(id: &str, gate: Gate, output: &str) -> Stage {
    Stage {
        output: Some(output.into()),
        ..agent(id, gate)
    }
}

fn own(id: &str) -> Stage {
    Stage {
        agent: Some("copilot".into()),
        ..agent(id, Gate::Auto)
    }
}

fn own_shell(stage: Stage) -> Stage {
    Stage {
        own_shell: Some(true),
        ..stage
    }
}

#[test]
fn gives_the_code_stage_the_first_terminal_and_the_others_the_next_ones() {
    let build = full_pipeline().remove(3);
    let steps = [build];
    assert_eq!(terminal_of_stage(&steps, "implement"), "1");
    assert_eq!(terminal_of_stage(&steps, "test-spec"), "2");
}

// Steps of the issue: the task's agent does Spec and Implement in Terminal 1.
fn issue_steps() -> Vec<Step> {
    vec![
        step(&writing("spec", Gate::Manual, "spec.md")),
        step(&Stage {
            gate: Gate::Manual,
            ..own_shell(Stage {
                output: Some("test-spec.md".into()),
                ..own("test-spec")
            })
        }),
        step(&agent("implement", Gate::Auto)),
        step(&own_shell(Stage {
            agent: Some("cursor".into()),
            output: Some("review.md".into()),
            ..own("agent-review")
        })),
        step(&own("ci-watch")),
        step(&own("merge-pr")),
    ]
}

#[test]
fn gets_shell_6_plus_its_index_among_all_stages_and_shell_1_keeps_the_rest() {
    let steps = issue_steps();
    let ids: Vec<&str> = steps.iter().map(Step::id).collect();
    assert_eq!(shells(&steps, &ids), ["1", "7", "1", "9", "10", "11"]);
}

#[test]
fn gets_one_for_arguments_alone_and_keeps_shell_1_or_5_without_either() {
    let plain = [
        step(&Stage {
            args: Some("--model opus".into()),
            ..agent("write-docs", Gate::Auto)
        }),
        step(&agent("notes", Gate::Auto)),
        step(&own_shell(writing("agent-review", Gate::Auto, "r.md"))),
    ];
    assert_eq!(
        shells(&plain, &["write-docs", "notes", "agent-review"]),
        ["6", "1", "5"]
    );
}

#[test]
fn gives_a_lane_of_a_group_its_own_shell_and_the_other_lanes_keep_theirs() {
    let steps = [group(
        "build",
        vec![
            agent("implement", Gate::Auto),
            Stage {
                output: Some("test-spec.md".into()),
                ..own("test-spec")
            },
            writing("notes", Gate::Auto, "notes.md"),
            Stage {
                output: Some("lint.md".into()),
                ..own("lint-notes")
            },
        ],
    )];
    let ids = ["implement", "test-spec", "notes", "lint-notes"];
    assert_eq!(shells(&steps, &ids), ["1", "7", "3", "9"]);
}

#[test]
fn never_gives_two_stages_the_same_shell_whatever_the_settings_say() {
    let spec = Stage {
        output: Some("spec.md".into()),
        ..own("spec")
    };
    let test_spec = Stage {
        output: Some("test-spec.md".into()),
        ..own("test-spec")
    };
    let all = vec![
        step(&own_shell(spec.clone())),
        step(&own_shell(test_spec)),
        group(
            "build",
            vec![
                own("implement"),
                Stage {
                    output: Some("notes.md".into()),
                    ..own("notes")
                },
            ],
        ),
    ];
    let ids = ["spec", "test-spec", "implement", "notes"];
    assert_eq!(shells(&all, &ids), ["6", "7", "8", "9"]);
    // A stage turned off in the settings still counts, so the numbers after it stay.
    let mut off = all.clone();
    off[0] = step(&Stage {
        enabled: Some(false),
        ..own_shell(spec)
    });
    assert_eq!(terminal_of_stage(&off, "test-spec"), "7");
}

#[test]
fn gives_no_shell_to_an_agent_the_stage_may_not_have() {
    let invalid = [step(&Stage {
        agent: Some("codex".into()),
        ..Stage::new("human-review", StageKind::Review, Gate::Manual)
    })];
    assert_eq!(terminal_of_stage(&invalid, "human-review"), "1");
}

#[test]
fn gives_a_catalog_stage_in_terminal_1_with_its_own_agent_a_terminal_of_its_own() {
    // Plan, not Spec: the stage right after the context keeps the task's agent (T-0333).
    let mut steps = full_pipeline();
    let plan = Stage {
        agent: Some("codex".into()),
        args: Some("--model x".into()),
        ..writing("plan", Gate::Manual, "plan.md")
    };
    steps[2] = step(&plan);
    assert_eq!(
        shells(&steps, &["context", "spec", "plan"]),
        ["1", "1", "8"]
    );
    assert!(pipeline_issues(&steps).is_empty());
}

#[test]
fn runs_in_shell_5_apart_from_the_agent_in_shell_1_and_the_stages_of_a_group() {
    let review = own_shell(writing("agent-review", Gate::Auto, "review.md"));
    assert_eq!(terminal_of_stage(&[step(&review)], "agent-review"), "5");
    assert_eq!(OWN_SHELL, "5");
}

#[test]
fn gives_a_stage_in_a_path_the_shell_of_a_single_stage() {
    let plan = writing("plan", Gate::Manual, "plan.md");
    let when = Condition::Output {
        file: "plan.md".into(),
        section: Some("Size".into()),
        contains: "small".into(),
    };
    let review = own_shell(writing("agent-review", Gate::Auto, "review.md"));
    let docs = Stage {
        agent: Some("codex".into()),
        ..agent("write-docs", Gate::Auto)
    };
    let notes = own_shell(Stage {
        agent: Some("cursor".into()),
        ..writing("notes", Gate::Auto, "notes.md")
    });
    let path = |id: &str, when: Option<Condition>, stages: Vec<Stage>| BranchPath {
        id: id.into(),
        name: None,
        when,
        not: None,
        stages: stages.into_iter().map(Step::Stage).collect(),
    };
    let steps = [
        step(&Stage::new("context", StageKind::Context, Gate::Manual)),
        step(&plan),
        Step::Branch(StageBranch {
            id: "after-plan".into(),
            name: None,
            paths: vec![
                path(
                    "a",
                    Some(when),
                    vec![agent("implement", Gate::Auto), review],
                ),
                path("b", None, vec![docs, notes]),
            ],
        }),
    ];
    let ids = ["plan", "implement", "agent-review", "write-docs", "notes"];
    assert_eq!(shells(&steps, &ids), ["1", "1", "5", "10", "11"]);
    assert!(pipeline_issues(&steps).is_empty());
}

#[test]
fn lets_every_agent_or_testing_stage_have_its_own_agent_anywhere() {
    assert!(can_have_own_agent(&agent("write-docs", Gate::Auto)));
    assert!(can_have_own_agent(&agent("spec", Gate::Manual)));
    assert!(can_have_own_agent(&agent("implement", Gate::Auto)));
    let testing = Stage::new("testing", StageKind::Testing, Gate::Auto);
    assert!(can_have_own_agent(&testing));
    for kind in [
        StageKind::Context,
        StageKind::Review,
        StageKind::Manual,
        StageKind::Release,
    ] {
        let stage = Stage::new("my-step", kind, Gate::Manual);
        assert!(!can_have_own_agent(&stage));
    }
}

#[test]
fn gives_the_lanes_of_a_group_in_a_path_the_terminals_of_a_group() {
    let triage = Step::Group(StageGroup {
        id: "triage".into(),
        name: None,
        parallel: vec![
            writing("look", Gate::Manual, "look.md"),
            agent("repro", Gate::Auto),
        ],
    });
    let steps = [
        step(&agent("spec", Gate::Manual)),
        Step::Branch(StageBranch {
            id: "kind".into(),
            name: None,
            paths: vec![
                BranchPath {
                    id: "bug".into(),
                    name: None,
                    when: Some(Condition::Command { run: "true".into() }),
                    not: None,
                    stages: vec![triage, step(&agent("fix", Gate::Auto))],
                },
                BranchPath {
                    id: "other".into(),
                    name: None,
                    when: None,
                    not: None,
                    stages: vec![step(&agent("plan", Gate::Manual))],
                },
            ],
        }),
    ];
    // The stage that changes code keeps Terminal 1; the other lane gets Terminal 2.
    let ids = ["repro", "look", "fix", "plan"];
    assert_eq!(shells(&steps, &ids), ["1", "2", "1", "1"]);
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|name| name.to_string()).collect()
}

#[test]
fn gives_a_hand_terminal_the_lowest_number_no_shell_or_stage_has() {
    assert_eq!(free_terminal(&names(&["1"]), &[]), "2");
    assert_eq!(free_terminal(&names(&["1", "3"]), &[]), "2");
    // T-0419: a stage's own agent runs in 13 next; New terminal must not take it.
    let reserved = names(&["1", "8", "12", "13", "14"]);
    assert_eq!(free_terminal(&names(&["1", "12"]), &reserved), "2");
    // The build group's Test spec lane is Terminal 2.
    assert_eq!(free_terminal(&names(&["1"]), &names(&["1", "2"])), "3");
    // Agent review with ownShell is Terminal 5.
    let open = names(&["1", "2", "3", "4"]);
    assert_eq!(free_terminal(&open, &names(&["1", "5"])), "6");
    assert_eq!(free_terminal(&names(&["1", "x"]), &names(&["y"])), "2");
}
