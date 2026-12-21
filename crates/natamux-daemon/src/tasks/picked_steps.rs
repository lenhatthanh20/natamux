//! `--stages`: the steps a new task gets when the caller names the stages (design 6.4).

use natamux_proto::stages::resolve::{active_steps, resolve_steps, step_refs_of};
use natamux_proto::stages::schema::{Step, StepRef};

use crate::tasks::errors::{TaskError, TaskResult};

/// What one id takes: the whole step, one stage inside it, or a group inside a branch path.
enum Take {
    Whole,
    Stage,
    PathGroup(StepRef),
}

/// One picked id and where it sits: the top-level index and the places it covers inside it, as
/// in `Step::stages()` order. A whole step covers every place.
struct Pick {
    id: String,
    top: usize,
    first: usize,
    last: usize,
    take: Take,
}

/// The active steps that `picked` names, kept in project order. A new order could break a stage
/// that reads an earlier one's file. A top-level id takes its step whole; the id of a stage
/// inside a group or a branch takes only that stage, as a plain stage.
pub(super) fn picked_steps(picked: &[String], settings: &[Step]) -> TaskResult<Vec<Step>> {
    let active = active_steps(settings);
    let mut picks = Vec::new();
    for id in picked {
        match locate(&active, id) {
            Some(pick) => picks.push(pick),
            None => return Err(not_found(id, &active, settings)),
        }
    }
    // A repeat is out of order too: the next pick must start after the last one ends.
    let in_order = picks
        .windows(2)
        .all(|pair| (pair[1].top, pair[1].first) > (pair[0].top, pair[0].last));
    if !in_order {
        return Err(TaskError::Edit(format!(
            "Stages must keep the project order: {}.",
            list_of(&active)
        )));
    }
    Ok(resolve_steps(&refs_of(&picks, &active), settings))
}

fn not_found(id: &str, active: &[Step], settings: &[Step]) -> TaskError {
    let list = list_of(active);
    if settings.iter().any(|step| step.holds(id)) {
        return TaskError::Edit(format!(
            "Stage \"{id}\" is off in this project. Stages of this project: {list}."
        ));
    }
    TaskError::Edit(format!(
        "Unknown stage \"{id}\". Stages of this project: {list}."
    ))
}

/// `id (a, b)` for a group or a branch, the stages of a branch flat.
fn list_of(active: &[Step]) -> String {
    let names: Vec<String> = active
        .iter()
        .map(|step| match step {
            Step::Stage(_) => step.id().to_string(),
            _ => {
                let stages = step.stages();
                let inner: Vec<&str> = stages.iter().map(|each| each.id.as_str()).collect();
                format!("{} ({})", step.id(), inner.join(", "))
            }
        })
        .collect();
    names.join(", ")
}

fn locate(active: &[Step], id: &str) -> Option<Pick> {
    let pick = |top: usize, first: usize, last: usize, take: Take| Pick {
        id: id.to_string(),
        top,
        first,
        last,
        take,
    };
    if let Some(top) = active.iter().position(|step| step.id() == id) {
        return Some(pick(top, 0, usize::MAX, Take::Whole));
    }
    for (top, step) in active.iter().enumerate() {
        match step {
            Step::Group(group) => {
                if let Some(place) = group.parallel.iter().position(|each| each.id == id) {
                    return Some(pick(top, place, place, Take::Stage));
                }
            }
            Step::Branch(branch) => {
                let mut place = 0;
                for item in branch.paths.iter().flat_map(|path| path.stages.iter()) {
                    let size = item.stages().len();
                    if item.id() == id && item.is_group() {
                        let last = place + size - 1;
                        let group = step_refs_of(std::slice::from_ref(item)).remove(0);
                        return Some(pick(top, place, last, Take::PathGroup(group)));
                    }
                    if let Some(inner) = item.stages().iter().position(|stage| stage.id == id) {
                        return Some(pick(top, place + inner, place + inner, Take::Stage));
                    }
                    place += size;
                }
            }
            Step::Stage(_) => {}
        }
    }
    None
}

fn refs_of(picks: &[Pick], active: &[Step]) -> Vec<StepRef> {
    let mut refs = Vec::new();
    let mut at = 0;
    while at < picks.len() {
        let top = picks[at].top;
        let end = picks[at..]
            .iter()
            .take_while(|pick| pick.top == top)
            .count()
            + at;
        let same = &picks[at..end];
        at = end;
        match (&active[top], &same[0].take) {
            (step, Take::Whole) => refs.extend(step_refs_of(std::slice::from_ref(step))),
            (Step::Group(group), _) if same.len() > 1 => refs.push(StepRef::Group {
                id: group.id.clone(),
                parallel: same.iter().map(|pick| pick.id.clone()).collect(),
            }),
            _ => refs.extend(same.iter().map(plain_ref)),
        }
    }
    refs
}

/// A branch path's group is taken whole; one stage left in it runs as a plain stage.
fn plain_ref(pick: &Pick) -> StepRef {
    match &pick.take {
        Take::PathGroup(StepRef::Group { id, parallel }) if parallel.len() > 1 => StepRef::Group {
            id: id.clone(),
            parallel: parallel.clone(),
        },
        Take::PathGroup(StepRef::Group { parallel, .. }) if parallel.len() == 1 => {
            StepRef::Stage(parallel[0].clone())
        }
        Take::PathGroup(other) => other.clone(),
        _ => StepRef::Stage(pick.id.clone()),
    }
}
