//! The writers that log one kind of change of a task, for the other services and the routes
//! (`task-records.ts`).

use std::sync::Arc;

use natamux_core::events::apply::apply_task_event;
use natamux_core::js::parse_iso_millis;
use natamux_core::tasks::task::issue_link;
use natamux_core::zod::{Issues, ZodError};
use natamux_proto::events::task_event::TaskEvent;
use natamux_proto::tasks::open_question::follow_question;
use natamux_proto::tasks::slot_wait::follow_slot_wait;
use natamux_proto::tasks::task::{IssueLink, PullRequestStatus, Task, TaskState};
use serde_json::{Value, json};

use crate::shared::event_bus::DaemonMessage;
use crate::tasks::errors::{TaskError, TaskResult};
use crate::tasks::helpers::{
    ACTIVITY_FILE_INTERVAL_MS, ACTIVITY_INTERVAL_MS, move_task, position_of,
};
use crate::tasks::store::{Applied, Store, event_at, logged};

/// Where the task's working copy lives now; None for both after a removal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceChange {
    pub workspace: Option<String>,
    pub branch: Option<String>,
}

/// How often a sign of life is written, and whether it ends a wait for background work.
#[derive(Clone, Copy, Debug)]
pub struct ActivityOptions {
    pub min_interval_ms: i64,
    pub ends_wait: bool,
}

/// Whether a sign of life changes the task at `now_ms`: it runs, and its last update is old
/// enough, or the sign ends a wait for background work.
pub fn activity_due(task: &Task, now_ms: i64, options: &ActivityOptions) -> bool {
    if task.state != TaskState::Running {
        return false;
    }
    let ends_wait_now = options.ends_wait && task.background_since.is_some();
    let updated = parse_iso_millis(&task.updated_at).unwrap_or(0);
    ends_wait_now || now_ms - updated >= options.min_interval_ms
}

impl Default for ActivityOptions {
    fn default() -> ActivityOptions {
        ActivityOptions {
            min_interval_ms: ACTIVITY_INTERVAL_MS,
            ends_wait: true,
        }
    }
}

/// The events a new status of a pull request logs: only what changed.
fn pull_request_event_types(
    before: Option<&PullRequestStatus>,
    status: &PullRequestStatus,
) -> Vec<&'static str> {
    let checks_changed = before.is_none_or(|before| before.checks != status.checks);
    let state_changed = before.is_none_or(|before| before.state != status.state);
    let mut types = Vec::new();
    if checks_changed && status.checks == "passing" {
        types.push("ci.passed");
    }
    if checks_changed && status.checks == "failing" {
        types.push("ci.failed");
    }
    if state_changed && status.state == "merged" {
        types.push("pr.merged");
    }
    if state_changed && status.state == "closed" {
        types.push("pr.closed");
    }
    types
}

impl Store {
    /// Stores the task with one accepted event and tells the dashboards.
    fn record(&mut self, updated: Task, event: TaskEvent) -> TaskResult<Task> {
        let updated = Arc::new(updated);
        self.sync
            .store(Arc::clone(&updated), &[logged(event.clone(), true)], true)?;
        self.publish(DaemonMessage::TaskUpdated {
            task: Arc::clone(&updated),
            event,
            accepted: true,
            moved: None,
        });
        Ok(Arc::unwrap_or_clone(updated))
    }

    /// Records where the task's working copy lives. Called by the workspace service.
    pub fn record_workspace(&mut self, task_id: &str, change: WorkspaceChange) -> TaskResult<Task> {
        let task = self.get_task(task_id)?;
        let kind = if change.workspace.is_none() {
            "workspace.removed"
        } else {
            "workspace.created"
        };
        let workspace = change.workspace.clone().or_else(|| task.workspace.clone());
        let event = self.event(
            task_id,
            "system",
            kind,
            json!({ "workspace": workspace, "branch": change.branch }),
        );
        let updated = Task {
            workspace: change.workspace,
            branch: change.branch,
            updated_at: event.at.clone(),
            ..task
        };
        self.record(updated, event)
    }

