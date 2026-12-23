//! What a new agent stage needs of other tasks: it waits until they are done, then their work
//! comes into its tree before its agent starts. A parent gets the merged work of its subtasks, a
//! subtask that of the siblings it depends on. A merge that is not possible never fails the
//! stage: the agent is told what is missing (docs/design-delegation.md, 6.8).

use std::path::Path;

use natamux_git::exec::current_branch;
use natamux_git::merge::{MergeOutcome, NotMerged, NotMergedCause, WorkBranch, merge_branches};
use natamux_proto::events::task_event::TaskEvent;
use natamux_proto::stages::schema::Stage;
use natamux_proto::tasks::task::{Task, TaskState};
use natamux_stages::actions::{lane_state, run_by_agent};
use natamux_stages::subtask_work::{MissingWork, settled_tasks, work_in_tree, work_merged};
use serde_json::{Value, json};

use crate::stages::errors::StageResult;
use crate::stages::run::StageRun;
use crate::stages::runner::payload_text;
use crate::tasks::store::Blockers;
use crate::workspaces::branch_sync::is_main_branch;
use crate::workspaces::setup_script::WORKSPACE_WARNING_EVENT;

/// The work of other tasks that a stage goes on with.
#[derive(Default)]
struct NeededWork {
    branches: Vec<WorkBranch>,
    /// Each task that did it, with the place of its branch in `branches`.
    tasks: Vec<(String, usize)>,
    /// The tasks whose pull request was closed.
    closed: Vec<String>,
}

impl NeededWork {
    /// The tasks whose branch has a place that `of` accepts.
    fn tasks_at(&self, of: impl Fn(usize) -> bool) -> Vec<String> {
        let tasks = self.tasks.iter().filter(|(_, place)| of(*place));
        tasks.map(|(id, _)| id.clone()).collect()
    }

    /// The outcomes when git was not asked to merge, because of `detail`.
    fn refused(&self, detail: String) -> Vec<MergeOutcome> {
        let failure = MergeOutcome::NotMerged(NotMerged {
            cause: NotMergedCause::Git,
            files: Vec::new(),
            detail,
        });
        let rest = self.branches.iter().skip(1);
        std::iter::once(failure)
            .chain(rest.map(|_| MergeOutcome::NotTried))
            .collect()
    }

    /// The work that did not come in, one entry for each reason.
    fn missing(&self, outcomes: &[MergeOutcome]) -> Vec<MissingWork> {
        let closed = self.closed.iter().cloned().map(MissingWork::closed);
        let mut missing: Vec<MissingWork> = closed.collect();
        for (at, outcome) in outcomes.iter().enumerate() {
            let MergeOutcome::NotMerged(failure) = outcome else {
                continue;
            };
            // Only a failed fetch lets the branches after it come in.
            let last = match failure.cause {
                NotMergedCause::Fetch => at,
                _ => outcomes.len(),
            };
            let tasks = self.tasks_at(|place| (at..=last).contains(&place));
            if tasks.is_empty() {
                continue;
            }
            let refs = self.branches.iter().skip(at).take(last - at + 1);
            let refs = refs.map(ToString::to_string).collect();
            missing.push(MissingWork::not_merged(tasks, refs, failure));
        }
        missing
    }
}

/// What a start tells about that work: in the log of the task, and to its agent.
#[derive(Default)]
pub(super) struct WorkReport {
    warnings: Vec<Value>,
    notes: Vec<String>,
}

impl WorkReport {
    /// The notes go after the stage prompt, which can start with a skill call.
    pub(super) fn add_note(&self, prompt: String) -> String {
        if self.notes.is_empty() {
            return prompt;
        }
        format!("{prompt}\n\n{}", self.notes.join("\n\n"))
    }
}

impl StageRun {
    /// The agent may not start before the tasks it depends on are done, nor a new stage before
    /// the open subtasks, whose work it goes on with. The stage stays ready and starts when they
    /// are. A dependency that the task started with holds no later stage (`Task::held_by`).
    pub(super) fn held_by_tasks(
        &self,
        task: &Task,
        stage: &Stage,
        blockers: &Blockers,
        resumed: bool,
    ) -> StageResult<bool> {
        let depends = !blockers.waiting_on.is_empty();
        if !depends && (resumed || !self.waits_for_subtasks(task, blockers)) {
            return Ok(false);
        }
        self.state().waiting_for_tasks.insert(task.id.clone());
        if depends {
            self.make_ready(task, stage)?;
        }
        Ok(true)
    }

    /// A stage that waits is `ready` in the log: the lists of waiting tasks are gone after a
    /// restart, which starts a ready stage again only, as a draft may be one that nobody started.
    pub(super) fn make_ready(&self, task: &Task, stage: &Stage) -> StageResult<()> {
        if lane_state(task, &self.step_of(task)?, &stage.id) == TaskState::Draft {
            self.apply_system(&task.id, "task.readied", json!({ "stage": stage.id }))?;
        }
        Ok(())
    }

