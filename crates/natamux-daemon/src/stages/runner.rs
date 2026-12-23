//! `stage-runner.ts`: moves tasks through their stages. Starts each stage when the task reaches
//! it, takes the report that a stage is done, checks the result and lets the gate decide
//! (docs/design-task-stages.md).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use natamux_core::security::{CiMode, ci_mode};
use natamux_core::stages::lanes::terminal_lane;
use natamux_core::stages::terminal_lane::{runs_a_command, stage_of_terminal};
use natamux_git::worktrees::tracks_path;
use natamux_proto::events::task_event::{RECORD_ONLY_EVENT_TYPES, TaskEvent};
use natamux_proto::stages::schema::{Stage, StageKind};
use natamux_proto::tasks::task::{Task, TaskState};
use natamux_proto::terminals::list::TerminalLane;
use natamux_stages::actions::{ENDS_STAGE, lane_state};
use natamux_stages::files::{archive_stage_files, exclude_stage_dir, restore_stage_files};
use natamux_store::attachments::restore_attachments;
use natamux_store::task_files::STAGE_DIR;
use serde_json::{Value, json};

use crate::shared::event_bus::DaemonMessage;
use crate::stages::ci_approval::{ci_branches_of, clean_ci_refs};
use crate::stages::errors::{StageError, StageResult};
use crate::stages::run::{EventInput, StageRun, StageRunOptions, Work, key, step_in};
use crate::tasks::helpers::position_of;
use crate::tasks::store::Blockers;
use crate::terminals::limits::MAIN_TERMINAL;

// Logged as a workspace.warning event, which shows its message.
const TRACKED_STAGE_DIR: &str =
    "This repo tracks .natamux-task; stage files there may be pre-filled by the repo.";

/// The runner's handle: the daemon and the routes call it.
#[derive(Clone)]
pub struct StageRunner {
    pub run: Arc<StageRun>,
}

impl StageRunner {
    pub fn new(options: StageRunOptions) -> StageRunner {
        StageRunner {
            run: StageRun::new(options),
        }
    }

    pub fn start(&self) {
        let weak = Arc::downgrade(&self.run);
        let id = self.run.options.bus.subscribe(move |message| {
            if let Some(run) = weak.upgrade() {
                run.on_message(message);
            }
        });
        *self
            .run
            .subscription
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(id);
        self.run.resume_ci_checks();
    }

    pub fn stop(&self) {
        let id = self
            .run
            .subscription
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        if let Some(id) = id {
            self.run.options.bus.unsubscribe(id);
        }
    }

    /// Waits for the work the runner started in the background. For tests.
    pub fn settle(&self) {
        self.run.settle();
    }
}

impl StageRun {
    fn on_message(&self, message: &DaemonMessage) {
        self.refresh_for(message);
        match message {
            DaemonMessage::TaskDeleted { task_id } => {
                self.finish(task_id, false);
                // A deleted subtask no longer holds its parent.
                self.close_all_freed_shells();
                self.start_waiting();
                self.start_waiting_for_slot();
            }
            DaemonMessage::TaskCreated { task } => self.on_created(task),
            DaemonMessage::TaskUpdated {
                task,
                event,
                accepted: true,
                moved,
            } => self.on_updated(task, event, *moved == Some(true)),
            // Refused for a done subtask, whose pull request the parent may wait for.
            DaemonMessage::TaskUpdated { task, event, .. }
                if task.parent_id.is_some()
                    && matches!(event.kind.as_str(), "pr.merged" | "pr.closed") =>
            {
                self.start_waiting();
            }
            _ => {}
        }
    }

    /// A new task whose first step reads its context starts it at once.
    fn on_created(&self, task: &Task) {
        let Ok(step) = self.step_of(task) else {
            return;
        };
        if step
            .stages()
            .iter()
            .any(|stage| stage.kind == StageKind::Context)
        {
            self.start_in_background(&task.id, &[TaskState::Draft, TaskState::Ready], None);
        }
    }

