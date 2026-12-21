//! T-0511 (design-delegation 3.8): an agent that comes back in the terminal of a stage with its
//! own agent settings (`wake_paused`, `restore_shell`) keeps the `args` and the stage.

use natamux_proto::tasks::task::Task;
use serde_json::Value;

use crate::Fixture;
use crate::context::{payloads_of, report};
use crate::kept_shell::docs_pipeline;
use crate::shells_come_back::{paused_shell, restart, shell};

/// Write docs ran in Shell 7 with its own `--model`; Finish runs now.
fn finishing(f: &Fixture) -> Task {
    docs_pipeline(f, Some("--model gpt-5"), false);
    let task = f.implementing("implement");
    report(f, &task.id, "1");
    f.settle();
    report(f, &task.id, "7");
    f.settle();
    assert_eq!(f.task(&task.id).stage, "finish");
    task
}

fn codex_launches(f: &Fixture, id: &str) -> Vec<Value> {
    payloads_of(f, id, "agent.launched")
        .into_iter()
        .filter(|payload| payload["agent"] == "codex")
        .collect()
}

/// The agent started once more, with the args and the stage of Write docs, on its session.
fn assert_own(f: &Fixture, id: &str, before: usize) {
    let launches = codex_launches(f, id);
    assert_eq!(launches.len(), before + 1);
    assert_eq!(launches[before]["stage"], "write-docs");
    let script = f.launch_script(id, "7");
    assert!(script.starts_with("codex "), "{script}");
    assert!(script.contains("'--model' 'gpt-5'"), "{script}");
    // Only the new start resumes a session; the first one (same file) did not.
    assert!(script.contains("'x-7'"), "{script}");
}

/// Regression test: a woken agent in the terminal of a stage with `args` lost them.
#[test]
fn wakes_a_paused_agent_with_the_args_and_stage_of_its_terminal() {
    let mut f = Fixture::new();
    let task = finishing(&f);
    let before = codex_launches(&f, &task.id).len();
    let list = [
        shell("1", Some("claude-code"), Some("s-1")),
        paused_shell("7", "codex", "x-7"),
    ];
    restart(&mut f, &task.id, &list);

    assert!(
        f.runner
            .run
            .wake_paused(&task.id, "7", "Fix the typo")
            .unwrap()
    );

    assert_own(&f, &task.id, before);
    assert!(f.launch_script(&task.id, "7").contains("Fix the typo"));
}

/// Regression test: the agent that comes back after a restart lost the args of its stage.
#[test]
fn restores_an_agent_with_the_args_and_stage_of_its_terminal() {
    let mut f = Fixture::new();
    let task = finishing(&f);
    let before = codex_launches(&f, &task.id).len();
    let list = [
        shell("1", Some("claude-code"), Some("s-1")),
        shell("7", Some("codex"), Some("x-7")),
    ];
    restart(&mut f, &task.id, &list);

    f.runner.run.restore_task(&task.id, "7", true);

    assert_own(&f, &task.id, before);
}

#[test]
fn wakes_the_agent_of_shell_1_as_before_with_no_own_args() {
    let mut f = Fixture::new();
    let task = finishing(&f);
    let list = [paused_shell("1", "claude-code", "s-1")];
    restart(&mut f, &task.id, &list);

    assert!(
        f.runner
            .run
            .wake_paused(&task.id, "1", "Fix the typo")
            .unwrap()
    );

    let script = f.launch_script(&task.id, "1");
    assert!(script.starts_with("claude "), "{script}");
    assert!(script.contains("--resume 's-1'"), "{script}");
    assert!(!script.contains("--model"), "{script}");
}
