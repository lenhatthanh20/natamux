//! A patched tree must equal a full build after any run of switches and task events.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;
use std::sync::Arc;

use natamux_proto::projects::repo::Repo;
use natamux_proto::tasks::task::{Task, TaskState};
use natamux_proto::terminals::list::TerminalList;

use super::super::{TreeInput, TreeModel};
use crate::sidebar::card_rules::opened_folds;
use crate::sidebar::sidebar_sort::SidebarSort;
use crate::sidebar::sidebar_tree::with_fold;
use crate::sidebar::tree_lines::{LinesChange, changed_lines};
use crate::sidebar::workspace_groups::{Hold, held_id, held_state, next_hold};

const STATES: [TaskState; 10] = [
    TaskState::Draft,
    TaskState::Ready,
    TaskState::Running,
    TaskState::Idle,
    TaskState::NeedsInput,
    TaskState::Review,
    TaskState::Failed,
    TaskState::Blocked,
    TaskState::Done,
    TaskState::Cancelled,
];

/// A small random source, so a failed run can be run again from its seed.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % sides as u64) as usize
    }
}

fn repo(id: &str) -> Repo {
    Repo {
        id: id.into(),
        name: format!("project {id}"),
        path: format!("/src/{id}"),
        worktrees_dir: None,
    }
}

struct World {
    repos: Vec<Repo>,
    tasks: Vec<Arc<Task>>,
    current: Option<String>,
    hold: Hold,
    folds: Vec<(String, bool)>,
    pinned: Vec<String>,
    sort: SidebarSort,
    filter: String,
    terminals: BTreeMap<String, TerminalList>,
}

impl World {
    fn new(dice: &mut Dice) -> World {
        let repos = vec![repo("a"), repo("b"), repo("c")];
        let tasks = (0..40)
            .map(|index| {
                let repo = ["a", "b", "c"][index % 3];
                // Some subtasks of a task of the same project made before them.
                let parent =
                    (index >= 6 && dice.roll(4) == 0).then(|| format!("T-{:04}", index - 3));
                Arc::new(Task {
                    id: format!("T-{index:04}"),
                    title: format!("Task {index}"),
                    state: STATES[dice.roll(STATES.len())],
                    repo: Some(repo.into()),
                    parent_id: parent,
                    workspace: (dice.roll(8) != 0).then(|| format!("/work/{index}")),
                    created_at: format!("2026-10-{:02}T09:00:00.000Z", 1 + index % 28),
                    updated_at: "2026-10-22T09:00:00.000Z".into(),
                    ..Task::default()
                })
            })
            .collect();
        World {
            repos,
            tasks,
            current: None,
            hold: Hold::default(),
            folds: Vec::new(),
            pinned: Vec::new(),
            sort: SidebarSort::Newest,
            filter: String::new(),
            terminals: BTreeMap::new(),
        }
    }