    fn on_updated(&self, task: &Task, event: &TaskEvent, moved: bool) {
        // Each piece of side work has its own error handling, so a failed one does not stop the
        // next stage.
        if ["stage.approved", "stage.passed", "stage.checked"].contains(&event.kind.as_str()) {
            self.archive(task);
        }
        self.delete_ci_branch(task);
        self.forget_failed_agent(&task.id, event);
        if event.kind == "workspace.created"
            && let Some(workspace) = &task.workspace
        {
            self.on_workspace_created(task, workspace);
        }
        if ENDS_STAGE.contains(&event.kind.as_str()) {
            self.end_stage_shell(task, event);
        }
        if event.kind == "stage.reopened" {
            self.end_left_shells(task);
        }
        self.follow_slot_task(task, event, moved);
        if moved {
            self.start_in_background(&task.id, &[TaskState::Ready], Some(event.clone()));
        } else if event.kind == "agent.resumed" && event.source != "agent" {
            let (task_id, event) = (task.id.clone(), event.clone());
            // As a start of the task, so a second start by hand waits for this one.
            self.background_start(&task.id, move |run, _| run.resume_stage(&task_id, &event));
        }
        let ended = task.state.is_finished();
        if ended && !RECORD_ONLY_EVENT_TYPES.contains(&event.kind.as_str()) {
            self.finish(&task.id, true);
        }
        if !RECORD_ONLY_EVENT_TYPES.contains(&event.kind.as_str()) {
            self.start_waiting_for_slot();
        }
        if ended && let Some(parent_id) = &task.parent_id {
            self.close_freed_shells(parent_id);
        }
        // A cancelled subtask no longer holds its parent.
        if ended || event.kind == "task.edited" {
            self.start_waiting();
        }
    }

    /// The CI branches only held snapshots for checks. A finished task deletes them once, in the
    /// project folder, with its local pins, whatever its CI setting is now. Gone already, or
    /// offline: only logged.
    fn delete_ci_branch(&self, task: &Task) {
        if !task.state.is_finished() || !self.state().ci_cleaned.insert(task.id.clone()) {
            return;
        }
        let (task_id, branch) = (task.id.clone(), task.branch.clone());
        let folder = self.repo_path(task);
        let forbid = ci_mode() == CiMode::Forbid;
        self.background(move |run| {
            let refs = ci_branches_of(&run.events(&task_id), branch.as_deref());
            clean_ci_refs(&folder, &task_id, &refs, forbid);
        });
    }

    fn archive(&self, task: &Task) {
        if let Err(error) =
            archive_stage_files(self.data_dir(), &task.id, task.workspace.as_deref())
        {
            eprintln!("Could not archive the stage files of {}: {error}", task.id);
        }
    }

    fn on_workspace_created(&self, task: &Task, workspace: &str) {
        if let Err(error) = restore_stage_files(self.data_dir(), &task.id, Some(workspace)) {
            eprintln!("Could not restore the stage files of {}: {error}", task.id);
        }
        if let Err(error) =
            restore_attachments(self.data_dir(), &task.id, Some(Path::new(workspace)))
        {
            eprintln!("Could not restore the attachments of {}: {error}", task.id);
        }
        let (task_id, folder) = (task.id.clone(), PathBuf::from(workspace));
        self.background(move |run| {
            if let Err(error) = exclude_stage_dir(&folder) {
                eprintln!("Could not ignore the stage folder of {task_id}: {error}");
            }
            if tracks_path(&folder, STAGE_DIR) {
                let payload = json!({ "message": TRACKED_STAGE_DIR });
                let _ = run.record(&task_id, "workspace.warning", payload);
            }
        });
        if self.state().waiting_for_workspace.remove(&task.id) {
            self.start_in_background(&task.id, &[TaskState::Ready, TaskState::Draft], None);
        }
    }

    pub fn start_in_background(
        &self,
        task_id: &str,
        states: &[TaskState],
        cause: Option<TaskEvent>,
    ) {
        let (id, states) = (task_id.to_string(), states.to_vec());
        self.background_start(task_id, move |run, _| {
            if let Err(error) = run.start_lanes(&id, &states, cause.as_ref()) {
                eprintln!("Could not start the stages of {id}: {error}");
            }
        });
    }

    /// Runs `start` on a thread of its own as the start of the task that `wait_for_start` waits
    /// for. It gets the one it takes the place of, which may still run.
    pub(super) fn background_start(
        &self,
        task_id: &str,
        start: impl FnOnce(&StageRun, Option<Arc<Work>>) + Send + 'static,
    ) {
        let work = Arc::new(Work::default());
        let before = self
            .state()
            .start_work
            .insert(task_id.into(), Arc::clone(&work));
        let task_id = task_id.to_string();
        self.background(move |run| {
            // Ends the work also when the start panics, so no action waits for it forever.
            let _done = WorkDone(Arc::clone(&work));
            start(&run, before);
            let mut state = run.state();
            if state
                .start_work
                .get(&task_id)
                .is_some_and(|now| Arc::ptr_eq(now, &work))
            {
                state.start_work.remove(&task_id);
            }
        });
    }

