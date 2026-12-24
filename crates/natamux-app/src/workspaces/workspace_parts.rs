//! The parts of the workspace view: the no-workspace view and the finished summary, the
//! workspace itself with the body of its tab, and what the finished banner's and the wrap-up's
//! buttons do.

use std::collections::BTreeSet;
use std::rc::Rc;

use gpui::{FocusHandle, Focusable, StyleRefinement};
use natamux_proto::tasks::task::Task;
use natamux_proto::workspaces::workspace::GraphCommit;
use ui::prelude::*;

use super::{Shown, WorkspaceView};
use crate::agents::agent_choices::{DEFAULT_AGENT, is_startable};
use crate::app::view_rules::{DetailsView, WorkspaceTab};
use crate::components::scrollbars::scroll_at_end;
use crate::git::commit_dialog;
use crate::git::history_view::HistoryView;
use crate::tasks::state_filter::width_probe;
use crate::terminals::terminal_cache::{Owner, TerminalCache, terminal_key};
use crate::workspaces::finished_banner::{FinishedActions, FinishedBanner, OnClick};
use crate::workspaces::finished_summary::{FinishedSummary, follow_up_title};
use crate::workspaces::no_workspace::NoWorkspace;
use crate::workspaces::workspace_header::GitButtons;
use crate::workspaces::workspace_rules::GitStep;
use crate::workspaces::wrap_up::{WrapUp, WrapUpActions};
use crate::workspaces::wrap_up_rules::{GitFacts, is_finished_state};
use crate::workspaces::{new_workspace_dialog, remove_workspace_dialog};

/// The part of the panes with the focus, a find bar or a terminal, and its terminal's key.
fn focused_in_panes(window: &Window, cx: &App) -> Option<(String, FocusHandle)> {
    let shown = TerminalCache::claimed(Owner::Workspace, cx);
    shown.iter().find_map(|key| {
        if let Some(find) = TerminalCache::find(key, cx) {
            let find = find.focus_handle(cx);
            if find.contains_focused(window, cx) {
                return Some((key.clone(), find));
            }
        }
        let terminal = TerminalCache::cached(key, cx)?;
        let terminal = terminal.read(cx);
        terminal
            .has_focus(window, cx)
            .then(|| (key.clone(), terminal.view.focus_handle(cx)))
    })
}

impl WorkspaceView {
    /// Runs on every draw of a task. Once the panes stop drawing, a focus left in them sends
    /// every key to the window's root node, above the app's handlers, so Cmd+K and the rest do
    /// nothing: this view's own focus takes it. A palette or a dialog gives the focus back to a
    /// terminal later, so the handle stays while the focus is elsewhere.
    pub(super) fn follow_pane_focus(
        &mut self,
        panes_shown: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focused = focused_in_panes(window, cx);
        let inside = focused.is_some();
        if inside {
            self.pane_focus = focused;
            self.pane_lost = false;
        }
        if panes_shown {
            self.give_focus_back(window, cx);
            return;
        }
        // The panes do not draw now, so their claim would keep an ended Terminal 1 cached
        // and Reopen agent would show it again (T-0185).
        TerminalCache::claim(Owner::Workspace, BTreeSet::new(), cx);
        let kept = self.pane_focus.as_ref();
        if !inside && !kept.is_some_and(|(_, kept)| kept.is_focused(window)) {
            return;
        }
        let held = window.focused(cx);
        let next = self.focus.clone();
        window.defer(cx, move |window, cx| {
            // Another view may have taken it meanwhile.
            if window.focused(cx) == held {
                window.focus(&next, cx);
            }
        });
    }

    /// The panes show again, or go on without the terminal that had the focus.
    fn give_focus_back(&mut self, window: &Window, cx: &mut Context<Self>) {
        let on_top = self.dashboard.read(cx).shown_workspace_tab() == WorkspaceTab::Terminal;
        if !on_top || !self.pane_lost || !self.focus.is_focused(window) {
            return;
        }
        self.pane_lost = false;
        let kept = self.pane_focus.as_ref();
        if let Some((_, name)) = kept.and_then(|(key, _)| key.split_once('/')) {
            self.panes.update(cx, |panes, _| panes.focus_back(name));
        }
    }

