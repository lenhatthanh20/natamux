//! All tasks in main (the main area of `Dashboard.tsx`, ui-spec 4.29): the view header with the
//! count, the state filter, Show finished and Table / Board / Progress (`task_view_header.rs`);
//! then the table, the board or the progress, or the skeleton, error or empty
//! state. The rows keep one order while the pointer is over
//! them and 2 s after a key move (`frozen_order`).

use std::rc::Rc;
use std::time::Duration;

use gpui::{
    Entity, FocusHandle, Focusable, KeyContext, PathPromptOptions, StyleRefinement, Subscription,
};
use natamux_proto::projects::repo::AddRepo;
use natamux_proto::tasks::task::TaskState;
use ui::prelude::*;

use super::add_subtask_dialog;
use super::add_task_dialog;
use super::frozen_order::{HOLD_MS, freeze_order, is_frozen};
use super::label_filter_rules::LabelFilter;
use super::task_attention::{filter_task_refs, next_row_change_ms};
use super::task_board::TaskBoard;
use super::task_sort::{TaskSort, sort_task_refs};
use super::task_table::{KeyMoved, TaskTable};
use super::task_view_rules::{Down, MainContent, main_content, order_parts, row_parts};
use crate::app::clock::follow_labels;
use crate::app::commands::shortcut_of;
use crate::app::commands_stages::ShowTasksProgress;
use crate::app::dashboard::Dashboard;
use crate::app::dashboard_data::{Link, Part, Seen};
use crate::app::settings_reads;
use crate::app::shortcuts::{AddProject, ShowBoard, ShowTable};
use crate::app::source::reason;
use crate::app::update_install::request_restart;
use crate::app::view_state::Layout;
use crate::components::button_style::{action_button, button_icon, key_hint, quiet_button};
use crate::components::empty_state::EmptyState;
use crate::components::skeleton::{Loading, SkeletonList};
use crate::components::toast_rules::ToastTone;
use crate::projects::repo_trust_dialog::review;
use crate::projects::welcome::Welcome;
use crate::projects::welcome_rules::added_text;
use crate::stages::progress_board::ProgressBoard;
use crate::workspaces::new_workspace_dialog;

pub use crate::app::clock::now_ms;

#[path = "task_view_header.rs"]
mod header;

#[cfg(test)]
#[path = "task_view_tests.rs"]
mod tests;

pub struct TaskView {
    dashboard: Entity<Dashboard>,
    table: Entity<TaskTable>,
    board: Entity<TaskBoard>,
    progress: Entity<ProgressBoard>,
    /// The width of the view header: the main width that picks columns and labels.
    main_width: Entity<Option<f32>>,
    /// A folder picked in the welcome is being added.
    adding_project: bool,
    pointer_inside: bool,
    held_at: Option<i64>,
    /// The order last shown, and what it was sorted and filtered by.
    shown_ids: Vec<String>,
    shown_key: (TaskSort, Option<TaskState>, String, LabelFilter),
    /// When a row shown next changes a time label, in Unix ms, and the timer that draws it.
    next_change: Option<i64>,
    clock: Option<gpui::Task<()>>,
    /// The dashboard parts this view last followed.
    seen: Seen,
    /// The dashboard changed while main showed a workspace or the Agents grid: the rows are
    /// made and drawn once the list shows again.
    stale: bool,
    #[cfg(test)]
    refreshes: usize,
    _hold: Option<gpui::Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for TaskView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match self.dashboard.read(cx).view().layout {
            Layout::Table => self.table.focus_handle(cx),
            Layout::Board => self.board.focus_handle(cx),
            Layout::Progress => self.progress.focus_handle(cx),
        }
    }
}

impl TaskView {
    pub fn new(dashboard: Entity<Dashboard>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        add_subtask_dialog::init(&dashboard, cx);
        // Made here, before the details panel and the progress layout that read it.
        settings_reads::init(&dashboard, window, cx);
        let table = cx.new(|cx| TaskTable::new(dashboard.clone(), cx));
        let board = cx.new(|cx| TaskBoard::new(dashboard.clone(), cx));
        let progress = cx.new(|cx| ProgressBoard::new(dashboard.clone(), cx));
        let main_width = cx.new(|_| None);
        let subscriptions = vec![
            Dashboard::observe(&dashboard, cx, |this, _, cx| this.follow(cx)),
            cx.observe(&main_width, |this, _, cx| this.refresh(cx)),
            cx.subscribe(&table, |this, _, _: &KeyMoved, cx| this.hold(cx)),
        ];
        let mut view = TaskView {
            dashboard,
            table,
            board,
            progress,
            main_width,
            adding_project: false,
            pointer_inside: false,
            held_at: None,
            shown_ids: Vec::new(),
            shown_key: (None, None, String::new(), LabelFilter::default()),
            next_change: None,
            clock: None,
            seen: Seen::default(),
            stale: false,
            #[cfg(test)]
            refreshes: 0,
            _hold: None,
            _subscriptions: subscriptions,
        };
        // The refresh below reads all of it: only later changes need another one.
        let gens = view.dashboard.read(cx).data.gens;
        view.seen.take(&gens);
        view.refresh(cx);
        view
    }

