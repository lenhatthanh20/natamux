//! T-0441: a stage moved next to a branch with no path (a hand-edited settings file) was lost,
//! and a debug build stopped on `paths.len() - 1`.

use natamux_proto::stages::schema::{Gate, StageBranch, StageKind, Step};

use super::*;
use crate::stages::editor_fixtures::stage_step;

fn order(steps: &[Step]) -> Vec<String> {
    steps.iter().map(|step| step.id().to_owned()).collect()
}

#[test]
fn a_stage_next_to_a_branch_with_no_path_swaps_with_it() {
    let empty = StageBranch {
        id: "b".into(),
        name: None,
        paths: Vec::new(),
    };
    let steps = vec![
        stage_step("a", StageKind::Agent, Gate::Auto),
        Step::Branch(empty),
    ];
    let down = move_stage(&steps, "a", 1);
    assert_eq!(order(&down), ["b", "a"]);
    assert_eq!(order(&move_stage(&down, "a", -1)), ["a", "b"]);
}