    /// The view with the focus is not drawn any more, so no key would reach the app's handlers:
    /// this view's own focus takes it. A terminal that lost it so gets it back when the panes
    /// draw next (`give_focus_back`).
    pub fn take_lost_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let held = window.focused(cx);
        let prefix = self
            .shown
            .as_ref()
            .map(|shown| terminal_key(&shown.task_id, ""));
        let in_panes = self.pane_focus.as_ref().is_some_and(|(key, kept)| {
            held.as_ref() == Some(kept) && prefix.is_some_and(|prefix| key.starts_with(&prefix))
        });
        let next = self.focus.clone();
        let this = cx.weak_entity();
        window.defer(cx, move |window, cx| {
            // Another view may have taken it meanwhile.
            if window.focused(cx) != held {
                return;
            }
            window.focus(&next, cx);
            this.update(cx, |view, cx| {
                view.pane_lost |= in_panes;
                cx.notify();
            })
            .ok();
        });
    }

    pub(super) fn render_no_workspace(
        &self,
        task: Task,
        shown: &Shown,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if is_finished_state(task.state) {
            let dashboard = self.dashboard.clone();
            let (repo, title) = (task.repo.clone(), follow_up_title(&task.id));
            let (progress, id) = (self.dashboard.clone(), task.id.clone());
            return FinishedSummary {
                task,
                events: shown.events.clone(),
                on_progress: Rc::new(move |_: &mut Window, cx: &mut App| {
                    progress.update(cx, |dashboard, cx| dashboard.show_progress(&id, cx))
                }),
                on_follow_up: Rc::new(move |window: &mut Window, cx: &mut App| {
                    new_workspace_dialog::open_with(
                        &dashboard,
                        repo.clone(),
                        Some(title.clone()),
                        &[],
                        window,
                        cx,
                    );
                }),
            }
            .into_any_element();
        }
        let dashboard = self.dashboard.read(cx);
        let parent_branch = task
            .parent_id
            .as_deref()
            .and_then(|id| dashboard.data.task(id))
            .and_then(|parent| parent.branch.clone());
        let waiting_for = dashboard.data.waits_for(&task);
        let preparing = dashboard.data.preparing.get(&task.id).copied();
        let agent = task
            .agent
            .clone()
            .filter(|agent| is_startable(Some(agent)))
            .unwrap_or_else(|| DEFAULT_AGENT.to_owned());
        let this = cx.weak_entity();
        NoWorkspace {
            task,
            branches: shown.branches.clone(),
            base: shown.base.clone(),
            parent_branch,
            busy: shown.starting,
            waiting_for,
            preparing,
            on_pick: Rc::new({
                let this = this.clone();
                move |value: String, _: &mut Window, cx: &mut App| {
                    this.update(cx, |view, cx| {
                        if let Some(shown) = view.shown.as_mut() {
                            shown.base = Some(value);
                        }
                        cx.notify();
                    })
                    .ok();
                }
            }),
            on_create: Rc::new({
                let this = this.clone();
                move |_: &mut Window, cx: &mut App| {
                    this.update(cx, |view, cx| view.start(None, cx)).ok();
                }
            }),
            on_start: Rc::new(move |_: &mut Window, cx: &mut App| {
                this.update(cx, |view, cx| view.start(Some(agent.clone()), cx))
                    .ok();
            }),
        }
        .into_any_element()
    }

    pub(super) fn finished_actions(
        &self,
        task: &Task,
        cx: &mut Context<Self>,
    ) -> (FinishedActions, WrapUpActions) {
        let this = cx.weak_entity();
        let push = Rc::new({
            let this = this.clone();
            move |_: &mut Window, cx: &mut App| {
                this.update(cx, |view, cx| view.git_step(GitStep::Push, cx))
                    .ok();
            }
        });
        let pull_request = Rc::new({
            let this = this.clone();
            move |_: &mut Window, cx: &mut App| {
                this.update(cx, |view, cx| view.git_step(GitStep::PullRequest, cx))
                    .ok();
            }
        });
        let (commit, view_changes) = self.changes_actions(&task.id);
        let dashboard = self.dashboard.clone();
        let removed = task.clone();
        let banner = FinishedActions {
            push: push.clone(),
            pull_request: pull_request.clone(),
            commit,
            view_changes: view_changes.clone(),
            remove: Rc::new(move |window: &mut Window, cx: &mut App| {
                remove_workspace_dialog::open(&dashboard, removed.clone(), window, cx)
            }),
        };
        let wrap_up = WrapUpActions {
            push,
            pull_request,
            view_changes,
            reopen: Rc::new({
                let this = this.clone();
                move |_: &mut Window, cx: &mut App| {
                    this.update(cx, |view, cx| view.reopen(cx)).ok();
                }
            }),
            open_terminals: Rc::new({
                let this = this.clone();
                move |_: &mut Window, cx: &mut App| {
                    this.update(cx, |view, cx| view.show_terminals(cx)).ok();
                }
            }),
            stop: Rc::new({
                let this = this.clone();
                move |name: &str, window: &mut Window, cx: &mut App| {
                    this.update(cx, |view, cx| view.stop(name, window, cx)).ok();
                }
            }),
            toggle_screen: Rc::new(move |name: &str, _: &mut Window, cx: &mut App| {
                let name = name.to_owned();
                this.update(cx, |view, cx| {
                    if let Some(shown) = view.shown.as_mut() {
                        shown.shown_screen = match shown.shown_screen.take() {
                            Some((open, _)) if open == name => None,
                            _ => Some((name, scroll_at_end())),
                        };
                    }
                    cx.notify();
                })
                .ok();
            }),
        };
        (banner, wrap_up)
    }

    /// Commit… and View changes: the task's Changes tab; Commit… also drafts into an empty box
    /// and focuses it.
    fn changes_actions(&self, task_id: &str) -> (OnClick, OnClick) {
        let open = |commit: bool| -> OnClick {
            let (dashboard, id) = (self.dashboard.clone(), task_id.to_owned());
            Rc::new(move |_: &mut Window, cx: &mut App| {
                dashboard.update(cx, |dashboard, cx| dashboard.open_changes(&id, commit, cx))
            })
        };
        (open(true), open(false))
    }

    /// The git buttons of the panel's Changes view, under the commit box: Push, and Create PR or
    /// Open pull request.
    pub(super) fn git_buttons(
        &self,
        task: &Task,
        shown: &Shown,
        uncommitted: Option<u64>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let this = cx.weak_entity();
        GitButtons::new(
            task.clone(),
            shown.graph.as_deref().cloned(),
            uncommitted,
            shown.pending,
        )
        .on_push({
            let this = this.clone();
            move |_, cx| {
                this.update(cx, |view, cx| view.git_step(GitStep::Push, cx))
                    .ok();
            }
        })
        .on_pull_request(move |_, cx| {
            this.update(cx, |view, cx| view.git_step(GitStep::PullRequest, cx))
                .ok();
        })
        .render()
    }

    /// The graph of the task against its base branch, over main at full width (T-0351).
    fn history(&self, task_id: &str, shown: &Shown, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.weak_entity();
        let dashboard = self.dashboard.clone();
        let terminals = dashboard.clone();
        let (commits, task) = (dashboard.clone(), task_id.to_owned());
        HistoryView {
            id: task_id.to_owned(),
            graph: shown.graph.clone(),
            error: shown.graph_error.clone(),
            uncommitted: shown.changes.as_ref().map(Vec::len).unwrap_or(0),
            on_terminals: Rc::new(move |_: &mut Window, cx: &mut App| {
                terminals.update(cx, |dashboard, cx| {
                    dashboard.pick_tab(WorkspaceTab::Terminal, cx)
                })
            }),
            on_show_changes: Rc::new(move |_: &mut Window, cx: &mut App| {
                dashboard.update(cx, |dashboard, cx| {
                    dashboard.show_view(DetailsView::Changes, cx)
                })
            }),
            on_refresh: Rc::new(move |_: &mut Window, cx: &mut App| {
                this.update(cx, |view, cx| view.read_git_fresh(cx)).ok();
            }),
            on_commit: Rc::new(
                move |commit: &GraphCommit, window: &mut Window, cx: &mut App| {
                    commit_dialog::open(&commits, &task, commit, window, cx)
                },
            ),
        }
        .into_any_element()
    }

    /// A task with a workspace: finished banner, then what main shows: the panes or the wrap-up,
    /// or Changes, Docs or the open file over them. No tab row (T-0183). `finished` is the task
    /// once it is finished: this draws on every frame of the window, and a running task needs
    /// no copy of its record, its graph or its changed paths.
    pub(super) fn render_workspace(
        &mut self,
        finished: Option<Task>,
        shown: &Shown,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let task_id = shown.task_id.as_str();
        let panes_shown = finished.is_none() || shown.shells_wanted;
        self.follow_pane_focus(panes_shown, window, cx);
        // A finished task's terminals, shown in place of its wrap-up: each header goes back.
        let back = (finished.is_some() && shown.shells_wanted).then(|| self.back_to_wrap_up(cx));
        self.panes
            .update(cx, |panes, cx| panes.set_back_to_wrap_up(back, cx));
        let (banner, wrap_up) = match finished {
            Some(task) => {
                let facts = GitFacts {
                    uncommitted: shown.changes.as_ref().map(|changes| changes.len() as u64),
                    graph: shown.graph.as_deref().cloned(),
                };
                let (banner_actions, wrap_up_actions) = self.finished_actions(&task, cx);
                let banner =
                    FinishedBanner::new(task.clone(), facts.clone(), shown.pending, banner_actions);
                (Some(banner), Some((task, facts, wrap_up_actions)))
            }
            None => (None, None),
        };
        let tab = self.dashboard.read(cx).shown_workspace_tab();
        if !matches!(tab, WorkspaceTab::Docs | WorkspaceTab::Editor) {
            self.file_tab_shown = None;
        }
        // This view draws with Root, so the heavy bodies that are views keep their own draw:
        // each draws again only when it changed. The panes are not cached here: a cached view
        // that draws again also draws every cached terminal inside it.
        let body: AnyElement = match (tab, wrap_up) {
            (WorkspaceTab::Changes, _) => self
                .changes
                .clone()
                .cached(StyleRefinement::default().size_full())
                .into_any_element(),
            (WorkspaceTab::History, _) => self.history(task_id, shown, cx),
            (WorkspaceTab::Docs, _) => self.docs_body(task_id, window, cx),
            (WorkspaceTab::Editor, _) => self.editor_body(task_id, window, cx),
            (_, Some((task, facts, actions))) if !panes_shown => WrapUp {
                task,
                facts,
                paths: shown
                    .changes
                    .iter()
                    .flatten()
                    .map(|change| change.path.clone())
                    .collect(),
                list: self.dashboard.read(cx).data.terminals.get(task_id).cloned(),
                ended: shown.ended.clone(),
                shown: shown.shown_screen.clone(),
                reopening: shown.reopening,
                stopping: shown.stopping.clone(),
                pending: shown.pending,
                actions,
            }
            .into_any_element(),
            _ => self.panes.clone().into_any_element(),
        };
        v_flex()
            .relative()
            .size_full()
            .on_action(cx.listener(Self::new_terminal))
            .child(width_probe(&self.width))
            .children(banner)
            .child(div().flex_1().min_h_0().child(body))
            .into_any_element()
    }
}
