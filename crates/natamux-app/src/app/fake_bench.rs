//! `--bench-flows` only: more projects, tasks and stages than the seed, and fake agents that keep
//! the feed busy. The shots never call these, so they keep the seed data.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use natamux_client::DashboardEvent;
use natamux_proto::agents::activity::AgentActivity;
use natamux_proto::projects::repo::Repo;
use natamux_proto::tasks::task::TaskState;

use super::{Data, FakeDaemon, NOW};

/// The states of the grown tasks that are not Done, in turn.
const OPEN_STATES: [TaskState; 5] = [
    TaskState::Running,
    TaskState::NeedsInput,
    TaskState::Review,
    TaskState::Ready,
    TaskState::Blocked,
];
/// Of every 10 agent events: 3 activity, 3 usage, 2 diff stats, 1 terminals, 1 task change.
const KINDS: u64 = 10;

/// The id prefix of the projects `grow_projects` adds: grown tasks are spread over them.
const BENCH_REPO: &str = "bench-repo-";
/// The title prefix of grown tasks.
const BENCH_COPY: &str = "Bench copy ";

/// The fake agents stop when this is dropped.
pub struct FakeAgents {
    stop: Arc<AtomicBool>,
}

impl Drop for FakeAgents {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl FakeDaemon {
    /// Adds copies of the tasks, with new ids and titles, until there are `total`. The first
    /// `done` copies are Done, the others take the open states in turn. Every feed gets the list.
    pub fn grow_tasks(&self, total: usize, done: usize) {
        let mut data = self.data();
        data.grow(total, done);
        data.tasks_changed();
    }

    /// Adds copies of the first project until there are `total`, and spreads the tasks that
    /// `grow_tasks` added over the new ones. Every feed gets the projects and the tasks.
    pub fn grow_projects(&self, total: usize) {
        let mut data = self.data();
        if data.grow_repos(total) {
            let event = data.repos_event();
            data.send(event);
            data.tasks_changed();
        }
    }

    /// Gives every task `grow_tasks` added a pipeline of `stages` stages, with parallel groups
    /// (`stages::bench_stages`). Every feed gets the tasks.
    pub fn grow_stages(&self, stages: usize) {
        let mut data = self.data();
        let steps = super::stages::bench_stages(stages);
        for task in data.tasks.iter_mut().filter(|task| is_grown(task)) {
            task.stages = steps.clone();
            task.stage = "s1".into();
        }
        data.tasks_changed();
    }

    /// The tasks the fake has terminal rows for: the panes of the Agents grid.
    pub fn tasks_with_terminals(&self) -> Vec<String> {
        self.data().terminals.keys().cloned().collect()
    }

    /// A task changed as a hook changes it: a new title. False when there is no such task.
    pub fn touch_task(&self, task_id: &str, title: &str) -> bool {
        let mut data = self.data();
        let Some(event) = data.retitle(task_id, title) else {
            return false;
        };
        data.send(event);
        true
    }

    /// `agents` fake agents on the first tasks that are not finished send `per_second` events a
    /// second in all, on a thread of their own, until the result is dropped.
    pub fn start_agents(&'static self, agents: usize, per_second: u32) -> FakeAgents {
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let gap = Duration::from_secs(1) / per_second.max(1);
        // The agents are the first open tasks. They are looked up once: a step then costs one
        // event, not a walk over every task.
        let ids = self.data().agent_ids(agents);
        std::thread::spawn(move || {
            let mut step = 0;
            while !stopped.load(Ordering::Relaxed) {
                self.agent_step_of(step, &ids);
                step += 1;
                std::thread::sleep(gap);
            }
        });
        FakeAgents { stop }
    }

    /// One event of agent `step % agents`, to every feed.
    #[cfg(test)]
    pub fn agent_step(&self, step: u64, agents: usize) {
        let ids = self.data().agent_ids(agents);
        self.agent_step_of(step, &ids);
    }

    fn agent_step_of(&self, step: u64, ids: &[String]) {
        let mut data = self.data();
        if let Some(event) = data.agent_event(step, ids) {
            data.send(event);
        }
    }
}

fn is_grown(task: &natamux_proto::tasks::task::Task) -> bool {
    task.title.starts_with(BENCH_COPY)
}

impl Data {
    /// The ids of the first `agents` tasks that are not finished.
    fn agent_ids(&self, agents: usize) -> Vec<String> {
        let open = |task: &&natamux_proto::tasks::task::Task| {
            !matches!(task.state, TaskState::Done | TaskState::Cancelled)
        };
        let open = self.tasks.iter().filter(open);
        open.take(agents).map(|task| task.id.clone()).collect()
    }

    /// Adds projects until there are `total`; true when it added any. Tasks that `grow` added
    /// are spread over the added projects in turn.
    fn grow_repos(&mut self, total: usize) -> bool {
        let Some(first) = self.repos.first().cloned() else {
            return false;
        };
        let before = self.repos.len();
        while self.repos.len() < total {
            let number = self.repos.len() + 1;
            self.repos.push(Repo {
                id: format!("{BENCH_REPO}{number}"),
                name: format!("bench-project-{number}"),
                path: format!("{}/bench-{number}", first.path),
                worktrees_dir: first.worktrees_dir.clone(),
            });
        }
        let ids: Vec<String> = self
            .repos
            .iter()
            .filter(|repo| repo.id.starts_with(BENCH_REPO))
            .map(|repo| repo.id.clone())
            .collect();
        if ids.is_empty() {
            return false;
        }
        for (at, task) in self
            .tasks
            .iter_mut()
            .filter(|task| is_grown(task))
            .enumerate()
        {
            task.repo = ids.get(at % ids.len()).cloned();
        }
        self.repos.len() > before
    }