    /// Records that the task works in the project folder itself, on `branch`.
    pub fn record_main_checkout(
        &mut self,
        task_id: &str,
        workspace: String,
        branch: Option<String>,
    ) -> TaskResult<Task> {
        let task = self.get_task(task_id)?;
        let event = self.event(
            task_id,
            "system",
            "workspace.created",
            json!({ "workspace": workspace, "branch": branch, "mainCheckout": true }),
        );
        let updated = Task {
            workspace: Some(workspace),
            branch,
            main_checkout: Some(true),
            updated_at: event.at.clone(),
            ..task
        };
        self.record(updated, event)
    }

    /// Writes down why a workspace that was made after its request answered could not be made.
    pub fn record_workspace_failure(&mut self, task_id: &str, message: &str) -> TaskResult<Task> {
        let task = self.get_task(task_id)?;
        let event = self.event(
            task_id,
            "system",
            "workspace.failed",
            json!({ "message": message }),
        );
        let updated = Task {
            updated_at: event.at.clone(),
            ..task
        };
        self.record(updated, event)
    }

    /// Records the branch the agent switched the task's worktree to. Called by the workspace
    /// service.
    pub fn record_branch(
        &mut self,
        task_id: &str,
        from: Option<String>,
        to: String,
    ) -> TaskResult<Task> {
        let task = self.get_task(task_id)?;
        // Two callers may see the same switch; the second one logs nothing.
        if task.branch.as_deref() == Some(to.as_str()) {
            return Ok(task);
        }
        let event = self.event(
            task_id,
            "system",
            "workspace.branch-changed",
            json!({ "from": from, "to": to }),
        );
        let updated = Task {
            branch: Some(to),
            updated_at: event.at.clone(),
            ..task
        };
        self.record(updated, event)
    }

    /// Natamux ended the agents of the task. A stage whose agent ran or waited for you would stay
    /// so with no agent, and would show up in Needs you later.
    pub fn stop_agents(&mut self, task_id: &str) -> TaskResult<Task> {
        let task = self.get_task(task_id)?;
        let position = position_of(&task);
        let lanes = if position.lanes.is_empty() {
            vec![(task.stage.clone(), task.state)]
        } else {
            position.lanes
        };
        for (stage, state) in lanes {
            if state.has_live_agent() {
                let input = json!({ "source": "system", "type": "agent.stopped", "payload": { "stage": stage } });
                self.apply_event(task_id, Some(&input))?;
            }
        }
        self.get_task(task_id)
    }

    /// Writes down a commit, a push or a new pull request. A pull request also sets `pr`.
    pub fn record_git(&mut self, task_id: &str, kind: &str, payload: Value) -> TaskResult<Task> {
        let task = self.get_task(task_id)?;
        let url = payload
            .get("url")
            .and_then(Value::as_str)
            .filter(|url| !url.is_empty())
            .map(str::to_string);
        let event = self.event(task_id, "git", kind, payload);
        let pr = match (kind, url) {
            ("pr.opened", Some(url)) => Some(url),
            _ => task.pr.clone(),
        };
        let updated = Task {
            pr,
            updated_at: event.at.clone(),
            ..task
        };
        self.record(updated, event)
    }

    /// Writes down a review comment that was sent to the agent of the task.
    pub fn record_review_comment(&mut self, task_id: &str, text: &str) -> TaskResult<Task> {
        let task = self.get_task(task_id)?;
        let event = self.event(
            task_id,
            "human",
            "review.commented",
            json!({ "text": text }),
        );
        let updated = Task {
            updated_at: event.at.clone(),
            ..task
        };
        self.record(updated, event)
    }

    /// Writes down that a batch of review comments was sent to the agent of the task.
    pub fn record_review_comments(&mut self, task_id: &str, ids: &[String]) -> TaskResult<Task> {
        let task = self.get_task(task_id)?;
        let event = self.event(
            task_id,
            "human",
            "review.commented",
            json!({ "comments": ids }),
        );
        let updated = Task {
            updated_at: event.at.clone(),
            ..task
        };
        self.record(updated, event)
    }

