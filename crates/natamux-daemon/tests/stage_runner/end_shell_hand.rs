//! T-0419: a terminal a person opens while stages run. New terminal names it with a number no
//! stage uses, so no stage types into it and no stage end closes it.

use natamux_daemon::terminals::types::DEFAULT_SIZE;
use natamux_proto::stages::terminal_lane::free_terminal;
use natamux_proto::tasks::task::TaskState;

use super::{
    agent_stage, assert_at, ends_shell, killed, nothing, report, terminals, turn_end, with_stages,
    writing_docs,
};
use crate::Fixture;

/// The name New terminal gives, as the app picks it from the daemon's list.
fn hand_name(f: &Fixture, id: &str) -> String {
    let reserved = f.runner.run.reserved_terminals(&f.task(id)).unwrap();
    free_terminal(&f.terminals.list(id), &reserved)
}

#[test]
fn a_stage_types_nothing_into_a_terminal_a_person_opened_and_never_closes_it() {
    let f = Fixture::new();
    // Check docs runs its own agent in Shell 8 next, as ci-cd-watch did in 13.
    let mut check = agent_stage("check-docs");
    check.agent = Some("codex".into());
    ends_shell(&mut check);
    with_stages(&f, ends_shell, vec![check], nothing);
    let task = writing_docs(&f);
    assert_eq!(terminals(&f, &task.id), ["1", "7"]);

    let name = hand_name(&f, &task.id);
    // The highest open number + 1 was 8: Check docs' shell.
    assert_eq!(name, "2");
    f.terminals
        .run(&task.id, "claude", &name, DEFAULT_SIZE)
        .unwrap();
    let hand = f.ptys().len() - 1;
    f.pty(hand).set_program(Some("node"));

    report(&f, &task.id, "7");
    turn_end(&f, &task.id, "7");
    assert_at(&f, &task.id, "check-docs", TaskState::Running);
    assert!(f.launch_script(&task.id, "8").starts_with("codex "));
    report(&f, &task.id, "8");
    turn_end(&f, &task.id, "8");

    assert_at(&f, &task.id, "finish", TaskState::Running);
    assert_eq!(f.pty(hand).written(), ["claude\r"]);
    assert!(!killed(&f, hand));
    assert_eq!(terminals(&f, &task.id), ["1", "2"]);
}