    fn input(&self) -> TreeInput<'_> {
        TreeInput {
            repos: &self.repos,
            tasks: &self.tasks,
            filter: &self.filter,
            current_id: self.current.as_deref(),
            held_id: held_id(&self.hold),
            held_state: held_state(&self.hold),
            pinned: &self.pinned,
            sort: self.sort,
            folds: &self.folds,
            terminals: &self.terminals,
        }
    }

    /// One task changed as `change` says, as a new pointer, as the feed gives it.
    fn change(&mut self, at: usize, change: impl FnOnce(&mut Task)) {
        let mut task = (*self.tasks[at]).clone();
        change(&mut task);
        self.tasks[at] = Arc::new(task);
    }

    /// A newer task goes to the front of the list, as `upsert_task_in` puts it.
    fn move_front(&mut self, at: usize) {
        let task = self.tasks.remove(at);
        self.tasks.insert(0, task);
    }

    /// What `Dashboard::open` does to the tree's inputs.
    fn switch(&mut self, at: usize) {
        let task = Arc::clone(&self.tasks[at]);
        self.folds = opened_folds(&self.folds, self.current.as_deref(), &task);
        self.current = Some(task.id.clone());
    }

    /// What `WorkspaceTree::build_model` does before each build.
    fn follow_hold(&mut self) {
        self.hold = next_hold(&self.hold, self.current.as_deref(), &self.tasks);
    }

    fn step(&mut self, dice: &mut Dice) {
        let at = dice.roll(self.tasks.len());
        let id = self.tasks[at].id.clone();
        match dice.roll(12) {
            0..=3 => self.switch(at),
            4..=5 => {
                let state = STATES[dice.roll(STATES.len())];
                self.change(at, |task| {
                    task.state = state;
                    task.updated_at = "2026-10-23T09:00:00.000Z".into();
                });
                self.move_front(at);
            }
            6 => self.change(at, |task| task.title = format!("Renamed {}", task.id)),
            7 => self.change(at, |task| task.repo = Some("b".into())),
            8 => {
                let open = dice.roll(2) == 0;
                self.folds = with_fold(&self.folds, &format!("task:{id}"), open);
            }
            9 => {
                self.filter = match self.filter.as_str() {
                    "" => "renamed".into(),
                    _ => String::new(),
                };
            }
            10 => {
                let list = TerminalList {
                    terminals: ["1".to_string()].into_iter().collect(),
                    ..TerminalList::default()
                };
                self.terminals.insert(id, list);
            }
            _ => {
                if self.pinned.contains(&id) {
                    self.pinned.retain(|pinned| *pinned != id);
                } else {
                    self.pinned.push(id);
                }
            }
        }
    }
}

fn assert_same(patched: &TreeModel, full: &TreeModel, seed: u64, step: usize) {
    let at = format!("seed {seed}, step {step}");
    assert_eq!(patched.groups, full.groups, "groups, {at}");
    assert_eq!(patched.infos, full.infos, "infos, {at}");
    assert_eq!(patched.filtered, full.filtered, "filtered, {at}");
    assert_eq!(patched.rows, full.rows, "rows, {at}");
    assert_eq!(patched.open, full.open, "open cards, {at}");
    assert_eq!(patched.entries, full.entries, "entries, {at}");
    assert_eq!(patched.lines, full.lines, "lines, {at}");
    assert_eq!(patched.reads_terminals, full.reads_terminals, "{at}");
    assert_eq!(patched.workspaces, full.workspaces, "workspaces, {at}");
    assert_eq!(patched.line_index, full.line_index, "line index, {at}");
    assert_eq!(patched.entry_index, full.entry_index, "entry index, {at}");
}

#[test]
fn after_random_switches_and_task_events_the_patched_tree_equals_a_full_build() {
    let mut patches = 0;
    for seed in 1..=40_u64 {
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut world = World::new(&mut dice);
        let mut model = TreeModel::build(&world.input());
        for step in 0..60 {
            world.step(&mut dice);
            world.follow_hold();
            let input = world.input();
            let next = match model.patch(&input) {
                Some(patched) => {
                    patches += 1;
                    patched
                }
                None => TreeModel::build(&input),
            };
            assert_same(&next, &TreeModel::build(&input), seed, step);
            model = next;
        }
    }
    // Most steps are switches and one-task events: the runs must reach the patch.
    assert!(patches > 40 * 60 / 3, "only {patches} patches");
}

#[test]
fn a_switch_and_a_new_state_are_patched_but_a_new_project_is_not() {
    let mut dice = Dice(7);
    let mut world = World::new(&mut dice);
    let model = TreeModel::build(&world.input());
    world.switch(4);
    assert!(model.patch(&world.input()).is_some());

    let at = world
        .tasks
        .iter()
        .position(|task| !task.state.is_finished())
        .unwrap();
    world.change(at, |task| task.title = "Another title".into());
    assert!(model.patch(&world.input()).is_some());

    let model = TreeModel::build(&world.input());
    let other = if world.tasks[at].repo.as_deref() == Some("c") {
        "a"
    } else {
        "c"
    };
    world.change(at, |task| task.repo = Some(other.into()));
    assert!(model.patch(&world.input()).is_none());
    let model = TreeModel::build(&world.input());
    world.change(at, |task| task.state = TaskState::Done);
    assert!(model.patch(&world.input()).is_none());
}