    /// Writes down that an agent was started in the task's terminal, and names it on the task. The
    /// agent of a stage that starts its own, or one restored in its shell, is not the task's.
    pub fn record_agent_launch(
        &mut self,
        task_id: &str,
        agent: &str,
        program: Option<&str>,
        stage: Option<&str>,
        restored_in: Option<&str>,
        (terminal, session): (&str, Option<&str>),
    ) -> TaskResult<Task> {
        let task = self.get_task(task_id)?;
        let mut payload = json!({ "agent": agent, "terminal": terminal });
        if let Some(map) = payload.as_object_mut() {
            if let Some(session) = session {
                map.insert("resumeSessionId".into(), json!(session));
            }
            if let Some(program) = program {
                map.insert("program".into(), json!(program));
            }
            if let Some(stage) = stage {
                map.insert("stage".into(), json!(stage));
            }
            if let Some(terminal) = restored_in {
                map.insert("terminal".into(), json!(terminal));
                map.insert("restored".into(), json!(true));
            }
        }
        let event = self.event(task_id, "human", "agent.launched", payload);
        let own = stage.is_none() && restored_in.is_none();
        // The model was picked for the agent before: another one may not know it.
        let other = own && task.agent.as_deref().is_some_and(|before| before != agent);
        let updated = Task {
            agent: if own {
                Some(agent.into())
            } else {
                task.agent.clone()
            },
            model: task.model.clone().filter(|_| !other),
            updated_at: event.at.clone(),
            ..task
        };
        self.record(updated, event)
    }

    /// Keeps what GitHub says about the task's pull request. Logs only what changed; a merge
    /// finishes a task in review.
    pub fn record_pull_request_status(
        &mut self,
        task_id: &str,
        mut status: PullRequestStatus,
    ) -> TaskResult<Task> {
        let task = self.get_task(task_id)?;
        let before = task.pr_status.clone();
        // GitHub works the merge out again after each change of the base, with no answer
        // meanwhile. The last answer for the same commit stays, so a conflict does not blink.
        if let Some(before) = &before
            && status.mergeable.is_none()
            && status.head.is_some()
            && status.head == before.head
        {
            status.mergeable.clone_from(&before.mergeable);
        }
        if before.as_ref().is_some_and(|before| *before == status) {
            return Ok(task);
        }
        let at = self.timestamp();
        let steps = self.steps_of(&task);
        let mut moving = task.clone();
        let mut logged_events = Vec::new();
        for kind in pull_request_event_types(before.as_ref(), &status) {
            let event = event_at(&task.id, "git", kind, json!({ "url": task.pr }), at.clone());
            let applied = apply_task_event(&position_of(&moving), &event, &steps);
            moving = move_task(&moving, &applied.position, applied.moved, &at);
            logged_events.push(logged(event, applied.accepted));
        }
        let updated = Arc::new(Task {
            pr_status: Some(status),
            updated_at: at,
            ..moving
        });
        self.sync
            .store(Arc::clone(&updated), &logged_events, true)?;
        for entry in &logged_events {
            self.publish(DaemonMessage::TaskUpdated {
                task: Arc::clone(&updated),
                event: entry.event.clone(),
                accepted: entry.accepted,
                moved: Some(updated.stage != task.stage),
            });
        }
        if logged_events.is_empty() {
            self.publish(DaemonMessage::TaskChanged {
                task: Arc::clone(&updated),
            });
        }
        Ok(Arc::unwrap_or_clone(updated))
    }

    /// Links the task to the item that tracks it elsewhere: a GitHub issue, a Jira ticket.
    pub fn link_issue(&mut self, task_id: &str, raw: &Value, source: &str) -> TaskResult<Task> {
        let task = self.get_task(task_id)?;
        let mut issues = Issues::default();
        let link = issue_link(raw, &[], &mut issues);
        let link = issues.into_result(link)?;
        let issue: IssueLink = serde_json::from_value(link.clone()).map_err(|error| {
            TaskError::Invalid(ZodError(vec![natamux_core::zod::Issue::custom(
                &[],
                &error.to_string(),
            )]))
        })?;
        let event = self.event(task_id, source, "issue.linked", link);
        let updated = Task {
            issue: Some(issue),
            updated_at: event.at.clone(),
            ..task
        };
        self.record(updated, event)
    }

