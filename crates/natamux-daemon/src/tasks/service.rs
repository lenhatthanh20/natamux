//! The task service (`task-service.ts`): every call runs under one lock, so it is whole, as a call
//! on Node's one thread is; its messages go out after the lock is let go. The file writes of a
//! hook's changes run after that lock, in each task's order (`with_later`).

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, Weak};

use natamux_proto::events::task_event::StoredEvent;
use natamux_proto::stages::schema::Step;
use natamux_proto::tasks::task::{PullRequestStatus, Task, TaskState};
use natamux_store::attachments::AttachmentFile;
use natamux_store::task_index::TaskIndex;
use natamux_store::task_sync::TaskSync;
use natamux_store::task_sync::reads::LastEvents;
use natamux_store::task_writes::Writes;
use natamux_store::watch::{WATCH_DELAY, watch_task_files};
use serde_json::Value;

use crate::shared::event_bus::{DaemonMessage, EventBus};
use crate::shared::jobs::{Clock, system_clock};
use crate::tasks::errors::{TaskError, TaskResult};
use crate::tasks::helpers::legacy_pipeline;
use crate::tasks::records::{ActivityOptions, WorkspaceChange, activity_due};
use crate::tasks::step_memo::{StepMemo, VersionOf};
use crate::tasks::store::{Applied, Blockers, Catalog, SettingsOf, Store};

pub struct TaskServiceOptions {
    pub data_dir: PathBuf,
    pub index: TaskIndex,
    pub bus: Arc<EventBus>,
    /// The time of new events, in milliseconds. Default: the system clock.
    pub now: Option<Clock>,
    /// The stages of a repository. Default: the legacy pipeline.
    pub settings_of: Option<SettingsOf>,
    /// In milliseconds, for the checks of the task files. Default: the system clock.
    pub clock: Option<Clock>,
}

#[derive(Clone)]
pub struct TaskService {
    store: Arc<Mutex<Store>>,
    bus: Arc<EventBus>,
    now: Clock,
    steps: Arc<StepMemo>,
}

impl TaskService {
    pub fn new(options: TaskServiceOptions) -> TaskService {
        let bus = options.bus;
        let changed = Arc::clone(&bus);
        let sync = TaskSync::new(
            &options.data_dir,
            options.index,
            options.clock.unwrap_or_else(system_clock),
            Box::new(move |task: &Task| {
                changed.enqueue(DaemonMessage::TaskChanged {
                    task: Arc::new(task.clone()),
                });
            }),
        );
        let now = options.now.unwrap_or_else(system_clock);
        let settings_of: SettingsOf = options
            .settings_of
            .unwrap_or_else(|| Arc::new(|_| legacy_pipeline()));
        let steps = Arc::new(StepMemo::new(Arc::clone(&settings_of)));
        let store = Store {
            sync,
            bus: Arc::clone(&bus),
            settings_of: Arc::clone(&settings_of),
            steps: Arc::clone(&steps),
            now: Arc::clone(&now),
        };
        TaskService {
            store: Arc::new(Mutex::new(store)),
            bus,
            now,
            steps,
        }
    }

