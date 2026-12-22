//! The tree of workspaces in the sidebar (docs/ui-spec.md 4.9, `WorkspaceList.tsx`). The whole
//! tree is one tab stop: arrows, Home and End move, Left and Right fold and unfold, Enter opens,
//! F2 renames, Shift+F10 opens the row menu, Delete asks to remove the workspace, and letters jump
//! to a row by title. What it shows comes from `tree_model`; `workspace_row` and `project_header`
//! draw the lines.

use gpui::{
    Entity, FocusHandle, Focusable, ListAlignment, ListState, Pixels, Point, Subscription, list,
};
use natamux_proto::tasks::task::TaskState;
use ui::prelude::*;

use crate::app::clock::follow_labels;
use crate::app::dashboard::{Dashboard, TerminalReader};
use crate::app::dashboard_data::Seen;
use crate::app::shortcuts::{
    Back, CollapseRow, ExpandRow, OpenRowMenu, OpenSelected, RemoveRow, RenameRow, SelectFirst,
    SelectLast, SelectNext, SelectPrevious,
};
use crate::sidebar::snapshot_memo::{SnapshotKey, SnapshotMemo};
use crate::sidebar::tree_entries::{EntryAction, TreeKey, move_target, tree_key};
use crate::sidebar::tree_lines::{
    Centre, Heights, LinesChange, OVERDRAW, centre_step, changed_lines, follow, stop_on_open,
};
use crate::sidebar::tree_model::{TreeInput, TreeModel};
use crate::sidebar::tree_rename::Rename;
use crate::sidebar::workspace_groups::{Hold, held_id, held_state, next_hold};

/// shortcut: ages use UTC for dates a week old or more; pass the local offset once the app has a
/// helper for it.
pub(super) const OFFSET_MINUTES: i32 = 0;

pub(super) use crate::app::clock::now_ms;
pub(super) use crate::sidebar::snapshot_memo::Snapshot;

pub struct WorkspaceTree {
    pub(super) dashboard: Entity<Dashboard>,
    pub(super) focus: FocusHandle,
    /// The lines of the tree: only the ones on screen are laid out.
    pub(super) list: ListState,
    /// What the rows read this frame besides the lines.
    pub(super) shown: Option<Snapshot>,
    /// Tells whether `shown` still matches what the rows read.
    memo: SnapshotMemo,
    /// The row with the tree's tab stop, by entry key.
    pub(super) active: Option<String>,
    /// The task that just opened: the next build gives its card the tab stop.
    opened: Option<String>,
    /// The next build shows the open task's card (a notification click, T-0444).
    reveal: bool,
    /// The steps left to show that card.
    centre: Option<Centre>,
    hold: Hold,
    pub(super) rename: Option<Rename>,
    /// The project header a dragged project is over, and which half.
    pub(super) project_target: Option<(String, crate::stages::editor_moves::Side)>,
    /// The word typed for type-ahead, and when its last letter came.
    pub(super) typed: (String, i64),
    /// The tree as last drawn, for keys and menus.
    pub(super) model: Option<TreeModel>,
    /// The model was built after the dashboard's last change.
    model_fresh: bool,
    /// The dashboard parts the tree last followed.
    seen: Seen,
    heights: Heights,
    #[cfg(test)]
    pub(super) builds: usize,
    #[cfg(test)]
    pub(super) draws: usize,
    /// Builds that kept the groups (`TreeModel::patch`).
    #[cfg(test)]
    pub(super) patches: usize,
    _observe: Subscription,
    /// Focus in and out of the tree draws it again: the ring is read in `snapshot`.
    pub(super) focus_watch: Option<[Subscription; 2]>,
    /// Draws the tree again when the next age label changes; only while the window has focus.
    clock: Option<gpui::Task<()>>,
}