    /// The table, for `--gate2` scrolling.
    pub fn table(&self) -> &Entity<TaskTable> {
        &self.table
    }

    /// The board, for the hover shot.
    pub fn board(&self) -> &Entity<TaskBoard> {
        &self.board
    }

    /// A dashboard notify: sorts again only when what the order reads changed, and draws only
    /// what reads the changed parts. The cached board and progress are each told on their own.
    /// While main shows something else nothing is sorted or drawn; the step back to the list
    /// bumps View, so this runs again before the list's first frame.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let (changed, layout, sort, hidden) = {
            let dashboard = self.dashboard.read(cx);
            let changed = self.seen.take(&dashboard.data.gens);
            let hidden = dashboard.open_task.is_some() || dashboard.agents_open;
            (changed, dashboard.view().layout, dashboard.sort, hidden)
        };
        if hidden {
            self.stale = true;
            return;
        }
        let stale = std::mem::take(&mut self.stale);
        // Exact: the order reads neither the selection nor the panel widths.
        if stale || changed.any_exact(&order_parts(sort)) {
            // Counted here, not in `refresh`: the label clock and the width refresh too.
            #[cfg(test)]
            {
                self.refreshes += 1;
            }
            self.refresh(cx);
        }
        // The header, the empty states and the table under this view.
        if stale || changed.any(&[Part::Tasks, Part::View, Part::Link, Part::Repos]) {
            cx.notify();
        }
        if stale || changed.any(row_parts(layout)) {
            let cards = stale || changed.any_exact(row_parts(layout));
            match layout {
                Layout::Table => self.table.update(cx, |table, cx| table.data_changed(cx)),
                Layout::Board => self.board.update(cx, |board, cx| board.changed(cards, cx)),
                Layout::Progress => self.progress.update(cx, |_, cx| cx.notify()),
            }
        }
    }

    /// Sorts, filters and holds the rows still, then hands them to the table and the board.
    /// Draws again only when the rows or the next label change moved.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let now = now_ms();
        let (ordered, same_key) = {
            let dashboard = self.dashboard.read(cx);
            let data = &dashboard.data;
            let (state, labels) = (dashboard.state_filter, &dashboard.label_filter);
            let visible = filter_task_refs(&data.tasks, state, &dashboard.filter, labels);
            let sorted = sort_task_refs(visible, dashboard.sort, &data.diff_stats, &data.usage);
            let (sort, shown_state, filter, shown_labels) = &self.shown_key;
            let same = *sort == dashboard.sort && *shown_state == state;
            let same = same && *filter == dashboard.filter && shown_labels == labels;
            let frozen = is_frozen(self.pointer_inside, self.held_at, now, same);
            let shown = if frozen {
                freeze_order(&self.shown_ids, &sorted, |task| task.id.as_str())
            } else {
                sorted
            };
            // Shared with the dashboard: a row costs no copy of its task.
            (shown.into_iter().cloned().collect::<Vec<_>>(), same)
        };
        let ids = ordered.iter().map(|task| &task.id);
        if !self.shown_ids.iter().eq(ids) {
            self.shown_ids = ordered.iter().map(|task| task.id.clone()).collect();
        }
        if !same_key {
            let dashboard = self.dashboard.read(cx);
            let (filter, labels) = (dashboard.filter.clone(), dashboard.label_filter.clone());
            self.shown_key = (dashboard.sort, dashboard.state_filter, filter, labels);
        }
        let rows = ordered.iter().map(|task| &**task);
        let attention = self.dashboard.read(cx).attention(now);
        let next_change = next_row_change_ms(rows, attention).map(|wait| now + wait);
        let width = *self.main_width.read(cx);
        // Only the layout on screen gets the rows. A switch of layout changes the dashboard,
        // which refreshes again for the new one.
        let changed = match self.dashboard.read(cx).view().layout {
            Layout::Table => self
                .table
                .update(cx, |table, cx| table.set_rows(ordered, width, cx)),
            Layout::Board => self
                .board
                .update(cx, |board, cx| board.set_rows(ordered, cx)),
            Layout::Progress => self.progress.update(cx, |board, cx| {
                board.read_settings(cx);
                board.set_rows(ordered, cx)
            }),
        };
        // The clock's timer stays while the soonest label change is the same.
        if changed || next_change != self.next_change {
            self.next_change = next_change;
            self.clock = None;
            cx.notify();
        }
    }

    /// A time label of the layout on screen changed by the clock alone: it draws again, and the
    /// order and the next wait are made again.
    fn labels_changed(&mut self, cx: &mut Context<Self>) {
        self.clock = None;
        self.refresh(cx);
        match self.dashboard.read(cx).view().layout {
            Layout::Table => self.table.update(cx, |_, cx| cx.notify()),
            Layout::Board => self.board.update(cx, |board, cx| board.data_changed(cx)),
            Layout::Progress => self.progress.update(cx, |_, cx| cx.notify()),
        }
    }

    /// A key moved the selection: the order holds for 2 s, then takes the live order again.
    fn hold(&mut self, cx: &mut Context<Self>) {
        self.held_at = Some(now_ms());
        self._hold = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(HOLD_MS as u64))
                .await;
            this.update(cx, |this, cx| this.refresh(cx)).ok();
        }));
    }

    fn set_pointer_inside(&mut self, inside: bool, cx: &mut Context<Self>) {
        if self.pointer_inside != inside {
            self.pointer_inside = inside;
            self.refresh(cx);
        }
    }

    fn set_layout(&mut self, layout: Layout, cx: &mut Context<Self>) {
        self.dashboard
            .update(cx, |dashboard, cx| dashboard.set_layout(layout, cx));
    }

    fn key_button(
        id: &'static str,
        label: &'static str,
        icon: &'static str,
        command: &str,
    ) -> Button {
        action_button(id, label)
            .start_icon(button_icon(icon))
            .key_binding(key_hint(shortcut_of(command).unwrap_or_default(), false))
    }

    /// Takes the list's focus handle and key context, so `n` and `c` work here (T-0514 W1). The
    /// buttons open their dialogs directly: no action that needs the focus.
    fn render_welcome(&self, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity().downgrade();
        let settings = self.dashboard.clone();
        let add_for = self.dashboard.clone();
        let start_for = self.dashboard.clone();
        let actions = h_flex()
            .gap_2()
            .child(
                div().debug_selector(|| "tasks-empty-add".into()).child(
                    Self::key_button("tasks-empty-add", "Add task", "plus", "task.new").on_click(
                        move |_, window, cx| add_task_dialog::open(&add_for, None, window, cx),
                    ),
                ),
            )
            .child(
                div().debug_selector(|| "tasks-empty-start".into()).child(
                    Self::key_button(
                        "tasks-empty-start",
                        "Start a task",
                        "square-terminal",
                        "workspace.new",
                    )
                    .on_click(move |_, window, cx| {
                        new_workspace_dialog::open(&start_for, None, window, cx)
                    }),
                ),
            );
        let mut context = KeyContext::default();
        context.add("NatamuxList");
        context.add("not_editing");
        let welcome = Welcome {
            repos: self.dashboard.read(cx).data.repos.clone(),
            adding: self.adding_project,
            on_choose: Rc::new(move |window, cx| {
                this.update(cx, |this, cx| this.choose_folder(window, cx))
                    .ok();
            }),
            on_type_path: Rc::new(|window, cx| {
                window.dispatch_action(Box::new(AddProject), cx);
            }),
            on_settings: Rc::new(move |id, _, cx| {
                settings.update(cx, |dashboard, cx| dashboard.open_project_settings(&id, cx));
            }),
            actions: actions.into_any_element(),
        };
        div()
            .size_full()
            .key_context(context)
            .track_focus(&self.focus_handle(cx))
            .child(welcome)
            .into_any_element()
    }

    /// "Choose folder…": the system picker, then the project is added at once. A cancel does
    /// nothing; a refusal shows the daemon's reason.
    fn choose_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.adding_project {
            return;
        }
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let Ok(Some((source, dashboard))) = this.update(cx, |this, cx| {
                let source = this.dashboard.read(cx).source().cloned()?;
                this.adding_project = true;
                cx.notify();
                Some((source, this.dashboard.clone()))
            }) else {
                return;
            };
            let result = source
                .add_repo(&AddRepo {
                    path: path.to_string_lossy().into_owned(),
                    name: None,
                    worktrees_dir: None,
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                this.adding_project = false;
                cx.notify();
                if let Ok(repo) = &result {
                    review(&source, &repo.id, &repo.name, None, window, cx);
                }
                dashboard.update(cx, |dashboard, cx| match result {
                    Ok(repo) => {
                        dashboard.toast(&added_text(&repo.name), ToastTone::Success, None, cx)
                    }
                    Err(error) => dashboard.toast(&reason(&error), ToastTone::Error, None, cx),
                });
            })
            .ok();
        })
        .detach();
    }

    fn render_body(&self, content: MainContent, cx: &mut Context<Self>) -> AnyElement {
        match content {
            MainContent::Loading => div().into_any_element(),
            MainContent::Error { reason, down } => {
                let (body, label) = down.body_and_button();
                EmptyState::error("tasks-error", "Could not load tasks", reason)
                    .body(body)
                    .action(quiet_button("tasks-retry", label).on_click(cx.listener(
                        move |this, _, _, cx| {
                            if down == Down::NoDaemon {
                                request_restart(cx);
                            } else {
                                this.dashboard
                                    .update(cx, |dashboard, cx| dashboard.watch(cx))
                            }
                        },
                    )))
                    .into_any_element()
            }
            MainContent::NoTasks => self.render_welcome(cx),
            MainContent::FilterMiss { title, body } => {
                EmptyState::new("tasks-miss", "search-x", title)
                    .body(body)
                    .action(
                        action_button("tasks-clear-filter", "Clear filter").on_click(cx.listener(
                            |this, _, _, cx| {
                                this.dashboard.update(cx, |dashboard, cx| {
                                    dashboard.set_filter(String::new(), cx);
                                    dashboard.set_state_filter(None, cx);
                                    dashboard.set_label_filter(LabelFilter::default(), cx);
                                })
                            },
                        )),
                    )
                    .into_any_element()
            }
            // Drawn again only when their rows or what they read changed (`follow`).
            MainContent::Tasks => match self.dashboard.read(cx).view().layout {
                Layout::Table => self.table.clone().into_any_element(),
                Layout::Board => self
                    .board
                    .clone()
                    .cached(StyleRefinement::default().size_full())
                    .into_any_element(),
                Layout::Progress => self
                    .progress
                    .clone()
                    .cached(StyleRefinement::default().size_full())
                    .into_any_element(),
            },
        }
    }
}

