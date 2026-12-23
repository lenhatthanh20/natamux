//! What the details panel shows (`useDashboardLayout.ts`, the details part of `view-store`): the
//! open workspace's task, else the selected one; open or closed as one flag for every task (a
//! Zed dock), and the picked tab. Both are kept in `view.json`.

use natamux_proto::tasks::task::Task;
use ui::prelude::*;

use super::Dashboard;
use crate::app::dock_badge::ask_for_badges;
use crate::app::notify_rules::turned_on;
use crate::app::tab_rules::{
    RailClick, WorkspaceTab, main_after_view, rail_click, shown_details_view,
};
use crate::app::view_rules::{DetailsView, details_view_for};
use crate::sidebar::sidebar_sort::SidebarSort;

/// What a key or a command asks the panel to do once it shows the task.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelRequest {
    /// `e` and Edit task of the "..." menu: the edit form.
    Edit,
    /// `stage.send-back`: the Send back dialog of the stage that waits.
    SendBack,
    /// The question count of a card: the row of the oldest question of the subtasks.
    Question,
}

impl Dashboard {
    /// The task the panel is about. None while the Agents grid is open.
    pub fn details_task(&self) -> Option<&Task> {
        if self.agents_open {
            return None;
        }
        let id = self.open_task.as_ref().or(self.selected.as_ref())?;
        self.data.task(id)
    }

    /// The panel sits beside the task's workspace (not over the list).
    pub fn details_beside_workspace(&self) -> bool {
        self.open_task.is_some()
            && self
                .details_task()
                .is_some_and(|task| task.workspace.is_some())
    }

    /// The dock shows when the flag is on, except over the Agents grid. With no task it shows
    /// an empty state.
    pub fn details_shown(&self) -> bool {
        self.view().details_open && !self.agents_open
    }

    /// The view shown. A remembered view the task cannot show shows Progress
    /// (`shown_details_view`).
    pub fn details_view_now(&self) -> DetailsView {
        let beside = self.details_beside_workspace();
        let view = details_view_for(self.view().details_view, beside);
        let has_workspace = self
            .details_task()
            .is_some_and(|task| task.workspace.is_some());
        shown_details_view(view, has_workspace, beside)
    }

    /// The open panel shows `view` beside the open workspace: Changes and Docs then draw their
    /// list there, and only the picked file over main (T-0183).
    pub fn panel_shows(&self, view: DetailsView) -> bool {
        self.details_shown() && self.details_beside_workspace() && self.details_view_now() == view
    }

    pub fn set_details_open(&mut self, open: bool, cx: &mut Context<Self>) {
        self.update_view(cx, |state| state.details_open = open);
    }

    /// Mod+Alt+B and the status bar toggle.
    pub fn toggle_details(&mut self, cx: &mut Context<Self>) {
        let open = self.view().details_open;
        self.set_details_open(!open, cx);
    }

    /// `i`: selects the row; the dock closes when it is open and already about that task.
    pub fn toggle_selected_details(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.selected.clone() else {
            return;
        };
        let about_it = self.details_task().is_some_and(|task| task.id == id);
        let close = about_it && self.details_shown();
        self.select(Some(id), cx);
        self.set_details_open(!close, cx);
    }

    /// A click on a row or a card, and Show details of a row menu (`chooseTask`).
    pub fn choose(&mut self, id: &str, cx: &mut Context<Self>) {
        self.select(Some(id.to_owned()), cx);
        self.set_details_open(true, cx);
    }

    pub fn set_details_view(&mut self, view: DetailsView, cx: &mut Context<Self>) {
        self.update_view(cx, |state| state.details_view = Some(view));
    }

    /// Keys 2 to 4 and the commands of a view: the panel opens on `view`; Changes and Docs also
    /// cover the terminals in main and Progress shows them again (`main_after_view`). History
    /// covers main at full width and closes the panel, which keeps its view: at 1024 px the
    /// docked panel leaves main 384 px, too narrow for the graph (T-0351).
    pub fn show_view(&mut self, view: DetailsView, cx: &mut Context<Self>) {
        if view == DetailsView::History {
            self.set_details_open(false, cx);
        } else {
            self.set_details_view(view, cx);
            self.set_details_open(true, cx);
        }
        let main = main_after_view(view, self.workspace_tab);
        if main != self.workspace_tab {
            self.pick_tab(main, cx);
        }
    }

    /// A click on a rail icon (`rail_click`): the picked view of an open panel closes it, and
    /// History over main shows the terminals again.
    pub fn rail_pick(&mut self, view: DetailsView, cx: &mut Context<Self>) {
        match rail_click(
            view,
            self.details_view_now(),
            self.details_shown(),
            self.shown_workspace_tab(),
        ) {
            RailClick::Close => self.set_details_open(false, cx),
            RailClick::Terminals => self.pick_tab(WorkspaceTab::Terminal, cx),
            RailClick::Show(view) => self.show_view(view, cx),
        }
    }