impl WorkspaceTree {
    pub fn new(dashboard: Entity<Dashboard>, cx: &mut Context<Self>) -> Self {
        let observe = Dashboard::observe(&dashboard, cx, |tree, dashboard, cx| {
            let model = tree.model.as_ref();
            let data = dashboard.read(cx);
            let news = follow(&mut tree.heights, &mut tree.seen, data, &tree.list, model);
            if news.build || news.opened.is_some() || news.reveal {
                tree.model_fresh = false;
            }
            if news.opened.is_some() {
                tree.opened = news.opened;
            }
            tree.reveal |= news.reveal;
            if news.draw || news.reveal || tree.opened.is_some() {
                tree.memo.invalidate();
                cx.notify();
            }
        });
        WorkspaceTree {
            dashboard,
            focus: cx.focus_handle(),
            list: ListState::new(0, ListAlignment::Top, px(OVERDRAW)),
            shown: None,
            memo: SnapshotMemo::default(),
            active: None,
            opened: None,
            reveal: false,
            centre: None,
            hold: Hold::default(),
            rename: None,
            project_target: None,
            typed: (String::new(), 0),
            model: None,
            model_fresh: false,
            seen: Seen::default(),
            heights: Heights::default(),
            #[cfg(test)]
            builds: 0,
            #[cfg(test)]
            draws: 0,
            #[cfg(test)]
            patches: 0,
            _observe: observe,
            focus_watch: None,
            clock: None,
        }
    }

    /// The list of the tree, for `--gate2`.
    pub fn list_state(&self) -> &ListState {
        &self.list
    }

    /// The row with the tab stop: the one last focused, else the open task, else the first row.
    fn stop(&self, current: Option<&str>) -> Option<String> {
        let model = self.model.as_ref()?;
        let preferred = current.map(|id| format!("task:{id}"));
        [self.active.clone(), preferred]
            .into_iter()
            .flatten()
            .find(|key| model.entry_position(key).is_some())
            .or_else(|| model.entries.first().map(|entry| entry.key.clone()))
    }

    pub(super) fn current_stop(&self, cx: &App) -> Option<String> {
        self.stop(self.dashboard.read(cx).open_task.as_deref())
    }

    fn line_index(&self, key: &str) -> Option<usize> {
        self.model.as_ref()?.line_of(key)
    }

    /// Where a menu opened by the keyboard goes: under the row.
    pub(super) fn row_corner(&self, key: &str) -> Point<Pixels> {
        self.line_index(key)
            .and_then(|index| self.list.bounds_for_item(index))
            .map_or_else(
                || self.list.viewport_bounds().origin,
                |bounds| bounds.bottom_left(),
            )
    }

    /// Puts the roving focus on a task's row, for the row menu shot.
    pub fn focus_task(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_key(format!("task:{id}"), window, cx);
    }

