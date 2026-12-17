//! The dashboard's writes: each makes the daemon call of the React screen, merges the task the
//! daemon answers with, and toasts the result (`useTaskMutations`). A write the dialog waits for
//! gives its error back instead of a toast, so the dialog shows it.

use natamux_client::{Answer, ClientError, SendEventAnswer};
use natamux_proto::agents::start::StartAgentInput;
use natamux_proto::events::task_event::TaskEventInput;
use natamux_proto::projects::repo::Repo;
use natamux_proto::tasks::task::{NewTaskInput, Task, TemplateTaskInput};
use natamux_proto::workspaces::workspace::{NewWorkspaceInput, RemoveWorkspaceAnswer};
use ui::prelude::*;

use super::Dashboard;
use crate::app::dashboard_data::{BulkRun, Part};
use crate::app::source::{delete_all, reason, remove_all};
use crate::components::toast_rules::ToastTone;
use crate::components::toasts::{ToastAction, push_toast};
use crate::projects::repo_trust_dialog::rules::repo_name;
use crate::projects::repo_trust_dialog::{config_refused, review_task};
use crate::sidebar::project_moves::after_failed_order;
use crate::sidebar::workspace_groups::DEFAULT_REPO_ID;
use crate::tasks::delete_finished::{DeleteJob, DeleteOutcome, delete_summary, delete_toast};
use crate::tasks::task_rules::actions_for;
use crate::workspaces::finished_rules::removed_text;
use crate::workspaces::new_workspace_rules::made_toast;
use crate::workspaces::remove_finished_rules::{SummaryTone, remove_summary};

/// What a write gives back to the view that asked for it.
pub type Written<T> = gpui::Task<Result<T, ClientError>>;

