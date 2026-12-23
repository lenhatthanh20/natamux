//! Main for an open task (docs/ui-spec.md 4.29, `features/workspaces/ChangesView.tsx` and the
//! workspace part of `Dashboard.tsx`): a task with no workspace shows the no-workspace view or,
//! once finished, its summary; one with a workspace shows the finished banner, the
//! tab row and the body of its tab: the terminal panes (or the wrap-up of a finished task),
//! Changes, History, Docs, or the open file.

use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{Entity, FocusHandle, Focusable, ScrollHandle, Subscription};
use natamux_proto::agents::activity::TaskActivity;
use natamux_proto::events::task_event::StoredEvent;
use natamux_proto::projects::repo::BranchList;
use natamux_proto::tasks::task::{Task, TaskState};
use natamux_proto::terminals::ended::EndedShell;
use natamux_proto::terminals::list::TerminalList;
use natamux_proto::workspaces::workspace::{ChangeEntry, GitGraph};
use ui::prelude::*;

use super::workspace_rules::GitStep;
use super::wrap_up_rules::{finished_text, is_finished_state};
use crate::app::dashboard::{Dashboard, DashboardChange, TerminalReader};
use crate::app::dashboard_data::{DashboardData, Part, Seen};
use crate::app::read_pace::ReadPace;
use crate::app::shown_cache::ShownCache;
use crate::app::view_rules::WorkspaceTab;
use crate::components::motion;
use crate::components::toast_rules::ToastTone;
use crate::components::toasts::toast;
use crate::files::file_editor::FileEditor;
use crate::git::changes_view::ChangesView;
use crate::terminals::shell_panes::ShellPanes;
use crate::workspaces::docs_tab::DocsTab;

/// `FALLBACK_POLL_MS`: the daemon says when a workspace changed; this covers a lost event.
const POLL: Duration = Duration::from_secs(60);

/// What the view keeps of one task. The last tasks' are kept in `WorkspaceView::cache`.
#[derive(Default)]
struct Shown {
    task_id: String,
    graph: Option<Rc<GitGraph>>,
    /// A failed first read of the graph, for History.
    graph_error: Option<String>,
    changes: Option<Vec<ChangeEntry>>,
    ended: Vec<EndedShell>,
    events: Option<Vec<StoredEvent>>,
    branches: Option<BranchList>,
    base: Option<String>,
    pending: Option<GitStep>,
    starting: bool,
    reopening: bool,
    /// The terminals whose Stop is on its way: their button spins.
    stopping: BTreeSet<String>,
    /// Open a new terminal of the wrap-up: the panes show in place of it.
    shells_wanted: bool,
    /// The ended terminal whose last screen shows in the wrap-up, and how far it is scrolled.
    shown_screen: Option<(String, ScrollHandle)>,
    /// The state and workspace last seen, to read again when they change.
    seen: Option<(TaskState, bool)>,
    git_reads: ReadPace,
}

/// The terminals and the agents' lines of the shown task, as the dashboard last had them. Every
/// agent hook of any task changes those two parts; only a change of the shown task's draws here.
#[derive(Default)]
struct OwnParts {
    task_id: Option<String>,
    terminals: Option<TerminalList>,
    activity: Option<TaskActivity>,
}

impl OwnParts {
    /// Whether the shown task or one of its two parts is another one now. Keeps the new ones.
    fn changed(&mut self, task_id: Option<&str>, data: &DashboardData) -> bool {
        let terminals = task_id.and_then(|id| data.terminals.get(id));
        let activity = task_id.and_then(|id| data.activity.get(id));
        if self.task_id.as_deref() == task_id
            && self.terminals.as_ref() == terminals
            && self.activity.as_ref() == activity
        {
            return false;
        }
        self.task_id = task_id.map(str::to_owned);
        self.terminals = terminals.cloned();
        self.activity = activity.cloned();
        true
    }
}