    pub(super) fn focus_key(&mut self, key: String, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.line_index(&key) {
            self.list.scroll_to_reveal_item(index);
        }
        self.active = Some(key);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn move_by(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(stop) = self.current_stop(cx) else {
            return;
        };
        let Some(model) = self.model.as_ref() else {
            return;
        };
        let index = model.entry_position(&stop).unwrap_or(0);
        let next = move_target(key, index, model.entries.len(), false)
            .and_then(|next| model.entries.get(next))
            .map(|entry| entry.key.clone());
        if let Some(next) = next {
            self.focus_key(next, window, cx);
        }
    }

    fn select_next(&mut self, _: &SelectNext, window: &mut Window, cx: &mut Context<Self>) {
        self.move_by("ArrowDown", window, cx);
    }

    fn select_previous(&mut self, _: &SelectPrevious, window: &mut Window, cx: &mut Context<Self>) {
        self.move_by("ArrowUp", window, cx);
    }

    fn select_first(&mut self, _: &SelectFirst, window: &mut Window, cx: &mut Context<Self>) {
        self.move_by("Home", window, cx);
    }

    fn select_last(&mut self, _: &SelectLast, window: &mut Window, cx: &mut Context<Self>) {
        self.move_by("End", window, cx);
    }

    pub(super) fn run_entry(&mut self, action: EntryAction, cx: &mut Context<Self>) {
        self.dashboard.update(cx, |dashboard, cx| match action {
            EntryAction::OpenTask(id) => dashboard.open(&id, cx),
            EntryAction::SetFold { key, open } => dashboard.set_fold(&key, open, cx),
        });
    }

    /// Enter: a task opens, a group or "N finished" folds, a terminal row opens its task.
    pub(super) fn activate(&mut self, key: &str, cx: &mut Context<Self>) {
        if let Some(id) = key.strip_prefix("task:") {
            self.run_entry(EntryAction::OpenTask(id.to_owned()), cx);
        } else if let Some(rest) = key.strip_prefix("agent:") {
            let task_id = rest.split_once(':').map_or(rest, |(id, _)| id).to_owned();
            let shell = self.model.as_ref().and_then(|model| {
                let row = model
                    .rows_of(&task_id)
                    .iter()
                    .find(|row| format!("agent:{task_id}:{}", row.key) == key)?;
                row.shell.clone()
            });
            self.dashboard.update(cx, |dashboard, cx| {
                dashboard.open_shell(&task_id, shell, cx)
            });
        } else {
            let toggle = self.model.as_ref().and_then(|model| {
                let entry = model.entries.get(model.entry_position(key)?)?;
                entry.toggle.clone()
            });
            if let Some(toggle) = toggle {
                self.run_entry(toggle, cx);
            }
        }
    }

    /// The Answer button: the workspace on the terminal whose agent asked, else the first agent
    /// terminal.
    pub(super) fn answer(&mut self, task_id: &str, cx: &mut Context<Self>) {
        let shell = self.model.as_ref().and_then(|model| {
            let rows = model.rows_of(task_id);
            let asking = rows
                .iter()
                .find(|row| row.state == Some(TaskState::NeedsInput))?;
            asking.shell.clone()
        });
        self.dashboard
            .update(cx, |dashboard, cx| dashboard.open_shell(task_id, shell, cx));
    }

    fn open_selected(&mut self, _: &OpenSelected, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(stop) = self.current_stop(cx) {
            self.activate(&stop, cx);
        }
    }

    fn fold_key(&mut self, event_key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(stop) = self.current_stop(cx) else {
            return;
        };
        let entries = self.model.as_ref().map_or(&[][..], |model| &model.entries);
        match tree_key(event_key, &stop, entries) {
            TreeKey::Toggle(action) => self.run_entry(action, cx),
            TreeKey::Focus(key) => self.focus_key(key, window, cx),
            TreeKey::Handled | TreeKey::Ignored => {}
        }
    }

    fn collapse(&mut self, _: &CollapseRow, window: &mut Window, cx: &mut Context<Self>) {
        self.fold_key("ArrowLeft", window, cx);
    }

    fn expand(&mut self, _: &ExpandRow, window: &mut Window, cx: &mut Context<Self>) {
        self.fold_key("ArrowRight", window, cx);
    }

    fn rename_selected(&mut self, _: &RenameRow, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.current_stop(cx).and_then(|key| task_of(&key)) {
            self.start_rename(&id, window, cx);
        }
    }

    fn menu_selected(&mut self, _: &OpenRowMenu, window: &mut Window, cx: &mut Context<Self>) {
        let Some(stop) = self.current_stop(cx) else {
            return;
        };
        let corner = self.row_corner(&stop);
        if let Some(id) = task_of(&stop) {
            self.open_row_menu(&id, corner, window, cx);
        } else if let Some(repo) = stop.strip_prefix("repo:") {
            self.open_project_menu(repo, corner, window, cx);
        }
    }

    fn remove_selected(&mut self, _: &RemoveRow, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.current_stop(cx).and_then(|key| task_of(&key)) {
            self.remove_workspace(&id, window, cx);
        }
    }

    /// The tree of the dashboard as it is now. It is built again only after the dashboard
    /// changed: the beat of a running glyph and the age clock draw the same tree.
    pub(super) fn build_model(&mut self, cx: &App) {
        if self.model_fresh && self.model.is_some() {
            return;
        }
        #[cfg(test)]
        {
            self.builds += 1;
        }
        let dashboard = self.dashboard.read(cx);
        let data = &dashboard.data;
        let view = dashboard.view();
        let current = dashboard.open_task.as_deref();
        self.hold = next_hold(&self.hold, current, &data.tasks);
        let input = TreeInput {
            repos: &data.repos,
            tasks: &data.tasks,
            filter: &dashboard.filter,
            current_id: current,
            held_id: held_id(&self.hold),
            held_state: held_state(&self.hold),
            pinned: &view.pinned,
            sort: view.sidebar_sort,
            folds: &view.folds,
            terminals: &data.terminals,
        };
        // A switch or an event of one task keeps the groups (T-0438 B-S1, B-S2).
        let patched = self.model.as_ref().and_then(|old| old.patch(&input));
        #[cfg(test)]
        {
            self.patches += usize::from(patched.is_some());
        }
        let model = patched.unwrap_or_else(|| TreeModel::build(&input));
        dashboard.show_terminals(TerminalReader::Sidebar, model.reads_terminals.clone());
        let old = self.model.as_ref().map_or(&[][..], |old| &old.lines);
        // A fold or a new task changes the lines: the list keeps the row at its top. Lines
        // that stayed keep their measured heights.
        let top = self.list.logical_scroll_top();
        match changed_lines(old, &model.lines) {
            LinesChange::Same => {}
            LinesChange::Range(range) => self.list.splice(range.clone(), range.len()),
            LinesChange::Count => self.list.reset(model.lines.len()),
        }
        self.list.scroll_to(top);
        self.active = stop_on_open(&model, self.opened.take(), self.active.take());
        if std::mem::take(&mut self.reveal) {
            self.centre = current
                .and_then(|id| model.line_of(&format!("task:{id}")))
                .map(Centre::Check);
        }
        self.model = Some(model);
        self.model_fresh = true;
        self.clock = None;
    }

    /// Draws the tree again when the soonest time label changes (`follow_labels`).
    fn follow_clock(&mut self, now: i64, cx: &mut Context<Self>) {
        // A running clock needs no new wait, and the wait walks every task line: skip it.
        if self.clock.is_some() && crate::components::motion::window_active(cx) {
            return;
        }
        let attention = self.dashboard.read(cx).attention(now);
        let wait = self
            .model
            .as_ref()
            .and_then(|model| model.next_label_change_ms(attention));
        follow_labels(&mut self.clock, wait, cx, Self::on_clock);
    }

    /// An age label or the quiet state may have changed: read the rows again.
    fn on_clock(&mut self, cx: &mut Context<Self>) {
        self.clock = None;
        self.memo.invalidate();
        cx.notify();
    }
}

/// The task id of a task row's key.
pub(super) fn task_of(key: &str) -> Option<String> {
    key.strip_prefix("task:").map(str::to_owned)
}

impl Focusable for WorkspaceTree {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for WorkspaceTree {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        {
            self.draws += 1;
        }
        self.watch_focus(window, cx);
        // Before the build: the step reads where the last frame laid the card out.
        if let Some(centre) = self.centre.take() {
            self.centre = centre_step(&self.list, centre);
        }
        let key = SnapshotKey {
            window_active: window.is_window_active(),
            focused: self.focus.contains_focused(window, cx),
        };
        if self.shown.is_none() || !self.memo.is_fresh(&key) {
            let snapshot = self.snapshot(window, cx);
            self.shown = Some(snapshot);
            self.memo.built(key);
        }
        // Read at each draw, not kept in the memo key: a switch or a key move then costs no
        // snapshot (T-0438 B-S1).
        let current = self.dashboard.read(cx).open_task.clone();
        let stop = self.stop(current.as_deref());
        if let Some(shown) = self.shown.as_mut() {
            shown.current = current;
            shown.stop = stop;
        }
        self.follow_clock(now_ms(), cx);
        if self.centre.is_some() {
            cx.defer_in(window, |_, _, cx| cx.notify());
        }
        let rows = cx.processor(|tree, index: usize, _, cx| tree.render_line(index, cx));
        // Bindings of lists stay off while the rename field takes keys.
        let context = if self.rename.is_some() {
            "NatamuxList WorkspaceTree editing"
        } else {
            "NatamuxList WorkspaceTree not_editing"
        };
        v_flex()
            .id("workspace-tree")
            .key_context(context)
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_previous))
            .on_action(cx.listener(Self::select_first))
            .on_action(cx.listener(Self::select_last))
            .on_action(cx.listener(Self::open_selected))
            .on_action(cx.listener(Self::collapse))
            .on_action(cx.listener(Self::expand))
            .on_action(cx.listener(Self::rename_selected))
            .on_action(cx.listener(Self::menu_selected))
            .on_action(cx.listener(Self::remove_selected))
            .on_action(cx.listener(|tree, _: &Back, window, cx| {
                if tree.rename.is_some() {
                    tree.finish_rename(false, true, window, cx);
                } else {
                    cx.propagate();
                }
            }))
            .on_key_down(cx.listener(Self::type_ahead))
            .size_full()
            .min_h_0()
            // Here, not on the list: a list keeps only its top and bottom padding.
            .px(rems_from_px(10.0_f32))
            .child(list(self.list.clone(), rows).size_full().pb_3())
    }
}

#[cfg(test)]
#[path = "workspace_tree_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "workspace_tree_patch_tests.rs"]
mod patch_tests;

#[cfg(test)]
#[path = "workspace_tree_scroll_tests.rs"]
mod scroll_tests;
