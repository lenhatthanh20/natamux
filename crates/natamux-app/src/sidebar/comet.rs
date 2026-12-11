//! How far a task is through its own steps (`cometOf` in `sidebar-tree.ts`).

use std::cell::RefCell;
use std::collections::HashMap;

use natamux_proto::tasks::task::{Task, TaskState};
use serde_json::{Map, Value};

use crate::sidebar::sidebar_tree::{StepRef, stage_name, step_holds, steps_of, urgent_state};
use crate::tasks::task_rules::state_from_name;

#[derive(Clone, Debug, PartialEq)]
pub struct Comet {
    /// From 0 to 1: the steps done, and the current one.
    pub progress: f64,
    pub at: usize,
    pub of: usize,
    /// The state of the current stage, which colors the comet.
    pub state: TaskState,
    /// The current stage by name. None for a finished task.
    pub stage: Option<String>,
}

/// The state of a lane, read in place: `sidebar_tree::lane_state` copies the JSON value first.
fn lane_state(task: &Task, stage: &str) -> Option<TaskState> {
    task.lanes
        .get(stage)
        .and_then(Value::as_str)
        .map(state_from_name)
}

/// A kept `Comet`, with the task it was made for and the fields `comet_of` reads. A task is
/// shared and not changed, so the pointer is enough while it lives; the fields guard a new task
/// at a freed address.
struct Kept {
    at: usize,
    state: TaskState,
    stage: String,
    stages: Vec<Value>,
    lanes: Map<String, Value>,
    comet: Comet,
}

impl Kept {
    fn holds(&self, task: &Task) -> bool {
        self.at == address(task)
            && self.state == task.state
            && self.stage == task.stage
            && self.stages == task.stages
            && self.lanes == task.lanes
    }
}

/// At this size the memo starts again, so deleted tasks do not pile up.
const MEMO_LIMIT: usize = 10_000;

thread_local! {
    /// By task id: every card asks on every frame, and a task changes far less often.
    static MEMO: RefCell<HashMap<String, Kept>> = RefCell::new(HashMap::new());
}

fn address(task: &Task) -> usize {
    std::ptr::from_ref(task).addr()
}

/// The current step: -1 for an empty pipeline of a done task, as in the dashboard.
fn current_index(task: &Task, steps: &[StepRef]) -> isize {
    let found = steps.iter().position(|step| step_holds(step, &task.stage));
    if task.state == TaskState::Done {
        steps.len() as isize - 1
    } else {
        found.unwrap_or(0) as isize
    }
}

/// How far a task is through its own steps. A group is one step; its most urgent stage speaks
/// for it. Kept per task pointer: a new pointer works it out again.
pub fn comet_of(task: &Task) -> Comet {
    let kept = MEMO.with_borrow(|memo| {
        memo.get(&task.id)
            .filter(|kept| kept.holds(task))
            .map(|kept| kept.comet.clone())
    });
    if let Some(comet) = kept {
        return comet;
    }
    let comet = fresh_comet(task);
    MEMO.with_borrow_mut(|memo| {
        if memo.len() >= MEMO_LIMIT {
            memo.clear();
        }
        memo.insert(
            task.id.clone(),
            Kept {
                at: address(task),
                state: task.state,
                stage: task.stage.clone(),
                stages: task.stages.clone(),
                lanes: task.lanes.clone(),
                comet: comet.clone(),
            },
        );
    });
    comet
}