pub struct WorkspaceView {
    dashboard: Entity<Dashboard>,
    panes: Entity<ShellPanes>,
    changes: Entity<ChangesView>,
    docs: Option<Entity<DocsTab>>,
    /// One editor per open file of the shown task, so each keeps its cursor, scroll and undo.
    editors: Vec<Entity<FileEditor>>,
    /// Docs or the editor tab as last drawn: a hidden one reads again when it shows.
    file_tab_shown: Option<WorkspaceTab>,
    /// The active file as last drawn: a tab picked again reads its file again.
    editor_shown: Option<String>,
    shown: Option<Shown>,
    own_parts: OwnParts,
    cache: ShownCache<Shown>,
    width: Entity<Option<f32>>,
    /// Takes the focus of panes that went. Root draws it, outside its `body`, so the app's
    /// chords work and the rest of what the user types into the terminal is no single key.
    focus: FocusHandle,
    /// The terminal or find bar of the panes that had the focus last, also while it is elsewhere,
    /// with the key of its terminal.
    pane_focus: Option<(String, FocusHandle)>,
    /// It lost the focus because it was not drawn any more, and no pane had the focus since.
    pane_lost: bool,
    /// A poll came while the window had no focus: it reads once when the focus comes back.
    missed_poll: bool,
    _poll: gpui::Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl WorkspaceView {
    pub fn new(dashboard: Entity<Dashboard>, cx: &mut Context<Self>) -> Self {
        let panes = cx.new(|cx| ShellPanes::new(dashboard.clone(), cx));
        let workspace = cx.weak_entity();
        let changes_view = cx.new(|cx| ChangesView::new(dashboard.clone(), workspace, cx));
        let width = cx.new(|_| None);
        let changes = cx.subscribe(&dashboard, |view, _, change: &DashboardChange, cx| {
            view.on_change(change, cx)
        });
        let observe = cx.observe(&width, |_, _, cx| cx.notify());
        // The task, its terminals and their lines come from the dashboard, and the terminal panes
        // inside this view have no observer of their own. The details panel draws on each notify
        // of this view too, so the terminals and lines of the other tasks do not notify.
        let mut seen = Seen::default();
        let follow = Dashboard::observe(&dashboard, cx, move |view, dashboard, cx| {
            let data = &dashboard.read(cx).data;
            let parts = [Part::Tasks, Part::Preparing, Part::View];
            let whole = seen.take(&data.gens).any(&parts);
            let shown = view.shown.as_ref().map(|shown| shown.task_id.as_str());
            // Looked at also when `whole` is set, so the kept parts are the newest.
            let own = view.own_parts.changed(shown, data);
            if whole || own {
                cx.notify();
            }
        });
        let poll = cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor().timer(POLL).await;
                let read = |view: &mut Self, cx: &mut Context<Self>| {
                    if motion::window_active(cx) {
                        view.read_polled(cx);
                    } else {
                        view.missed_poll = true;
                    }
                };
                if view.update(cx, read).is_err() {
                    break;
                }
            }
        });
        WorkspaceView {
            dashboard,
            panes,
            changes: changes_view,
            docs: None,
            editors: Vec::new(),
            file_tab_shown: None,
            editor_shown: None,
            shown: None,
            own_parts: OwnParts::default(),
            cache: ShownCache::default(),
            width,
            focus: cx.focus_handle(),
            pane_focus: None,
            pane_lost: false,
            missed_poll: false,
            _poll: poll,
            _subscriptions: vec![changes, observe, follow],
        }
    }

    fn read_polled(&mut self, cx: &mut Context<Self>) {
        self.read_git(cx);
        self.refresh_file_tabs(cx);
    }

    /// The window has focus again: the poll it skipped reads once now.
    pub fn read_missed(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.missed_poll) {
            self.read_polled(cx);
        }
    }

    /// The panes, for `--gate2`.
    pub fn panes(&self) -> &Entity<ShellPanes> {
        &self.panes
    }

    /// The editor of an open file of the shown task, for the `--shot` states.
    pub fn file_editor(&self, path: &str, cx: &App) -> Option<Entity<FileEditor>> {
        self.editors
            .iter()
            .find(|editor| editor.read(cx).path() == path)
            .cloned()
    }

    /// The Docs tab, once it showed, for the `--shot` states.
    pub fn docs(&self) -> Option<&Entity<DocsTab>> {
        self.docs.as_ref()
    }

    /// The open files' editors, for the `--shot` states.
    pub fn file_editors(&self) -> &[Entity<FileEditor>] {
        &self.editors
    }

    /// The Changes tab, for the `--shot` states.
    pub fn changes_view(&self) -> &Entity<ChangesView> {
        &self.changes
    }

    /// The git step that runs now, for the dialogs that must wait for it.
    pub fn git_pending(&self) -> Option<GitStep> {
        self.shown.as_ref()?.pending
    }

    /// The changed files last read; None before the first read.
    pub fn current_changes(&self) -> Option<&[ChangeEntry]> {
        self.shown.as_ref()?.changes.as_deref()
    }

    /// The shown task, shared with the dashboard: a read copies a pointer, not the task.
    fn task(&self, cx: &App) -> Option<Arc<Task>> {
        let id = &self.shown.as_ref()?.task_id;
        self.dashboard.read(cx).data.shared_task(id).cloned()
    }

    fn on_change(&mut self, change: &DashboardChange, cx: &mut Context<Self>) {
        let open = |id: &str, view: &Self| view.shown.as_ref().is_some_and(|s| s.task_id == id);
        match change {
            DashboardChange::Opened(task) => self.show(&task.id, cx),
            DashboardChange::BackToList | DashboardChange::AgentsOpened => self.hide(cx),
            DashboardChange::ReviewCommentsChanged(id) if open(id, self) => {
                self.changes
                    .update(cx, |changes, cx| changes.read_comments(cx));
                if let Some(docs) = &self.docs {
                    docs.update(cx, |docs, cx| docs.read_comments(cx));
                }
            }
            DashboardChange::WorkspaceChanged(id) if open(id, self) => {
                self.changes
                    .update(cx, |changes, cx| changes.read_comments(cx));
                self.read_git(cx);
                self.refresh_file_tabs(cx);
            }
            DashboardChange::TaskLogged(id) if open(id, self) => self.refresh_docs(cx),
            DashboardChange::ShellsChanged(id) if open(id, self) => self.read_ended(cx),
            DashboardChange::WorkspaceChanged(id) | DashboardChange::TaskLogged(id) => {
                self.cache.mark_stale(id)
            }
            // One task of the feed that is not the shown one: it removes no task and changes
            // nothing shown here.
            DashboardChange::Tasks(Some(id)) if !open(id, self) => {}
            DashboardChange::Tasks(_) => self.after_tasks(cx),
            DashboardChange::UndoRollback(id) => self.undo_rollback(id, cx),
            _ => {}
        }
    }

    fn show(&mut self, task_id: &str, cx: &mut Context<Self>) {
        if self.shown.as_ref().is_some_and(|s| s.task_id == task_id) {
            return;
        }
        self.keep_shown();
        let stale = self.cache.is_stale(task_id);
        let mut shown = self.cache.take(task_id).unwrap_or_else(|| Shown {
            task_id: task_id.to_owned(),
            ..Shown::default()
        });
        // Drawn from what was kept; `after_tasks` reads again (a read that ran when the task
        // left was dropped, so its pace must not wait for it).
        shown.git_reads.reset();
        shown.seen = None;
        self.shown = Some(shown);
        self.pane_lost = false;
        self.panes
            .update(cx, |panes, cx| panes.set_task(Some(task_id.to_owned()), cx));
        self.sync_changes(cx);
        self.dashboard
            .read(cx)
            .show_terminals(TerminalReader::Workspace, [task_id.to_owned()]);
        if stale {
            // Asked first, so the one read of `after_tasks` waits for this one.
            self.read_git_fresh(cx);
        }
        self.after_tasks(cx);
        cx.notify();
    }

    /// Keeps the shown task for a switch back. The answer of a git step or a start that was on
    /// its way is dropped (it finds another task shown), so its mark would stay for ever: it is
    /// cleared here. The read data and the user's choices (base, tab screen) stay.
    fn keep_shown(&mut self) {
        let Some(mut shown) = self.shown.take() else {
            return;
        };
        shown.pending = None;
        shown.starting = false;
        shown.reopening = false;
        shown.stopping.clear();
        let id = shown.task_id.clone();
        self.cache.put(id, shown);
    }

    fn hide(&mut self, cx: &mut Context<Self>) {
        self.keep_shown();
        self.docs = None;
        self.editors.clear();
        self.panes.update(cx, |panes, cx| panes.set_task(None, cx));
        self.dashboard
            .read(cx)
            .show_terminals(TerminalReader::Workspace, []);
        cx.notify();
    }

    /// A new list: read again what the task's new state needs; say once that it finished.
    fn after_tasks(&mut self, cx: &mut Context<Self>) {
        let dashboard = self.dashboard.read(cx);
        self.cache.retain(|id| dashboard.data.task(id).is_some());
        let Some(task) = self.task(cx) else {
            return;
        };
        let now = (task.state, task.workspace.is_some());
        let Some(shown) = self.shown.as_mut() else {
            return;
        };
        let before = shown.seen.replace(now);
        if before == Some(now) {
            return;
        }
        let finished = is_finished_state(task.state);
        if before.is_some_and(|(state, _)| !is_finished_state(state)) && finished {
            toast(&finished_text(&task), ToastTone::Info, cx);
        }
        if now.1 {
            self.read_git(cx);
        } else {
            self.read_branches(&task, cx);
        }
        if finished {
            self.read_ended(cx);
            if !now.1 {
                self.read_events(cx);
            }
        }
        cx.notify();
    }
}