    /// Waits for the stages a task is starting now, also those a skip started after them.
    pub fn wait_for_start(&self, task_id: &str) {
        let mut work = self.state().start_work.get(task_id).cloned();
        while let Some(current) = work {
            current.wait();
            let next = self.state().start_work.get(task_id).cloned();
            work = next.filter(|next| !Arc::ptr_eq(next, &current));
        }
    }

    /// `wait_for_start` for a start listed after `before` was read. A caller that is itself the
    /// listed start would else wait for itself.
    pub(super) fn wait_for_new_start(&self, task_id: &str, before: Option<&Arc<Work>>) {
        let now = self.state().start_work.get(task_id).cloned();
        let Some(now) = now else { return };
        if before.is_none_or(|before| !Arc::ptr_eq(&now, before)) {
            self.wait_for_start(task_id);
        }
    }

    /// Whether a new stage of the task waits for its subtasks: the open ones, and with
    /// `agents.waitForMergedSubtasks` also the done ones whose pull request is open.
    pub(super) fn waits_for_subtasks(&self, task: &Task, blockers: &Blockers) -> bool {
        !blockers.open_subtasks.is_empty()
            || (!blockers.unmerged_subtasks.is_empty()
                && self.settings(task).agents.wait_for_merged_subtasks)
    }

    /// Starts the stages that waited for other tasks, once those are done.
    fn start_waiting(&self) {
        if self.state().waiting_for_tasks.is_empty() {
            return;
        }
        let waiting: Vec<String> = self.state().waiting_for_tasks.iter().cloned().collect();
        for id in waiting {
            // A map lookup of the task and its subtasks: no copy of every task. A failed read
            // counts as no task, as the old list read did.
            let blockers = self.options.tasks.blockers_of(&id).unwrap_or_default();
            let free = blockers.as_ref().is_none_or(|held| {
                let task = self.task(&id).ok();
                held.waiting_on.is_empty()
                    && task.is_some_and(|task| !self.waits_for_subtasks(&task, held))
            });
            if free {
                self.state().waiting_for_tasks.remove(&id);
                self.close_kept_shells(&id);
                if blockers.is_some() {
                    self.start_in_background(&id, &[TaskState::Ready, TaskState::Draft], None);
                }
            }
        }
    }

    /// Starts the stages of the task's step that are in one of `states`.
    pub fn start_lanes(
        &self,
        task_id: &str,
        states: &[TaskState],
        cause: Option<&TaskEvent>,
    ) -> StageResult<()> {
        let forward = cause.is_some_and(|cause| ENDS_STAGE.contains(&cause.kind.as_str()));
        // The skips ended the step: the message of that move starts the next one.
        if forward && !self.marked_lanes(task_id)?.is_empty() && self.skip_marked(task_id)? {
            return Ok(());
        }
        let task = self.task(task_id)?;
        let step = self.step_of(&task)?;
        if step.is_branch() {
            return self.enter_first_branch(&task, states);
        }
        for stage in step.stages() {
            if states.contains(&lane_state(&task, &step, &stage.id)) {
                self.start_stage(&task.id, stage, cause)?;
            }
        }
        Ok(())
    }

    /// The stages of the current step that the user marked to skip, and that are not done.
    fn marked_lanes(&self, task_id: &str) -> StageResult<Vec<Stage>> {
        let task = self.task(task_id)?;
        let marked = task.skip_stages.clone().unwrap_or_default();
        let step = self.step_of(&task)?;
        Ok(step
            .stages()
            .into_iter()
            .filter(|stage| {
                marked.contains(&stage.id) && lane_state(&task, &step, &stage.id) != TaskState::Done
            })
            .cloned()
            .collect())
    }

    /// Skips the marked stages of the current step. True when that ended the step.
    fn skip_marked(&self, task_id: &str) -> StageResult<bool> {
        let before = self.task(task_id)?;
        for stage in self.marked_lanes(task_id)? {
            let input = EventInput::new(
                "system",
                "stage.skipped",
                json!({ "stage": stage.id, "planned": true }),
            );
            self.apply_ending(task_id, input)?;
        }
        let after = self.task(task_id)?;
        Ok(after.stage != before.stage || after.state == TaskState::Done)
    }