fn fresh_comet(task: &Task) -> Comet {
    let steps = steps_of(task);
    let finished = task.state.is_finished();
    let index = current_index(task, &steps);
    let current = usize::try_from(index).ok().and_then(|at| steps.get(at));
    let lanes: &[String] = match current {
        Some(StepRef::Group { parallel, .. }) => parallel,
        // A group inside a path, while the task is in it.
        Some(StepRef::Branch { paths, .. }) => paths
            .iter()
            .flat_map(|path| &path.stages)
            .find_map(|item| match item {
                StepRef::Group { id, parallel } if *id == task.stage => Some(parallel.as_slice()),
                _ => None,
            })
            .unwrap_or(&[]),
        _ => &[],
    };
    let open: Vec<&String> = lanes
        .iter()
        .filter(|id| lane_state(task, id) != Some(TaskState::Done))
        .collect();
    let open_states: Vec<TaskState> = open
        .iter()
        .map(|id| lane_state(task, id).unwrap_or(TaskState::Ready))
        .collect();
    let group_state = urgent_state(&open_states);
    let urgent_lane =
        group_state.and_then(|wanted| open.iter().find(|id| lane_state(task, id) == Some(wanted)));
    let state = if finished {
        task.state
    } else {
        group_state.unwrap_or(task.state)
    };
    let stage = (!finished).then(|| {
        stage_name(match (urgent_lane, current) {
            (Some(lane), _) => lane,
            (None, Some(StepRef::Stage(id))) => id,
            _ => &task.stage,
        })
    });
    let progress = if steps.is_empty() || task.state == TaskState::Done {
        1.0
    } else {
        (index + 1) as f64 / steps.len() as f64
    };
    Comet {
        progress,
        at: (index + 1) as usize,
        of: steps.len(),
        state,
        stage,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::{Value, json};

    use super::*;
    use crate::sidebar::sidebar_tree::{PathRef, stages_of_ref, state_label};

    // The summary of every step is no part of `Comet`: nothing on screen reads it (T-0438 B-S4).
    // It stays here to check the step states `comet_of` works from.

    fn lower(state: TaskState) -> String {
        state_label(state).to_lowercase()
    }

    fn summary(task: &Task) -> String {
        let steps = steps_of(task);
        summary_of(task, &steps, current_index(task, &steps))
    }

    /// The state word of step `at` in the summary. `index`: the current step, -1 for none.
    fn mark(task: &Task, index: isize, at: usize, lane: Option<&str>) -> String {
        let at = at as isize;
        if at < index || task.state == TaskState::Done {
            return "done".into();
        }
        if at > index {
            return "not started".into();
        }
        lower(lane.map_or(task.state, |id| lane_state(task, id).unwrap_or(task.state)))
    }

    /// The stages of a branch step. Only the path a task took counts. Inside the current path,
    /// the stages before the current one are done and the ones after it have not started.
    fn path_marks(
        task: &Task,
        index: isize,
        id: &str,
        paths: &[PathRef],
        at: usize,
    ) -> Vec<String> {
        let chosen = task.paths.get(id).and_then(|value| value.as_str());
        let taken = paths
            .iter()
            .filter(|path| chosen.is_none_or(|chosen| path.id == chosen));
        taken
            .flat_map(|path| {
                let here = path
                    .stages
                    .iter()
                    .position(|item| step_holds(item, &task.stage));
                path.stages
                    .iter()
                    .enumerate()
                    .flat_map(move |(place, item)| {
                        let lane = matches!(item, StepRef::Group { .. });
                        stages_of_ref(item)
                            .into_iter()
                            .map(move |stage| (here, place, stage, lane))
                    })
            })
            .map(|(here, place, stage, lane)| {
                let state = match here {
                    Some(here) if at as isize == index && place != here => {
                        if place < here {
                            "done".to_owned()
                        } else {
                            "not started".to_owned()
                        }
                    }
                    _ => mark(task, index, at, lane.then_some(stage)),
                };
                format!("{} {state}", stage_name(stage))
            })
            .collect()
    }

    /// Every step and its state, for the tooltip and screen readers.
    fn summary_of(task: &Task, steps: &[StepRef], index: isize) -> String {
        steps
            .iter()
            .enumerate()
            .flat_map(|(at, step)| match step {
                StepRef::Stage(id) => vec![format!(
                    "{} {}",
                    stage_name(id),
                    mark(task, index, at, None)
                )],
                StepRef::Group { parallel, .. } => parallel
                    .iter()
                    .map(|id| format!("{} {}", stage_name(id), mark(task, index, at, Some(id))))
                    .collect(),
                StepRef::Branch { id, paths } => path_marks(task, index, id, paths, at),
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn make_task(overrides: Value) -> Task {
        let mut base = json!({
            "id": "T-0001", "title": "Example", "state": "running", "workspace": "/work/T-0001",
            "createdAt": "2026-10-08T09:00:00.000Z", "updatedAt": "2026-10-08T09:00:00.000Z"
        });
        if let (Some(base), Value::Object(extra)) = (base.as_object_mut(), overrides) {
            base.extend(extra);
        }
        serde_json::from_value(base).unwrap_or_default()
    }

    fn six() -> Value {
        json!(["context", "spec", "plan", {"id": "build", "parallel": ["test-spec", "implement"]},
            "testing", "review"])
    }

    #[test]
    fn puts_the_head_at_the_current_step_counting_it() {
        let comet = comet_of(&make_task(json!({"stages": six(), "stage": "plan"})));
        assert_eq!(comet.progress, 0.5);
        assert_eq!((comet.at, comet.of), (3, 6));
        assert_eq!(comet.state, TaskState::Running);
        assert_eq!(comet.stage.as_deref(), Some("Plan"));
        let first = comet_of(&make_task(json!({"stages": six(), "stage": "context"})));
        assert_eq!(first.progress, 1.0 / 6.0);
    }

    #[test]
    fn names_the_most_urgent_stage_of_a_group_and_takes_its_state() {
        let waiting = comet_of(&make_task(json!({
            "stages": six(), "stage": "build", "state": "needs-input",
            "lanes": {"test-spec": "done", "implement": "needs-input"}
        })));
        assert_eq!(waiting.stage.as_deref(), Some("Implement"));
        assert_eq!((waiting.state, waiting.at), (TaskState::NeedsInput, 4));
        let failed = comet_of(&make_task(json!({
            "stages": six(), "stage": "build", "state": "failed",
            "lanes": {"test-spec": "failed", "implement": "running"}
        })));
        assert_eq!(failed.stage.as_deref(), Some("Test spec"));
        assert_eq!(failed.state, TaskState::Failed);
    }

    #[test]
    fn counts_a_branch_as_one_step_and_names_only_the_path_the_task_took() {
        let stages = json!(["plan", {"id": "after-plan", "paths": [
            {"id": "small", "stages": ["implement", "testing"]},
            {"id": "pr-review", "stages": ["review"]}
        ]}, "release"]);
        let task = make_task(json!({
            "stages": stages, "stage": "testing", "paths": {"after-plan": "small"}
        }));
        let comet = comet_of(&task);
        assert_eq!((comet.at, comet.of), (2, 3));
        assert_eq!(comet.stage.as_deref(), Some("Automated tests"));
        assert_eq!(comet.state, TaskState::Running);
        assert_eq!(
            summary(&task),
            "Plan done, Implement done, Automated tests running, Release not started"
        );
    }

    #[test]
    fn speaks_for_a_group_inside_the_path_by_its_most_urgent_lane() {
        let stages = json!(["plan", {"id": "kind", "paths": [
            {"id": "bug", "stages": [{"id": "triage", "parallel": ["repro", "look"]}, "fix-it"]},
            {"id": "other", "stages": ["notes"]}
        ]}, "release"]);
        let task = make_task(json!({
            "stages": stages, "stage": "triage", "paths": {"kind": "bug"},
            "lanes": {"repro": "running", "look": "failed"}
        }));
        let comet = comet_of(&task);
        assert_eq!((comet.at, comet.of), (2, 3));
        assert_eq!(comet.stage.as_deref(), Some("Look"));
        assert_eq!(comet.state, TaskState::Failed);
        assert_eq!(
            summary(&task),
            "Plan done, Repro running, Look failed, Fix it not started, Release not started"
        );
    }

    #[test]
    fn fills_a_finished_task_and_a_pipeline_of_one_step() {
        let done = comet_of(&make_task(
            json!({"stages": six(), "stage": "review", "state": "done"}),
        ));
        assert_eq!(
            (done.progress, done.state, done.stage),
            (1.0, TaskState::Done, None)
        );
        let one = comet_of(&make_task(
            json!({"stages": ["implement"], "stage": "implement"}),
        ));
        assert_eq!(one.progress, 1.0);
    }

    #[test]
    fn lists_every_step_with_its_state_for_the_tooltip() {
        let task = make_task(json!({
            "stages": six(), "stage": "build", "state": "needs-input",
            "lanes": {"test-spec": "done", "implement": "needs-input"}
        }));
        assert_eq!(
            summary(&task),
            "Context done, Spec done, Plan done, Test spec done, Implement needs input, \
             Automated tests not started, Manual review not started"
        );
    }

    #[test]
    fn the_memo_matches_a_fresh_comet_and_follows_a_new_task_pointer() {
        let held = |id: &str| MEMO.with_borrow(|memo| memo.get(id).map(|kept| kept.at));
        let task = Arc::new(make_task(json!({"stages": six(), "stage": "plan"})));
        assert_eq!(comet_of(&task), fresh_comet(&task));
        assert_eq!(comet_of(&task), fresh_comet(&task));
        assert_eq!(held("T-0001"), Some(address(&task)));
        // The task moved on: a new pointer replaces the kept comet of its id.
        let moved = Arc::new(make_task(json!({"stages": six(), "stage": "testing"})));
        assert_eq!(comet_of(&moved), fresh_comet(&moved));
        assert_eq!(comet_of(&moved).at, 5);
        assert_eq!(held("T-0001"), Some(address(&moved)));
    }

    #[test]
    fn the_memo_does_not_trust_a_changed_task_at_the_same_address() {
        let mut task = Arc::new(make_task(json!({"stages": six(), "stage": "plan"})));
        assert_eq!(comet_of(&task).at, 3);
        // Only one holder, so the task changes in place.
        Arc::make_mut(&mut task).stage = "testing".into();
        assert_eq!(held_address(&task), address(&task));
        assert_eq!(comet_of(&task), fresh_comet(&task));
        assert_eq!(comet_of(&task).at, 5);
    }

    fn held_address(task: &Task) -> usize {
        MEMO.with_borrow(|memo| memo.get(&task.id).map_or(0, |kept| kept.at))
    }

    #[test]
    fn has_no_current_step_for_a_done_task_with_no_steps() {
        let comet = comet_of(&make_task(json!({"stages": [], "state": "done"})));
        assert_eq!((comet.progress, comet.at, comet.of), (1.0, 0, 0));
    }
}