    fn lock(&self) -> TaskResult<MutexGuard<'_, Store>> {
        self.store
            .lock()
            .map_err(|_| TaskError::Failed("The task store failed earlier".into()))
    }

    /// Runs `work` under the lock, then sends the messages it queued.
    pub fn with<T>(&self, work: impl FnOnce(&mut Store) -> TaskResult<T>) -> TaskResult<T> {
        self.run(false, work)
    }

    /// As `with`, but the disk work of the change runs after the lock is let go, so changes of
    /// other tasks need not wait for it. Only for calls whose store is their last step.
    fn with_later<T>(&self, work: impl FnOnce(&mut Store) -> TaskResult<T>) -> TaskResult<T> {
        self.run(true, work)
    }

    fn run<T>(
        &self,
        deferred: bool,
        work: impl FnOnce(&mut Store) -> TaskResult<T>,
    ) -> TaskResult<T> {
        let (result, writes) = {
            let mut store = self.lock()?;
            if deferred {
                store.sync.defer_writes();
            }
            let result = work(&mut store);
            (result, store.sync.take_writes())
        };
        let written = writes.map_or(Ok(()), |writes| self.finish(writes));
        self.bus.flush();
        let value = result?;
        written?;
        Ok(value)
    }

    /// Runs the writes left for later. A task whose write failed goes back to what is stored.
    fn finish(&self, writes: Writes) -> TaskResult<()> {
        let ran = writes.run();
        if !ran.failed.is_empty() {
            let mut store = self.lock()?;
            for task_id in &ran.failed {
                store.sync.restore(task_id);
            }
        }
        ran.result.map_err(TaskError::from)
    }

    /// The disk pass of the task folder, when one is due, with the lock let go: a hook that
    /// meets the scan no longer makes every other call wait for the stats. The call that finds a
    /// pass running, or none due, goes on at once. The reads that follow find the folder checked.
    fn scan_folder(&self) {
        let Ok(Some(job)) = self.with(|store| Ok(store.sync.folder_job())) else {
            return;
        };
        let found = job.run();
        let _ = self.with(|store| {
            store.sync.apply_folder(found);
            Ok(())
        });
        // After the apply: a pass that ends early must not let the next one start inside it.
        drop(job);
    }

    /// Loads every task into memory and watches the task files, until `close`.
    pub fn init(&self) -> TaskResult<()> {
        let data_dir = self.with(|store| {
            store.sync.init()?;
            Ok(store.data_dir())
        })?;
        let weak: Weak<Mutex<Store>> = Arc::downgrade(&self.store);
        let bus = Arc::clone(&self.bus);
        let watch = watch_task_files(&data_dir, WATCH_DELAY, move |ids: BTreeSet<String>| {
            let Some(store) = weak.upgrade() else {
                return;
            };
            if let Ok(mut store) = store.lock() {
                if store.sync.closed() {
                    return;
                }
                for id in ids {
                    store.sync.try_reload(&id);
                }
            }
            bus.flush();
        });
        self.with(|store| {
            store.sync.set_watch(watch);
            Ok(())
        })
    }

    /// Stops watching the task files.
    pub fn close(&self) {
        let _ = self.with(|store| {
            store.sync.close();
            Ok(())
        });
    }

    pub fn create_task(
        &self,
        raw: Option<&Value>,
        attachments: &[AttachmentFile],
        split_id: bool,
    ) -> TaskResult<Task> {
        self.with(|store| store.create_task(raw, attachments, split_id))
    }

    pub fn get_task(&self, task_id: &str) -> TaskResult<Task> {
        self.with(|store| store.get_task(task_id))
    }

    /// `get_task` as the pointer the store holds: no copy, for a caller that only reads it.
    pub fn get_shared(&self, task_id: &str) -> TaskResult<Arc<Task>> {
        self.with(|store| store.get_shared(task_id))
    }

    pub fn list_tasks(&self, state: Option<TaskState>) -> TaskResult<Vec<Task>> {
        self.scan_folder();
        self.with(|store| Ok(store.list_tasks(state)))
    }

    /// What `pick` takes from each task, in no order, with no copy of the tasks: for timers that
    /// look at all tasks and need only a few fields.
    pub fn scan<T>(&self, pick: impl FnMut(&Task) -> Option<T>) -> TaskResult<Vec<T>> {
        self.scan_folder();
        self.with(|store| {
            store.sync.check_folder();
            let tasks = store.sync.tasks.values().map(|task| &**task);
            Ok(tasks.filter_map(pick).collect())
        })
    }

    /// The task a hook is for, in one lock take: the one the header names, else the one whose
    /// workspace holds the working directory of the hook, through the store's map of workspace
    /// folders: no pass over every task. It looks in memory first and runs the folder pass only
    /// on a miss, so a task added by hand just before the hook is found by the second look. The
    /// task is the pointer the store holds.
    pub fn task_for_folder(
        &self,
        header: Option<&str>,
        cwd: Option<&str>,
    ) -> TaskResult<Option<Arc<Task>>> {
        let by_folder = |store: &Store| cwd.and_then(|cwd| store.id_in_folder_known(cwd));
        let first = self.with(|store| store.task_by(header, by_folder))?;
        if first.is_some() || cwd.is_none() {
            return Ok(first);
        }
        self.scan_folder();
        self.with(|store| store.task_by(header, by_folder))
    }

    pub fn has_task(&self, task_id: &str) -> TaskResult<bool> {
        self.with(|store| store.has_task(task_id))
    }

    /// The id of the task `list_tasks` lists first among those whose workspace `holds` accepts.
    pub fn id_in_workspace(&self, holds: impl Fn(&str) -> bool) -> TaskResult<Option<String>> {
        self.scan_folder();
        self.with(|store| Ok(store.id_in_workspace(holds)))
    }

    /// The id of the task whose workspace holds `cwd`, by the map of workspace folders.
    pub fn id_in_folder(&self, cwd: &str) -> TaskResult<Option<String>> {
        self.scan_folder();
        self.with(|store| Ok(store.id_in_folder(cwd)))
    }

    /// What holds the next agent of `task`, with no copy of the task list.
    pub fn blockers(&self, task: &Task) -> TaskResult<Blockers> {
        self.scan_folder();
        self.with(|store| {
            store.sync.check_folder();
            Ok(store.blockers(task))
        })
    }

    /// `blockers` of the task as stored; None when there is no such task.
    pub fn blockers_of(&self, task_id: &str) -> TaskResult<Option<Blockers>> {
        self.scan_folder();
        self.with(|store| {
            store.sync.check_folder();
            let task = store.sync.tasks.get(task_id).cloned();
            Ok(task.map(|task| store.blockers(&task)))
        })
    }

    pub fn subtasks_of(&self, task_id: &str) -> TaskResult<Vec<Task>> {
        self.scan_folder();
        self.with(|store| {
            store.sync.check_folder();
            Ok(store.subtasks(task_id))
        })
    }

    pub fn workspace_list(&self) -> TaskResult<Vec<crate::tasks::store::WorkspaceRef>> {
        self.scan_folder();
        self.with(|store| Ok(store.workspace_list()))
    }

    pub fn list_events(&self, task_id: &str) -> TaskResult<Vec<StoredEvent>> {
        self.with(|store| store.list_events(task_id))
    }

    /// The accepted `stage.started` events of a task, oldest first: they pin its terminals. A
    /// hook asks on every call, so the wait for the task's pending write and the read run after
    /// the lock, where the changes of the other tasks do not wait for them.
    pub fn stage_starts(&self, task_id: &str) -> TaskResult<Vec<StoredEvent>> {
        let read = self.with(|store| {
            if !store.has_task(task_id)? {
                return Err(TaskError::NotFound(task_id.into()));
            }
            Ok(store.sync.stage_starts_later(task_id))
        })?;
        read.read().map_err(TaskError::Failed)
    }

    /// The end of a task's events, as a read to run after the lock, as `stage_starts` does: for
    /// a reader that walks the log back from its end and seldom needs all of it.
    pub fn last_events(&self, task_id: &str) -> TaskResult<LastEvents> {
        self.with(|store| {
            if !store.has_task(task_id)? {
                return Err(TaskError::NotFound(task_id.into()));
            }
            Ok(store.sync.last_events_later(task_id))
        })
    }

    pub fn update_task(&self, task_id: &str, raw: Option<&Value>) -> TaskResult<Task> {
        self.with(|store| store.update_task(task_id, raw))
    }

    pub fn delete_task(&self, task_id: &str) -> TaskResult<Vec<Task>> {
        self.with(|store| store.delete_task(task_id))
    }

    pub fn apply_event(&self, task_id: &str, raw: Option<&Value>) -> TaskResult<Applied> {
        self.with_later(|store| store.apply_event(task_id, raw))
    }

    /// The version of the stages of a repository, read with no lock, for `apply_event_in`.
    pub fn catalog(&self, repo: Option<&str>) -> Catalog {
        (repo.map(str::to_string), self.steps.version(repo))
    }

    /// Lets the kept steps work: `version_of` gives a new value when a project's stages change.
    pub fn set_version_of(&self, version_of: VersionOf) {
        self.steps.set_version_of(version_of);
    }

    /// `apply_event` for a caller that holds a copy of the task, such as a hook: `catalog`, the
    /// stages of its repository, is read before the lock that the other tasks' changes wait for.
    pub fn apply_event_in(
        &self,
        task_id: &str,
        catalog: &Catalog,
        raw: Option<&Value>,
    ) -> TaskResult<Arc<Task>> {
        let applied = self.with_later(|store| store.apply_shared(task_id, raw, Some(catalog)))?;
        Ok(applied.0)
    }

    /// Needs no lock: the steps come from this copy of the task and its repository's settings.
    pub fn steps_of(&self, task: &Task) -> TaskResult<Arc<Vec<Step>>> {
        let version = self.steps.version(task.repo.as_deref());
        Ok(self.steps.steps(task, version.as_deref()))
    }

    /// Whether the task is done or cancelled, with no copy of it. None when there is no task.
    pub fn is_finished(&self, task_id: &str) -> TaskResult<Option<bool>> {
        self.with(|store| {
            store.sync.check_file(task_id);
            if let Some(task) = store.sync.tasks.get(task_id) {
                return Ok(Some(task.state.is_finished()));
            }
            let found = store.find_task(task_id)?;
            Ok(found.map(|task| task.state.is_finished()))
        })
    }

    pub fn record_workspace(&self, task_id: &str, change: WorkspaceChange) -> TaskResult<Task> {
        self.with(|store| store.record_workspace(task_id, change))
    }

    pub fn record_main_checkout(
        &self,
        task_id: &str,
        workspace: String,
        branch: Option<String>,
    ) -> TaskResult<Task> {
        self.with(|store| store.record_main_checkout(task_id, workspace, branch))
    }

    pub fn record_workspace_failure(&self, task_id: &str, message: &str) -> TaskResult<Task> {
        self.with(|store| store.record_workspace_failure(task_id, message))
    }

    pub fn record_branch(
        &self,
        task_id: &str,
        from: Option<String>,
        to: String,
    ) -> TaskResult<Task> {
        self.with(|store| store.record_branch(task_id, from, to))
    }

    pub fn stop_agents(&self, task_id: &str) -> TaskResult<Task> {
        self.with(|store| store.stop_agents(task_id))
    }

    pub fn record_git(&self, task_id: &str, kind: &str, payload: Value) -> TaskResult<Task> {
        self.with(|store| store.record_git(task_id, kind, payload))
    }

    pub fn record_review_comment(&self, task_id: &str, text: &str) -> TaskResult<Task> {
        self.with(|store| store.record_review_comment(task_id, text))
    }

    pub fn record_review_comments(&self, task_id: &str, ids: &[String]) -> TaskResult<Task> {
        self.with(|store| store.record_review_comments(task_id, ids))
    }

    pub fn record_agent_launch(
        &self,
        task_id: &str,
        agent: &str,
        program: Option<&str>,
        stage: Option<&str>,
        restored_in: Option<&str>,
        launch: (&str, Option<&str>),
    ) -> TaskResult<Task> {
        self.with(|store| {
            store.record_agent_launch(task_id, agent, program, stage, restored_in, launch)
        })
    }

    pub fn record_pull_request_status(
        &self,
        task_id: &str,
        status: PullRequestStatus,
    ) -> TaskResult<Task> {
        self.with(|store| store.record_pull_request_status(task_id, status))
    }

    pub fn link_issue(&self, task_id: &str, raw: &Value, source: &str) -> TaskResult<Task> {
        self.with(|store| store.link_issue(task_id, raw, source))
    }

    pub fn record_summary(
        &self,
        task_id: &str,
        summary: &str,
        stage: &str,
        cut: bool,
        source: &str,
    ) -> TaskResult<Task> {
        self.with(|store| store.record_summary(task_id, summary, stage, cut, source))
    }

    pub fn set_workflow(&self, task_id: &str, stage_id: &str, on: bool) -> TaskResult<Task> {
        self.with(|store| store.set_workflow(task_id, stage_id, on))
    }

    pub fn set_ci(&self, task_id: &str, stage_id: &str, on: bool) -> TaskResult<Task> {
        self.with(|store| store.set_ci(task_id, stage_id, on))
    }

    pub fn set_skip(&self, task_id: &str, stage_id: &str, on: bool) -> TaskResult<Task> {
        self.with(|store| store.set_skip(task_id, stage_id, on))
    }

    pub fn set_without_agent(&self, task_id: &str, on: bool) -> TaskResult<()> {
        self.with(|store| store.set_without_agent(task_id, on))
    }

    pub fn record_event(
        &self,
        task_id: &str,
        kind: &str,
        payload: Value,
        source: &str,
    ) -> TaskResult<Task> {
        self.with(|store| store.record_event(task_id, kind, payload, source))
    }

    pub fn record_note(
        &self,
        task_id: &str,
        kind: &str,
        payload: Value,
        source: &str,
    ) -> TaskResult<Task> {
        self.with(|store| store.record_note(task_id, kind, payload, source))
    }

    pub fn record_activity(&self, task_id: &str, options: ActivityOptions) -> TaskResult<bool> {
        self.with_later(|store| store.record_activity(task_id, options))
    }

    /// Whether `record_activity` would change `task` now, judged on this copy of it, with no
    /// lock: the common, throttled sign of life then costs no lock take at all.
    pub fn activity_due(&self, task: &Task, options: &ActivityOptions) -> bool {
        activity_due(task, (self.now)(), options)
    }

    /// The data folder of the tasks.
    pub fn data_dir(&self) -> TaskResult<PathBuf> {
        self.with(|store| Ok(store.data_dir()))
    }
}

/// A done or cancelled task needs its shells no more. Neither does a task that is gone.
pub fn is_task_ended(tasks: &TaskService, task_id: &str) -> bool {
    tasks
        .is_finished(task_id)
        .map_or(true, |finished| finished.unwrap_or(true))
}