    /// Records the agent's summary of a stage; a later one replaces it. Changes no state.
    pub fn record_summary(
        &mut self,
        task_id: &str,
        summary: &str,
        stage: &str,
        cut: bool,
        source: &str,
    ) -> TaskResult<Task> {
        let task = self.get_task(task_id)?;
        let payload = json!({ "summary": summary, "stage": stage, "cut": cut });
        let event = self.event(task_id, source, "task.summarized", payload);
        let updated = Task {
            summary: Some(summary.to_string()),
            updated_at: event.at.clone(),
            ..task
        };
        self.record(updated, event)
    }

    /// Marks a task as left to a person, or not. Only the stage runner reads it, so no event.
    pub fn set_without_agent(&mut self, task_id: &str, on: bool) -> TaskResult<()> {
        let task = self.get_task(task_id)?;
        if (task.without_agent == Some(true)) != on {
            let without_agent = if on { Some(true) } else { None };
            self.sync.store(
                Task {
                    without_agent,
                    ..task
                },
                &[],
                true,
            )?;
        }
        Ok(())
    }

    /// Writes down an event that changes no state, such as fetched context.
    pub fn record_event(
        &mut self,
        task_id: &str,
        kind: &str,
        payload: Value,
        source: &str,
    ) -> TaskResult<Task> {
        let mut task = self.get_task(task_id)?;
        let event = self.event(task_id, source, kind, payload);
        follow_question(&mut task.questions, kind, &event.payload, &event.at);
        follow_slot_wait(&mut task.slot_stages, kind, &event.payload);
        let updated = Task {
            updated_at: event.at.clone(),
            ..task
        };
        self.record(updated, event)
    }

    /// `record_event` that keeps `updated_at`: a line in the log, not a change of the task.
    pub fn record_note(
        &mut self,
        task_id: &str,
        kind: &str,
        payload: Value,
        source: &str,
    ) -> TaskResult<Task> {
        let task = self.get_task(task_id)?;
        let event = self.event(task_id, source, kind, payload);
        self.record(task, event)
    }

    /// Moves the time of the last update of a running task to its agent's last sign of life, at
    /// most once per `min_interval_ms`; the first sign of life ends a wait for background work at
    /// once. No line in the log. Returns whether it changed anything.
    pub fn record_activity(&mut self, task_id: &str, options: ActivityOptions) -> TaskResult<bool> {
        self.sync.check_file(task_id);
        // Read in place: most calls change nothing and need no copy of the task.
        if !self.sync.tasks.contains_key(task_id) {
            // Loads a task that is only on disk, or fails with NotFound.
            self.get_task(task_id)?;
        }
        let Some(task) = self.sync.tasks.get(task_id) else {
            return Err(TaskError::NotFound(task_id.into()));
        };
        let at = self.timestamp();
        let millis = |text: &str| parse_iso_millis(text).unwrap_or(0);
        if !activity_due(task, millis(&at), &options) {
            return Ok(false);
        }
        let background_since = if options.ends_wait {
            None
        } else {
            task.background_since.clone()
        };
        // When only the time moves, the file can wait: the next real change writes it anyway.
        let written_at = self.sync.written_at.get(task_id);
        let write_file = background_since != task.background_since
            || written_at
                .is_none_or(|written| millis(&at) - millis(written) >= ACTIVITY_FILE_INTERVAL_MS);
        let updated = Arc::new(Task {
            background_since,
            updated_at: at,
            ..Task::clone(task)
        });
        self.sync.store(Arc::clone(&updated), &[], write_file)?;
        self.publish(DaemonMessage::TaskChanged { task: updated });
        Ok(true)
    }

    /// `apply_event` for the stage engine and routes that build their own input.
    pub fn apply(&mut self, task_id: &str, input: &Value) -> TaskResult<Applied> {
        self.apply_event(task_id, Some(input))
    }
}

#[path = "records_stages.rs"]
mod stages;