impl Focusable for WorkspaceView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for WorkspaceView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(shown) = self.shown.take() else {
            return div().size_full().into_any_element();
        };
        // This runs on every frame of the window. A running task with a workspace needs no more
        // than these facts, so its record is copied only for the other views.
        let data = &self.dashboard.read(cx).data;
        let read = data.task(&shown.task_id).map(|task| {
            let has_workspace = task.workspace.is_some();
            let whole = !has_workspace || is_finished_state(task.state);
            (has_workspace, whole.then(|| task.clone()))
        });
        let element = match read {
            Some((true, finished)) => self.render_workspace(finished, &shown, window, cx),
            Some((false, Some(task))) => {
                self.follow_pane_focus(false, window, cx);
                self.render_no_workspace(task, &shown, cx)
            }
            _ => {
                self.follow_pane_focus(false, window, cx);
                div().size_full().into_any_element()
            }
        };
        self.shown = Some(shown);
        element
    }
}

#[path = "workspace_reads.rs"]
mod reads;

#[path = "workspace_parts.rs"]
mod parts;

#[path = "workspace_tabs.rs"]
mod tabs;

#[path = "workspace_file_tabs.rs"]
mod file_tabs;

#[cfg(test)]
#[path = "workspace_view_tests.rs"]
mod tests;