    /// Show in progress, Show progress and `progress.show` (`showProgress`): the panel on
    /// Progress and the terminals in main, as the rail's Progress (T-0357). The panel is about
    /// `details_task`, so `_id` only keeps the callers' shape.
    pub fn show_progress(&mut self, _id: &str, cx: &mut Context<Self>) {
        self.update_view(cx, |state| state.show_progress());
        let main = main_after_view(DetailsView::Progress, self.workspace_tab);
        if main != self.workspace_tab {
            self.pick_tab(main, cx);
        }
    }

    /// `files.show` and `showFiles`: the dock open on its Files tab.
    pub fn show_files(&mut self, _id: &str, cx: &mut Context<Self>) {
        self.update_view(cx, |state| state.show_files());
    }

    /// Opens the panel on the task and asks it to do `request` once it shows it.
    pub fn request_panel(&mut self, id: &str, request: PanelRequest, cx: &mut Context<Self>) {
        if request == PanelRequest::SendBack {
            self.set_details_view(DetailsView::Progress, cx);
        }
        if request == PanelRequest::Question {
            self.set_details_view(DetailsView::Details, cx);
            self.set_section("subtasks", true, cx);
        }
        self.set_details_open(true, cx);
        self.panel_request = Some((id.to_owned(), request));
        self.touch_view(cx);
    }

    /// The question count of a card: the task opens with its Details at the question. The answer
    /// box takes the focus, so no terminal may. In the open task, main stays as it is.
    pub fn show_question(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.open_task.as_deref() == Some(id) {
            self.close_settings(cx);
            self.select(Some(id.to_owned()), cx);
        } else {
            self.open(id, cx);
        }
        if let Some(request) = &mut self.shell_request {
            request.focus = false;
        }
        self.request_panel(id, PanelRequest::Question, cx);
    }

    /// The panel takes the request meant for its task, once.
    pub fn take_panel_request(&mut self, id: &str) -> Option<PanelRequest> {
        let ours = self
            .panel_request
            .as_ref()
            .is_some_and(|(task, _)| task == id);
        ours.then(|| self.panel_request.take().map(|(_, request)| request))
            .flatten()
    }

    pub fn set_details_width(&mut self, width: f32, cx: &mut Context<Self>) {
        self.update_widths(cx, |state| state.set_details_width(width));
    }

    pub fn set_section(&mut self, id: &str, open: bool, cx: &mut Context<Self>) {
        self.update_view(cx, |state| state.set_section(id, open));
    }

    pub fn toggle_sidebar_ids(&mut self, cx: &mut Context<Self>) {
        self.update_view(cx, |state| state.sidebar_ids = !state.sidebar_ids);
    }

    pub fn set_sidebar_sort(&mut self, sort: SidebarSort, cx: &mut Context<Self>) {
        self.update_view(cx, |state| state.sidebar_sort = sort);
    }

    pub fn toggle_notify(&mut self, cx: &mut Context<Self>) {
        self.update_view(cx, |state| state.notify = !state.notify);
        if self.view().notify {
            // Before GPUI's own request, so the prompt grants the Dock badge too.
            ask_for_badges();
            cx.show_system_notification(turned_on());
        }
    }

    pub fn toggle_notify_always(&mut self, cx: &mut Context<Self>) {
        self.update_view(cx, |state| state.notify_always = !state.notify_always);
    }

    pub fn toggle_menu_bar(&mut self, cx: &mut Context<Self>) {
        self.update_view(cx, |state| state.menu_bar = !state.menu_bar);
    }

    pub fn toggle_keep_awake(&mut self, cx: &mut Context<Self>) {
        self.update_view(cx, |state| state.keep_awake = !state.keep_awake);
    }

    pub fn toggle_notify_background_results(&mut self, cx: &mut Context<Self>) {
        self.update_view(cx, |state| {
            state.notify_background_results = !state.notify_background_results
        });
    }

    /// The user's own command for a ring (`app/notify_command.rs`); empty: none.
    pub fn set_notify_command(&mut self, command: String, cx: &mut Context<Self>) {
        self.update_view(cx, |state| state.notify_command = command);
    }

    /// 0 turns the flag off (`tasks/task_quiet.rs`).
    pub fn set_flag_background_after_minutes(&mut self, minutes: u32, cx: &mut Context<Self>) {
        self.update_view(cx, |state| state.flag_background_after_minutes = minutes);
    }
}
