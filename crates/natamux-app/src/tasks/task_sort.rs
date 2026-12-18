//! The order of the task table (`sortTasks`, `nextSort`, `STATE_ORDER`).

use std::borrow::Borrow;
use std::cmp::{Ordering, Reverse};
use std::collections::BTreeMap;

use natamux_proto::agents::activity::TaskUsage;
use natamux_proto::tasks::task::{Task, TaskState};
use natamux_proto::workspaces::workspace::DiffStat;

use super::task_changes::task_of;
use crate::components::label_colors::label_key;

/// What needs the user comes first, finished work last. The default sort and the order of the
/// filter chips.
pub const STATE_ORDER: [TaskState; 10] = [
    TaskState::NeedsInput,
    TaskState::Review,
    TaskState::Failed,
    TaskState::Blocked,
    TaskState::Running,
    TaskState::Idle,
    TaskState::Ready,
    TaskState::Draft,
    TaskState::Done,
    TaskState::Cancelled,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SortKey {
    Id,
    Task,
    State,
    Labels,
    Agent,
    Branch,
    Changes,
    Pr,
    Cost,
    Activity,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortDirection {
    Asc,
    Desc,
}

/// None is the default order: state group, then id descending.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColumnSort {
    pub key: SortKey,
    pub direction: SortDirection,
}

pub type TaskSort = Option<ColumnSort>;

/// A state's place in `STATE_ORDER`. A state this build does not know sorts first, as `indexOf`
/// gives -1 in the web app.
pub fn state_rank(state: TaskState) -> i32 {
    STATE_ORDER
        .iter()
        .position(|known| *known == state)
        .map_or(-1, |at| at as i32)
}

/// "T-0042" -> 42, so T-10000 sorts after T-9999.
pub fn task_number(id: &str) -> i64 {
    let digits = id
        .trim_start_matches(|c: char| !c.is_ascii_digit())
        .chars()
        .take_while(char::is_ascii_digit);
    let mut number: i64 = 0;
    for digit in digits {
        let Some(value) = digit.to_digit(10) else {
            return 0;
        };
        // A number too long for i64 is 0, as `parse` gave.
        let Some(next) = number
            .checked_mul(10)
            .and_then(|shifted| shifted.checked_add(i64::from(value)))
        else {
            return 0;
        };
        number = next;
    }
    number
}

fn by_id(a: &Task, b: &Task) -> Ordering {
    task_number(&b.id)
        .cmp(&task_number(&a.id))
        .then_with(|| b.id.cmp(&a.id))
}

fn by_default(a: &Task, b: &Task) -> Ordering {
    state_rank(a.state)
        .cmp(&state_rank(b.state))
        .then_with(|| by_id(a, b))
}

/// The number at the end of the pull request link, with an optional slash after it.
fn pull_request_order(task: &Task) -> Option<f64> {
    let link = task.pr.as_deref()?;
    let link = link.strip_suffix('/').unwrap_or(link);
    let start = link.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    link[start..]
        .parse::<u64>()
        .ok()
        .map(|number| number as f64)
}

/// The labels' normalised names, sorted and joined: "bug, ui". None without labels.
pub(crate) fn labels_order(labels: &[String]) -> Option<String> {
    let mut keys: Vec<String> = labels.iter().map(|name| label_key(name)).collect();
    keys.retain(|key| !key.is_empty());
    keys.sort();
    keys.dedup();
    (!keys.is_empty()).then(|| keys.join(", "))
}

/// What a task is worth under a sort key. None means it has no value, and such tasks go last.
#[derive(Clone, Debug, PartialEq)]
enum SortValue {
    Number(f64),
    Text(String),
}

fn compare_values(left: &SortValue, right: &SortValue) -> Ordering {
    match (left, right) {
        (SortValue::Number(a), SortValue::Number(b)) => a.partial_cmp(b).unwrap_or(Ordering::Equal),
        (SortValue::Text(a), SortValue::Text(b)) => a.cmp(b),
        _ => Ordering::Equal,
    }
}

fn sort_value(
    task: &Task,
    key: SortKey,
    diff_stats: &BTreeMap<String, DiffStat>,
    usage: &BTreeMap<String, TaskUsage>,
) -> Option<SortValue> {
    let text = |value: &Option<String>| value.clone().map(SortValue::Text);
    match key {
        SortKey::Id => Some(SortValue::Number(task_number(&task.id) as f64)),
        SortKey::Task => Some(SortValue::Text(task.title.to_lowercase())),
        SortKey::State => Some(SortValue::Number(f64::from(state_rank(task.state)))),
        SortKey::Labels => labels_order(&task.labels).map(SortValue::Text),
        SortKey::Agent => text(&task.agent),
        SortKey::Branch => text(&task.branch),
        SortKey::Changes => diff_stats
            .get(&task.id)
            .filter(|stat| stat.files != 0)
            .map(|stat| SortValue::Number((stat.added + stat.removed) as f64)),
        SortKey::Pr => pull_request_order(task).map(SortValue::Number),
        SortKey::Cost => usage
            .get(&task.id)
            .and_then(|row| row.cost_usd)
            .map(SortValue::Number),
        SortKey::Activity => Some(SortValue::Text(task.updated_at.clone())),
    }
}

/// `sort_task_refs` with owned tasks, for the tests.
#[cfg(test)]
pub fn sort_tasks(
    tasks: &[Task],
    sort: TaskSort,
    diff_stats: &BTreeMap<String, DiffStat>,
    usage: &BTreeMap<String, TaskUsage>,
) -> Vec<Task> {
    sort_task_refs(tasks.iter().collect(), sort, diff_stats, usage)
        .into_iter()
        .cloned()
        .collect()
}

/// The same tasks in a stable order, borrowed. Ties fall back to the default order, so two rows
/// never swap places just because a value is equal. The tasks are held by value or shared.
pub fn sort_task_refs<'a, T: Borrow<Task>>(
    mut sorted: Vec<&'a T>,
    sort: TaskSort,
    diff_stats: &BTreeMap<String, DiffStat>,
    usage: &BTreeMap<String, TaskUsage>,
) -> Vec<&'a T> {
    let Some(column) = sort else {
        // `by_default` as a key read once per task: the table sorts on each task event.
        sorted.sort_by_cached_key(|held| {
            let task = task_of(*held);
            let number = Reverse(task_number(&task.id));
            (state_rank(task.state), number, Reverse(task.id.as_str()))
        });
        return sorted;
    };
    // The value is made once per task, not twice per compare.
    let mut keyed: Vec<(Option<SortValue>, &'a T)> = sorted
        .into_iter()
        .map(|held| {
            let value = sort_value(task_of(held), column.key, diff_stats, usage);
            (value, held)
        })
        .collect();
    keyed.sort_by(|(left, a), (right, b)| {
        let (a, b) = (task_of(*a), task_of(*b));
        match (left, right) {
            (None, None) => by_default(a, b),
            (None, Some(_)) => Ordering::Greater,
            (Some(_), None) => Ordering::Less,
            (Some(left), Some(right)) => {
                let order = compare_values(left, right);
                let order = if column.direction == SortDirection::Desc {
                    order.reverse()
                } else {
                    order
                };
                order.then_with(|| by_default(a, b))
            }
        }
    });
    keyed.into_iter().map(|(_, held)| held).collect()
}

/// A click on a column header: first ascending, then descending, then the default order again.
pub fn next_sort(current: TaskSort, key: SortKey) -> TaskSort {
    match current {
        Some(column) if column.key == key => match column.direction {
            SortDirection::Asc => Some(ColumnSort {
                key,
                direction: SortDirection::Desc,
            }),
            SortDirection::Desc => None,
        },
        _ => Some(ColumnSort {
            key,
            direction: SortDirection::Asc,
        }),
    }
}

#[cfg(test)]
#[path = "task_sort_tests.rs"]
mod tests;