impl Render for TaskView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let wait = self.next_change.map(|at| at - now_ms());
        follow_labels(&mut self.clock, wait, cx, Self::labels_changed);
        let content = {
            let dashboard = self.dashboard.read(cx);
            let data = &dashboard.data;
            let down = match &data.link {
                Link::Down { reason, retrying } => {
                    Some((reason.as_str(), Down::of(*retrying, data.refused)))
                }
                _ => None,
            };
            main_content(
                data.loaded,
                down,
                data.tasks.len(),
                self.shown_ids.len(),
                &dashboard.filter,
                dashboard.state_filter,
            )
        };
        let loading = content == MainContent::Loading;
        // The table sits flush, the board scrolls sideways edge to edge and the progress pads
        // itself; the empty and error states keep the page margin.
        let padded = content != MainContent::Tasks;
        let body = self.render_body(content, cx);
        v_flex()
            .size_full()
            .min_h_0()
            .on_action(cx.listener(|this, _: &ShowTable, _, cx| this.set_layout(Layout::Table, cx)))
            .on_action(cx.listener(|this, _: &ShowBoard, _, cx| this.set_layout(Layout::Board, cx)))
            .on_action(cx.listener(|this, _: &ShowTasksProgress, _, cx| {
                this.set_layout(Layout::Progress, cx)
            }))
            .child(self.render_header(cx))
            .child(
                div()
                    .id("task-view-content")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .when(padded, |body| body.px_4().pb_4())
                    .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                        this.set_pointer_inside(*hovered, cx)
                    }))
                    .child(
                        Loading::new("tasks-loading", loading, SkeletonList::new(12, 28.))
                            .content(body),
                    ),
            )
    }
}