    fn grow(&mut self, total: usize, done: usize) {
        let originals = self.tasks.clone();
        let spread: Vec<String> = self
            .repos
            .iter()
            .filter(|repo| repo.id.starts_with(BENCH_REPO))
            .map(|repo| repo.id.clone())
            .collect();
        let mut added = 0;
        while self.tasks.len() < total && !originals.is_empty() {
            let mut task = originals[added % originals.len()].clone();
            self.next_number += 1;
            task.id = format!("T-{:04}", self.next_number);
            task.title = format!("{BENCH_COPY}{} of {}", self.next_number, task.title);
            // A copy is no subtask and waits for nothing: the seed's links stay the seed's.
            task.parent_id = None;
            task.depends_on.clear();
            if let Some(repo) = spread.get(self.tasks.len() % spread.len().max(1)) {
                task.repo = Some(repo.clone());
            }
            task.state = match added.checked_sub(done) {
                None => TaskState::Done,
                Some(open) => OPEN_STATES[open % OPEN_STATES.len()],
            };
            self.tasks.push(task);
            added += 1;
        }
    }

    /// The new title, as the one-task event the client sends after the change.
    fn retitle(&mut self, task_id: &str, title: &str) -> Option<DashboardEvent> {
        let task = self.task_mut(task_id).ok()?;
        task.title = title.into();
        task.updated_at = NOW.into();
        Some(DashboardEvent::TaskChanged(Box::new(task.clone())))
    }

    fn agent_event(&mut self, step: u64, ids: &[String]) -> Option<DashboardEvent> {
        let index = usize::try_from(step).ok()? % ids.len().max(1);
        let id = ids.get(index)?.clone();
        Some(match step % KINDS {
            0..=2 => {
                let line = AgentActivity {
                    text: format!("Edit src/bench_{step}.rs"),
                    at: NOW.into(),
                };
                let lines = self.activity.entry(id).or_default();
                lines.insert("1".into(), line);
                DashboardEvent::Activity(self.activity.clone())
            }
            3..=5 => {
                let usage = self.usage.entry(id).or_default();
                usage.tokens += 1_000;
                usage.cost_usd = Some(usage.tokens as f64 * 0.000_003);
                DashboardEvent::Usage(self.usage.clone())
            }
            6 | 7 => {
                let stat = self.diff_stats.entry(id).or_default();
                stat.files = 1 + step % 7;
                stat.added += 3;
                stat.removed += 1;
                DashboardEvent::DiffStats(self.diff_stats.clone())
            }
            8 => {
                let list = self.terminals.entry(id.clone()).or_default();
                if !list.terminals.iter().any(|name| name == "1") {
                    list.terminals.push("1".into());
                }
                let program = if step.is_multiple_of(2) {
                    "claude"
                } else {
                    "zsh"
                };
                list.programs.insert("1".into(), Some(program.into()));
                DashboardEvent::Terminals {
                    task_id: id,
                    terminals: list.clone(),
                }
            }
            _ => self.retitle(&id, &format!("Bench task changed at step {step}"))?,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn grows_projects_and_spreads_the_grown_tasks_over_them() {
        let fake = FakeDaemon::default();
        let seed_repos = fake.data().repos.len();
        let seed_tasks = fake.data().tasks.len();
        fake.grow_tasks(seed_tasks + 60, 0);
        fake.grow_projects(seed_repos + 6);
        let data = fake.data();
        assert_eq!(data.repos.len(), seed_repos + 6);
        let grown = data.tasks.iter().filter(|task| is_grown(task));
        let repos: BTreeSet<String> = grown.filter_map(|task| task.repo.clone()).collect();
        assert_eq!(repos.len(), 6);
        assert!(repos.iter().all(|id| id.starts_with(BENCH_REPO)));
    }

    #[test]
    fn grown_stages_have_unique_ids_and_parallel_groups() {
        let fake = FakeDaemon::default();
        let seed_tasks = fake.data().tasks.len();
        fake.grow_tasks(seed_tasks + 3, 0);
        fake.grow_stages(50);
        let data = fake.data();
        let grown: Vec<_> = data.tasks.iter().filter(|task| is_grown(task)).collect();
        assert_eq!(grown.len(), 3);
        let mut ids: Vec<String> = Vec::new();
        for step in &grown[0].stages {
            match step.get("parallel").and_then(|lanes| lanes.as_array()) {
                Some(lanes) => {
                    ids.extend(lanes.iter().filter_map(|id| id.as_str()).map(String::from));
                }
                None => ids.extend(step.as_str().map(String::from)),
            }
        }
        assert_eq!(ids.len(), 50);
        assert_eq!(ids.iter().collect::<BTreeSet<_>>().len(), 50);
        assert!(
            grown[0]
                .stages
                .iter()
                .any(|step| step.get("parallel").is_some())
        );
    }

    #[test]
    fn an_agent_event_does_not_walk_the_task_list() {
        let fake = FakeDaemon::default();
        let ids = fake.data().agent_ids(3);
        assert_eq!(ids.len(), 3);
        let mut data = fake.data();
        assert!(data.agent_event(0, &ids).is_some());
        assert!(data.agent_event(0, &[]).is_none());
    }
}