impl Dashboard {
    /// Runs one daemon call. `done` takes the answer; an error is toasted unless `quiet`.
    pub(super) fn write<T: 'static>(
        &mut self,
        answer: Answer<T>,
        quiet: bool,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self, &T, &mut Context<Self>) + 'static,
    ) -> Written<T> {
        cx.spawn(async move |this, cx| {
            let result = answer.await;
            this.update(cx, |this, cx| {
                match &result {
                    Ok(value) => done(this, value, cx),
                    Err(error) if !quiet => this.toast(&reason(error), ToastTone::Error, None, cx),
                    Err(_) => {}
                }
                this.touch_view(cx);
            })
            .ok();
            result
        })
    }

    pub(super) fn no_daemon<T: 'static>() -> Written<T> {
        gpui::Task::ready(Err(ClientError::BadAnswer("the app has no daemon".into())))
    }

    pub(super) fn take_task(&mut self, task: &Task) {
        self.data.merge_task(task.clone());
    }

    /// Add a task (`n`) and Add subtask: a task, or one from a template when `template` is set.
    pub fn create_task(
        &mut self,
        input: NewTaskInput,
        template: Option<String>,
        cx: &mut Context<Self>,
    ) -> Written<Task> {
        let Some(source) = self.source.clone() else {
            return Self::no_daemon();
        };
        let answer = match template {
            Some(template) if input.parent_id.is_none() => source.create_from_template(
                &template,
                TemplateTaskInput {
                    title: input.title,
                    repo: input.repo,
                    labels: input.labels,
                },
            ),
            _ => source.create_task(input),
        };
        self.write(answer, false, cx, |this, task, cx| {
            this.take_task(task);
            this.select(Some(task.id.clone()), cx);
        })
    }

    /// The Start a task dialog. The workspace is made after the answer; a toast says when.
    pub fn new_workspace(
        &mut self,
        input: NewWorkspaceInput,
        cx: &mut Context<Self>,
    ) -> Written<Task> {
        let Some(source) = self.source.clone() else {
            return Self::no_daemon();
        };
        let base = input.repo.clone().zip(input.base.clone());
        let worktree = input.worktree;
        self.write(
            source.new_workspace(input),
            true,
            cx,
            move |this, task, cx| {
                this.take_task(task);
                this.select(Some(task.id.clone()), cx);
                if let Some((repo, base)) = &base {
                    this.view.remember_base(repo, base);
                    this.save_view(cx);
                }
                this.toast(&made_toast(&task.id, worktree), ToastTone::Info, None, cx);
                match this.data.announce(&task.id) {
                    Some(notice) => this.toast(&notice.text, notice.tone, None, cx),
                    None if worktree != Some(false) && task.workspace.is_none() => {
                        this.data.expect_preparing(&task.id);
                    }
                    None => {}
                }
            },
        )
    }

    /// A state action of a row menu or a key, such as `review.approved`.
    pub fn send_event(
        &mut self,
        task_id: &str,
        kind: &str,
        cx: &mut Context<Self>,
    ) -> Written<SendEventAnswer> {
        let Some(source) = self.source.clone() else {
            return Self::no_daemon();
        };
        let answer = source.send_event(task_id, TaskEventInput::human(kind));
        self.write(answer, false, cx, |this, answer, cx| {
            this.take_task(&answer.task);
            if !answer.accepted {
                let text = format!(
                    "The daemon did not accept that change. {} stays {}.",
                    answer.task.id,
                    answer.task.state.name()
                );
                this.toast(&text, ToastTone::Error, None, cx);
            }
        })
    }

    /// A state action key (a, r and the others) on the selected task, when its state offers it
    /// without asking. It works from the list, the tree and an open task.
    pub fn task_action(&mut self, event: &'static str, cx: &mut Context<Self>) {
        let Some(task) = self.selected.as_deref().and_then(|id| self.data.task(id)) else {
            return;
        };
        let offered = actions_for(task.state)
            .iter()
            .any(|action| action.event_type == event && !action.confirm);
        if offered {
            let id = task.id.clone();
            self.send_event(&id, event, cx).detach();
        }
    }

    pub fn rename_task(
        &mut self,
        task_id: &str,
        title: &str,
        cx: &mut Context<Self>,
    ) -> Written<Task> {
        let Some(source) = self.source.clone() else {
            return Self::no_daemon();
        };
        self.write(
            source.rename_task(task_id, title),
            false,
            cx,
            |this, task, _| this.take_task(task),
        )
    }

    /// The task leaves the views at once; the daemon deletes it in the background, after the
    /// deletes queued before it.
    pub fn delete_task(&mut self, task_id: &str, force: bool, cx: &mut Context<Self>) {
        let force = if force {
            vec![task_id.to_owned()]
        } else {
            Vec::new()
        };
        self.queue_delete(vec![task_id.to_owned()], force, false, cx);
    }

    /// Delete all done or cancelled: the tasks leave the views at once, then one summary toast.
    /// `force`: the tasks deleted with their files that are not committed.
    pub fn delete_tasks(&mut self, ids: Vec<String>, force: Vec<String>, cx: &mut Context<Self>) {
        self.queue_delete(ids, force, true, cx);
    }

    fn queue_delete(
        &mut self,
        ids: Vec<String>,
        force: Vec<String>,
        batch: bool,
        cx: &mut Context<Self>,
    ) {
        if self.source.is_none() {
            return;
        }
        for id in self.deletes.push(ids, force, batch) {
            self.data.hide_task(&id);
            self.leave(&id, cx);
        }
        self.touch_view(cx);
        self.run_next_delete(cx);
    }

    fn run_next_delete(&mut self, cx: &mut Context<Self>) {
        let Some(source) = self.source.clone() else {
            return;
        };
        let Some(job) = self.deletes.start_next() else {
            return;
        };
        let (ids, force) = (job.ids.clone(), job.force.clone());
        let outcomes = cx
            .background_executor()
            .spawn(async move { delete_all(&source, &ids, &force) });
        cx.spawn(async move |this, cx| {
            let (outcomes, related) = outcomes.await;
            this.update(cx, |this, cx| {
                this.deletes.finish();
                this.end_delete(&job, &outcomes, &related, cx);
                this.touch_view(cx);
                this.run_next_delete(cx);
            })
            .ok();
        })
        .detach();
    }

    fn end_delete(
        &mut self,
        job: &DeleteJob,
        outcomes: &[DeleteOutcome],
        related: &[Task],
        cx: &mut Context<Self>,
    ) {
        for outcome in outcomes {
            match outcome {
                DeleteOutcome::Deleted { id } => self.forget(id, cx),
                DeleteOutcome::Failed { id, .. } => self.data.restore_task(id),
            }
        }
        for task in related {
            self.take_task(task);
        }
        if job.batch {
            let summary = delete_summary(outcomes);
            self.toast(&summary.text, summary.tone, summary.detail, cx);
        } else {
            for outcome in outcomes {
                let (text, tone) = delete_toast(outcome);
                self.toast(&text, tone, None, cx);
            }
        }
    }

    /// A task that goes leaves the selection and main.
    fn leave(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.selected.as_deref() == Some(id) {
            self.selected = None;
        }
        if self.open_task.as_deref() == Some(id) {
            self.back(cx);
        }
    }

    /// `forgetTask`: a deleted task leaves the selection, main, the pinned list and the file list.
    pub(crate) fn forget(&mut self, id: &str, cx: &mut Context<Self>) {
        self.data.forget_task(id);
        self.files.forget_file_list(id);
        self.leave(id, cx);
        if self.view.pinned.iter().any(|pinned| pinned == id) {
            self.toggle_pin(id, cx);
        }
    }

    /// The Remove workspace dialog waits for this and shows its error.
    pub fn remove_workspace(
        &mut self,
        task_id: &str,
        delete_branch: bool,
        force: bool,
        cx: &mut Context<Self>,
    ) -> Written<RemoveWorkspaceAnswer> {
        let Some(source) = self.source.clone() else {
            return Self::no_daemon();
        };
        let branch = self.data.task(task_id).and_then(|task| task.branch.clone());
        let answer = source.remove_workspace(task_id, delete_branch, force);
        self.write(answer, true, cx, move |this, answer, cx| {
            this.take_task(&answer.task);
            let text = removed_text(&answer.task.id, branch.as_deref(), answer.branch_deleted);
            this.toast(&text, ToastTone::Info, None, cx);
        })
    }

    pub fn remove_repo(&mut self, repo_id: &str, cx: &mut Context<Self>) -> Written<()> {
        let Some(source) = self.source.clone() else {
            return Self::no_daemon();
        };
        let name = self
            .data
            .repos
            .iter()
            .find(|repo| repo.id == repo_id)
            .map_or_else(|| repo_id.to_owned(), |repo| repo.name.clone());
        let repo_id = repo_id.to_owned();
        self.write(
            source.remove_repo(&repo_id),
            false,
            cx,
            move |this, _, cx| {
                this.data.repos.retain(|repo| repo.id != repo_id);
                this.data.gens.bump(Part::Repos);
                this.toast(&format!("Removed {name}."), ToastTone::Info, None, cx);
            },
        )
    }

    /// A new name for a project. The error toasts; the dialog that asked stays open.
    pub fn rename_repo(
        &mut self,
        repo_id: &str,
        name: &str,
        cx: &mut Context<Self>,
    ) -> Written<Repo> {
        let Some(source) = self.source.clone() else {
            return Self::no_daemon();
        };
        let answer = source.rename_repo(repo_id, name);
        self.write(answer, false, cx, |this, renamed, cx| {
            let repos = this.data.repos.iter_mut();
            for repo in repos.filter(|repo| repo.id == renamed.id) {
                repo.name = renamed.name.clone();
            }
            this.data.gens.bump(Part::Repos);
            let said = format!("Renamed to {}.", renamed.name);
            this.toast(&said, ToastTone::Info, None, cx);
        })
    }

    /// Shows the projects in the order of `ids` at once, then saves it. A failed save puts the
    /// old order back, unless the daemon sent a list meanwhile; the toast says why.
    pub fn reorder_repos(&mut self, ids: Vec<String>, cx: &mut Context<Self>) -> Written<()> {
        let Some(source) = self.source.clone() else {
            return Self::no_daemon();
        };
        let before = self.data.repos.clone();
        let place = |id: &str| ids.iter().position(|each| each == id).unwrap_or(usize::MAX);
        self.data.repos.sort_by_key(|repo| place(repo.id.as_str()));
        let shown: Vec<String> = self.data.repos.iter().map(|repo| repo.id.clone()).collect();
        self.data.gens.bump(Part::Repos);
        cx.notify();
        let saved = self.write(source.reorder_repos(&ids), false, cx, |_, _, _| {});
        cx.spawn(async move |this, cx| {
            let result = saved.await;
            if result.is_err() {
                this.update(cx, |this, cx| {
                    let now = std::mem::take(&mut this.data.repos);
                    this.data.repos = after_failed_order(now, before, &shown);
                    this.data.gens.bump(Part::Repos);
                    cx.notify();
                })
                .ok();
            }
            result
        })
    }

    pub fn start_agent(
        &mut self,
        task_id: &str,
        agent: &str,
        cx: &mut Context<Self>,
    ) -> Written<Task> {
        let Some(source) = self.source.clone() else {
            return Self::no_daemon();
        };
        let input = StartAgentInput {
            agent: agent.into(),
            ..StartAgentInput::default()
        };
        self.start_written(task_id, source.start_agent(task_id, input), cx)
    }

    /// A start: a refusal because the worktree's agent config changed offers its review.
    pub(super) fn start_written(
        &mut self,
        task_id: &str,
        answer: Answer<Task>,
        cx: &mut Context<Self>,
    ) -> Written<Task> {
        let id = task_id.to_owned();
        cx.spawn(async move |this, cx| {
            let result = answer.await;
            this.update(cx, |this, cx| {
                match &result {
                    Ok(task) => this.take_task(task),
                    Err(error) => match this.review_action(&id, error, cx) {
                        Some(review) => {
                            push_toast(&reason(error), ToastTone::Error, None, vec![review], cx);
                        }
                        None => this.toast(&reason(error), ToastTone::Error, None, cx),
                    },
                }
                this.touch_view(cx);
            })
            .ok();
            result
        })
    }

    /// Review config: the trust dialog of the task's worktree, for a refused start only.
    fn review_action(
        &self,
        task_id: &str,
        error: &ClientError,
        cx: &Context<Self>,
    ) -> Option<ToastAction> {
        if !config_refused(error) {
            return None;
        }
        let source = self.source.clone()?;
        let repo = self.data.task(task_id).and_then(|task| task.repo.clone());
        let repo = repo.unwrap_or_else(|| DEFAULT_REPO_ID.to_owned());
        let name = repo_name(&self.data.repos, &repo);
        let (task, this) = (task_id.to_owned(), cx.weak_entity());
        Some(ToastAction::new("Review config", move |window, cx| {
            this.update(cx, |_, cx| {
                review_task(&source, &repo, &task, &name, window, cx);
            })
            .ok();
        }))
    }

    // The wrap-up of screen 2 ends terminals.
    #[allow(dead_code)]
    pub fn close_terminal(
        &mut self,
        task_id: &str,
        terminal: &str,
        cx: &mut Context<Self>,
    ) -> Written<()> {
        let Some(source) = self.source.clone() else {
            return Self::no_daemon();
        };
        self.write(
            source.close_terminal(task_id, terminal),
            false,
            cx,
            |_, _, _| {},
        )
    }

    /// Remove finished workspaces: one after the other, then one summary toast. `force`: the
    /// workspaces removed with their files that are not committed.
    pub fn remove_workspaces(
        &mut self,
        ids: Vec<String>,
        force: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(source) = self.source.clone() else {
            return;
        };
        if !self.bulk.start(BulkRun::RemoveFinished) {
            return;
        }
        self.touch_view(cx);
        let outcomes = cx
            .background_executor()
            .spawn(async move { remove_all(&source, &ids, &force) });
        cx.spawn(async move |this, cx| {
            let (outcomes, changed) = outcomes.await;
            this.update(cx, |this, cx| {
                this.bulk.finish(BulkRun::RemoveFinished);
                for task in &changed {
                    this.take_task(task);
                }
                let summary = remove_summary(&outcomes);
                let tone = match summary.tone {
                    SummaryTone::Success => ToastTone::Success,
                    SummaryTone::Error => ToastTone::Error,
                };
                this.toast(&summary.text, tone, summary.detail, cx);
            })
            .ok();
        })
        .detach();
    }
}