    /// The work of other tasks that a new stage of `task` needs; None when there is none.
    /// `done`: its done subtasks.
    fn needed_work(&self, task: &Task, done: &[String]) -> Option<NeededWork> {
        if !done.is_empty() {
            // Pull requests of subtasks go into the task's branch on origin.
            return Some(NeededWork {
                branches: vec![WorkBranch::Origin(task.branch.clone()?)],
                tasks: done.iter().map(|id| (id.clone(), 0)).collect(),
                closed: Vec::new(),
            });
        }
        let parent_id = task.parent_id.as_ref()?;
        if task.depends_on.is_empty() {
            return None;
        }
        let events = self.events(&task.id);
        let settled: Vec<String> = events
            .iter()
            .flat_map(|stored| settled_tasks(&stored.event.payload))
            .collect();
        let siblings = task
            .depends_on
            .iter()
            .filter(|id| !settled.contains(id))
            .filter_map(|id| self.task(id).ok())
            .filter(|other| other.parent_id.as_ref() == Some(parent_id))
            .filter(|other| other.state == TaskState::Done);
        let base = self.task(parent_id).ok().and_then(|parent| parent.branch);
        let mut needed = NeededWork::default();
        // First, as the state of a pull request that Natamux knows can be old.
        needed.branches.extend(base.clone().map(WorkBranch::Origin));
        for sibling in siblings {
            let status = sibling.pr_status.as_ref();
            match (status.map(|status| status.state.as_str()), sibling.branch) {
                (Some("closed"), _) => needed.closed.push(sibling.id),
                (Some("merged"), _) => {
                    if base.is_some() {
                        needed.tasks.push((sibling.id, 0));
                    }
                }
                (_, Some(branch)) => {
                    needed.tasks.push((sibling.id, needed.branches.len()));
                    needed.branches.push(WorkBranch::Local(branch));
                }
                (_, None) => {}
            }
        }
        let any = !needed.tasks.is_empty() || !needed.closed.is_empty();
        any.then_some(needed)
    }

    /// Whether a new stage of `task` would bring in work of other tasks.
    pub(super) fn needs_work(&self, task: &Task, done: &[String]) -> bool {
        self.needed_work(task, done).is_some()
    }

    /// The main branch that a person switched the task's folder to, in place of the task's own
    /// one: the work of other tasks never goes into it.
    fn main_branch_in(&self, task: &Task, workspace: &Path) -> Option<String> {
        let now = current_branch(workspace)?;
        let switched = task.branch.as_deref() != Some(now.as_str())
            && is_main_branch(&*self.options.repo_path, task, &now);
        switched.then_some(now)
    }

    /// Brings the work of other tasks into the tree of a new agent stage.
    pub(super) fn bring_in_work(
        &self,
        task: &Task,
        stage: &Stage,
        workspace: &Path,
        done: &[String],
    ) -> StageResult<WorkReport> {
        let needed = run_by_agent(stage).then(|| self.needed_work(task, done));
        let Some(needed) = needed.flatten() else {
            return Ok(WorkReport::default());
        };
        // A restart during the merge starts a ready stage again (`wait_again`).
        self.make_ready(task, stage)?;
        let outcomes = if needed.tasks.is_empty() {
            Vec::new()
        } else if let Some(main) = self.main_branch_in(task, workspace) {
            let own = task.branch.as_deref().unwrap_or("the branch of the task");
            needed.refused(format!("this folder is on {main}, not on {own}"))
        } else {
            merge_branches(workspace, &needed.branches)
        };
        let missing = needed.missing(&outcomes);
        let warning_of = |work: &MissingWork| work.warning(&stage.id);
        let mut warnings: Vec<Value> = missing.iter().map(warning_of).collect();
        let is_parent = !done.is_empty();
        let came_in = |at: &usize| match outcomes.get(*at) {
            Some(MergeOutcome::Merged) => true,
            // A parent's log tells of merge commits only.
            Some(MergeOutcome::AlreadyIn | MergeOutcome::FastForwarded) => !is_parent,
            _ => false,
        };
        let tasks = needed.tasks_at(|place| came_in(&place));
        if !tasks.is_empty() {
            let places = 0..needed.branches.len();
            let refs: Vec<String> = places
                .filter(came_in)
                .map(|at| needed.branches[at].to_string())
                .collect();
            let told = if is_parent { work_merged } else { work_in_tree };
            warnings.push(told(&stage.id, &tasks, &refs));
        }
        let is_subtask = task.parent_id.is_some();
        let notes = missing.iter().map(|work| work.note(is_subtask)).collect();
        Ok(WorkReport { warnings, notes })
    }

    /// Writes down what happened to the work, after `stage.started`: the notes of a start are
    /// easy to find then.
    pub(super) fn log_work(&self, task_id: &str, work: &WorkReport) {
        for warning in &work.warnings {
            let logged = self.record(task_id, WORKSPACE_WARNING_EVENT, warning.clone());
            if let Err(error) = logged {
                eprintln!("The merged work of {task_id} is not logged: {error}");
            }
        }
    }

    /// The notes of the last start of a stage, for a prompt that is sent again.
    pub(super) fn work_told_before(&self, task: &Task, stage: &Stage) -> WorkReport {
        let events = self.events(&task.id);
        let id = stage.id.as_str();
        let of_stage = |event: &&TaskEvent| payload_text(event, "stage") == Some(id);
        let newest_first = events.iter().rev().map(|stored| &stored.event);
        let mut notes: Vec<String> = newest_first
            .filter(of_stage)
            .take_while(|event| event.kind != "stage.started")
            .filter_map(|event| MissingWork::of_warning(&event.payload))
            .map(|work| work.note(task.parent_id.is_some()))
            .collect();
        notes.reverse();
        WorkReport {
            warnings: Vec::new(),
            notes,
        }
    }
}