// T-0466: labels are not part of the grouping, but the card draws them, so its line must change.
#[test]
fn a_labels_only_change_is_patched_and_redraws_its_card() {
    let mut dice = Dice(11);
    let mut world = World::new(&mut dice);
    let model = TreeModel::build(&world.input());
    let at = world
        .tasks
        .iter()
        .position(|task| model.line_of(&format!("task:{}", task.id)).is_some())
        .unwrap();
    let line = model
        .line_of(&format!("task:{}", world.tasks[at].id))
        .unwrap();
    world.change(at, |task| task.labels = vec!["bug".into(), "ui".into()]);
    let input = world.input();
    let patched = model.patch(&input).expect("patched");
    assert_same(&patched, &TreeModel::build(&input), 11, 0);
    match changed_lines(&model.lines, &patched.lines) {
        LinesChange::Range(range) => assert!(range.contains(&line), "{range:?}, line {line}"),
        other => panic!("the card's line must be drawn again: {other:?}"),
    }
}

#[test]
fn under_every_sort_the_patched_tree_equals_a_full_build() {
    for (index, sort) in SidebarSort::ALL.into_iter().enumerate() {
        for seed in 1..=20_u64 {
            let seed = seed + 100 * index as u64;
            let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
            let mut world = World::new(&mut dice);
            world.sort = sort;
            let mut model = TreeModel::build(&world.input());
            for step in 0..60 {
                if dice.roll(6) == 0 {
                    let at = dice.roll(world.tasks.len());
                    let labels: Vec<String> = match dice.roll(3) {
                        0 => Vec::new(),
                        1 => vec!["bug".into()],
                        _ => vec!["api".into(), "ui".into()],
                    };
                    world.change(at, |task| task.labels = labels);
                } else {
                    world.step(&mut dice);
                }
                world.follow_hold();
                let input = world.input();
                let next = model
                    .patch(&input)
                    .unwrap_or_else(|| TreeModel::build(&input));
                assert_same(&next, &TreeModel::build(&input), seed, step);
                model = next;
            }
        }
    }
}

#[test]
fn a_new_sort_builds_again() {
    let mut dice = Dice(5);
    let mut world = World::new(&mut dice);
    let model = TreeModel::build(&world.input());
    assert!(model.patch(&world.input()).is_some());
    world.sort = SidebarSort::Title;
    assert!(model.patch(&world.input()).is_none());
}

type Event = dyn Fn(&mut Task);

/// Under a sort that reads a value, a change of that value moves the row: a full build. Under
/// Newest first the same events keep the patch path.
#[test]
fn a_change_of_the_sorted_value_builds_again() {
    let mut dice = Dice(3);
    let world = World::new(&mut dice);
    let at = world
        .tasks
        .iter()
        .position(|task| !task.state.is_finished())
        .unwrap();
    let state = if world.tasks[at].state == TaskState::NeedsInput {
        TaskState::Running
    } else {
        TaskState::NeedsInput
    };
    let label = |task: &mut Task| task.labels = vec!["zz".into()];
    let rename = |task: &mut Task| task.title = "Zebra".into();
    let new_state = move |task: &mut Task| task.state = state;
    let events: [(SidebarSort, &Event); 3] = [
        (SidebarSort::Label, &label),
        (SidebarSort::Title, &rename),
        (SidebarSort::State, &new_state),
    ];
    for (sort, event) in events {
        for (under, patched) in [(sort, false), (SidebarSort::Newest, true)] {
            let mut world = World::new(&mut Dice(3));
            world.sort = under;
            let model = TreeModel::build(&world.input());
            world.change(at, event);
            let input = world.input();
            assert_eq!(
                model.patch(&input).is_some(),
                patched,
                "{sort:?} under {under:?}"
            );
        }
    }
}