    pub fn start_stage(
        &self,
        task_id: &str,
        stage: &Stage,
        cause: Option<&TaskEvent>,
    ) -> StageResult<()> {
        // Before the task is read, so a stage never starts on a workspace that is gone by now.
        if self.held_by_removal(task_id, cause) {
            return Ok(());
        }
        let starting = key(task_id, &stage.id);
        if !self.state().starting.insert(starting.clone()) {
            return Ok(());
        }
        let result = self.start_as_waited(task_id, stage, cause);
        self.state().starting.remove(&starting);
        self.queue_for_slot(task_id);
        result
    }

    pub(super) fn start_stage_once(
        &self,
        task_id: &str,
        stage: &Stage,
        cause: Option<&TaskEvent>,
    ) -> StageResult<()> {
        let task = self.task(task_id)?;
        match stage.kind {
            StageKind::Context => self.start_context(&task, stage),
            StageKind::Agent => {
                let prompt_for = self.prompt_of(&task, stage, cause);
                self.start_agent(&task, stage, prompt_for, cause)
            }
            StageKind::Testing => match &stage.command {
                None => {
                    let prompt_for = self.prompt_of(&task, stage, None);
                    self.start_agent(&task, stage, prompt_for, None)
                }
                Some(command) => self.start_command(&task, stage, command),
            },
            // Review, manual and release stages wait for a person or a merge.
            _ => Ok(()),
        }
    }

    /// The stage a hook from this terminal is about, and its state. None for a shell that no
    /// stage uses, where the user started an agent by hand. Part 4's hook service calls it.
    /// None also for a command stage: it is pinned to Terminal 1, but its command runs in a
    /// terminal of its own, so hooks of the task's agent there are not its hooks (T-0512).
    pub fn lane_for(
        &self,
        task: &Task,
        terminal: Option<&str>,
    ) -> StageResult<Option<(String, TaskState)>> {
        let steps = self.steps(task)?;
        let step = step_in(task, &steps)?;
        // No path is taken yet, so no stage of the branch runs in a terminal.
        if step.is_branch() {
            return Ok(None);
        }
        let pinned = self.pinned(&task.id);
        let stage = stage_of_terminal(&steps, &step, terminal.unwrap_or(MAIN_TERMINAL), &pinned)
            .filter(|stage| !runs_a_command(stage));
        Ok(stage.map(|stage| {
            let state = lane_state(task, &step, &stage.id);
            (stage.id, state)
        }))
    }

    /// The stage an agent in this terminal works on, and its own state, for the dashboard.
    pub fn lane_of_terminal(&self, task: &Task, terminal: &str) -> StageResult<TerminalLane> {
        let steps = self.steps(task)?;
        let pinned = self.pinned(&task.id);
        Ok(terminal_lane(&position_of(task), &steps, terminal, &pinned))
    }

    /// True once for the turn end that follows a report from this terminal. A shell that waits
    /// for this turn end to close closes now.
    pub fn take_report(&self, task_id: &str, terminal: &str) -> bool {
        let taken = self
            .state()
            .reported
            .remove(&key(task_id, terminal))
            .is_some();
        self.close_pending_shell(task_id, terminal);
        taken
    }

    /// The stage reported from this terminal whose turn end has not come yet. Its usage, up to
    /// that turn end, counts for that stage.
    pub fn report_of(&self, task_id: &str, terminal: &str) -> Option<String> {
        self.state().reported.get(&key(task_id, terminal)).cloned()
    }

    /// A task made with no agent: its stages that need one stay ready, and no agent starts in its
    /// shell until a person starts one.
    pub fn leave_to_person(&self, task_id: &str) -> StageResult<()> {
        Ok(self.options.tasks.set_without_agent(task_id, true)?)
    }
}

/// Finishes a `Work` when dropped.
struct WorkDone(Arc<Work>);

impl Drop for WorkDone {
    fn drop(&mut self) {
        self.0.finish();
    }
}

/// The error text of a failed piece of work, for a stage that fails.
pub fn error_text(error: &StageError) -> String {
    error.to_string()
}

/// A JSON string field of an event's payload.
pub fn payload_text<'a>(event: &'a TaskEvent, name: &str) -> Option<&'a str> {
    event.payload.get(name).and_then(Value::as_str)
}
