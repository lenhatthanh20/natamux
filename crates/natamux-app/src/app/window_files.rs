//! The keys and menu items of screen 6 that act on the open workspace: the Docs tab, the open
//! file, the files of the worktree. And quitting, which always asks first: a slipped Mod+Q would
//! end every agent. With edits not saved it names them, as the browser does before it closes a
//! page with a draft (`useWarnOnUnsavedFiles`). Restart to Update names the running tasks and
//! those edits, and else does not ask.

use std::sync::Arc;

use natamux_proto::tasks::task::{Task, TaskState};
use ui::prelude::*;

use super::{Root, Tool};
use crate::app::shortcuts::{
    CloseTab, FindInFiles, NextFileTab, OpenFileByName, PreviousFileTab, Quit, ReopenClosedFile,
    ReplaceInFiles, ShowDocsTab, ShowOpenFile, ShowWorktreeFiles,
};
use crate::app::view_rules::{DetailsView, WorkspaceTab};
use crate::components::confirm::Confirm;
use crate::files::draft_store::DraftStore;
use crate::files::file_drafts::QuitQuestion;
use crate::files::file_picker::open_file_picker;
use crate::files::file_search::{SearchMode, open_file_search};
use crate::git::code_target::FindTarget;
use crate::sidebar::sidebar_tree::lane_state;

impl Root {
    pub(super) fn show_docs_tab(
        &mut self,
        _: &ShowDocsTab,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_view(DetailsView::Docs, cx);
    }

    /// Does nothing while no file is open (`pick_tab` refuses the editor tab then).
    pub(super) fn show_open_file(
        &mut self,
        _: &ShowOpenFile,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_tab(WorkspaceTab::Editor, cx);
    }

    /// Mod+W: closes the open file of the open workspace. The other screens stay.
    pub(super) fn close_tab(&mut self, _: &CloseTab, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.open_workspace_task(cx) {
            self.dashboard
                .update(cx, |dashboard, cx| dashboard.close_open_file(&id, cx));
        }
    }

    pub(super) fn next_file_tab(
        &mut self,
        _: &NextFileTab,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_file_tab(true, cx);
    }

    pub(super) fn previous_file_tab(
        &mut self,
        _: &PreviousFileTab,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_file_tab(false, cx);
    }

    fn step_file_tab(&mut self, forward: bool, cx: &mut Context<Self>) {
        if let Some(id) = self.open_workspace_task(cx) {
            self.dashboard.update(cx, |dashboard, cx| {
                dashboard.step_file_tab(&id, forward, cx)
            });
        }
    }

    /// Mod+Shift+T: the file of the open workspace that closed last.
    pub(super) fn reopen_closed_file(
        &mut self,
        _: &ReopenClosedFile,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = self.open_workspace_task(cx) {
            self.dashboard
                .update(cx, |dashboard, cx| dashboard.reopen_closed_file(&id, cx));
        }
    }

    /// Mod+P: the files of the open workspace, by name.
    pub(super) fn open_file_by_name(
        &mut self,
        _: &OpenFileByName,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = self.open_workspace_task(cx) {
            open_file_picker(&self.dashboard, &id, window, cx);
        }
    }

    /// Mod+Shift+F: Find in Files in the open workspace (T-0432).
    pub(super) fn find_in_files(
        &mut self,
        _: &FindInFiles,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_search(SearchMode::Find, window, cx);
    }

    /// Mod+Shift+H: the same dialog with the replace field.
    pub(super) fn replace_in_files(
        &mut self,
        _: &ReplaceInFiles,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_search(SearchMode::Replace, window, cx);
    }

    fn open_search(&mut self, mode: SearchMode, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.open_workspace_task(cx) {
            let term = self.editor_selection(window, cx);
            open_file_search(&self.dashboard, &id, mode, None, term, window, cx);
        }
    }

    /// The one-line selection of the focused editor tab or diff side, as the editor find bar
    /// takes it.
    fn editor_selection(&self, window: &Window, cx: &mut Context<Self>) -> Option<String> {
        let views: Vec<_> = self
            .workspace_view()
            .read(cx)
            .file_editors()
            .iter()
            .filter_map(|editor| editor.read(cx).body().cloned())
            .map(|body| body.read(cx).view().clone())
            .collect();
        let focused = views.into_iter().find(|view| {
            let handle = FindTarget::focus_handle(view, cx);
            handle.contains_focused(window, cx)
        });
        if let Some(focused) = focused {
            return FindTarget::one_line_selection(&focused, cx);
        }
        let changes = self.workspace_view().read(cx).changes_view().clone();
        let side = changes.read(cx).focused_diff_side(window, cx)?;
        FindTarget::one_line_selection(&side, cx)
    }

    pub(super) fn show_worktree_files(
        &mut self,
        _: &ShowWorktreeFiles,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = self.open_workspace_task(cx) {
            self.dashboard
                .update(cx, |dashboard, cx| dashboard.show_files(&id, cx));
        }
    }

    /// Mod+Q, the menu and the palette: asks first.
    pub(super) fn quit_app(&mut self, _: &Quit, window: &mut Window, cx: &mut Context<Self>) {
        if !self.ask_before_quit(window, cx) {
            cx.quit();
        }
    }

    /// The window's close button. With a bench running the window quits the app instead:
    /// closing drops Root before an app quit runs its handlers, and the bench must stop first.
    pub(super) fn window_may_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.ask_before_quit(window, cx) {
            return false;
        }
        let bench_runs = matches!(self.tool, Tool::Bench(_));
        if bench_runs {
            cx.quit();
        }
        !bench_runs
    }

    /// Opens the question; true when it did. A tool run (bench, IME check) has no person to
    /// ask, so it asks only when there are edits to lose.
    fn ask_before_quit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let plain = matches!(self.tool, Tool::None);
        let drafts = DraftStore::global(cx).read(cx).quit_question();
        let Some(text) = quit_text(drafts, plain) else {
            return false;
        };
        ask(text, window, cx, |_, cx| cx.quit());
        true
    }

    /// Opens the question of Restart to Update; true when it did.
    pub(super) fn ask_before_restart(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        after: impl Fn(&mut Window, &mut App) + 'static,
    ) -> bool {
        let drafts = DraftStore::global(cx).read(cx).quit_question();
        let Some(text) = restart_text(drafts, &self.dashboard.read(cx).data.tasks) else {
            return false;
        };
        ask(text, window, cx, after);
        true
    }
}

fn ask(
    text: QuitText,
    window: &mut Window,
    cx: &mut App,
    after: impl Fn(&mut Window, &mut App) + 'static,
) {
    let confirm = Confirm::new(text.title, text.description, text.confirm, after).rows(text.rows);
    window.defer(cx, move |window, cx| confirm.open(window, cx));
}

/// What the quit question says.
#[derive(Debug, PartialEq)]
struct QuitText {
    title: SharedString,
    description: SharedString,
    /// The label of the main button.
    confirm: &'static str,
    /// (task, path) of each draft, or (task, title) of each task that a restart cuts off.
    rows: Vec<(SharedString, SharedString)>,
}

const PLAIN_QUIT: &str =
    "Every agent and terminal stops. They come back the next time you open Natamux.";

/// None when quitting needs no question.
fn quit_text(drafts: Option<QuitQuestion>, plain: bool) -> Option<QuitText> {
    let Some(question) = drafts else {
        return plain.then(|| QuitText {
            title: "Quit Natamux?".into(),
            description: PLAIN_QUIT.into(),
            confirm: "Quit",
            rows: Vec::new(),
        });
    };
    let rows = question
        .rows
        .iter()
        .map(|row| match row.split_once(" \u{b7} ") {
            Some((task, path)) => (task.to_owned().into(), path.to_owned().into()),
            None => (SharedString::default(), row.clone().into()),
        })
        .collect();
    Some(QuitText {
        title: question.title.into(),
        description: "These edits are not saved. Quitting drops them.".into(),
        confirm: "Quit",
        rows,
    })
}

/// What Restart to Update asks. None when it cuts off no agent and drops no edit.
fn restart_text(drafts: Option<QuitQuestion>, tasks: &[Arc<Task>]) -> Option<QuitText> {
    let edits = quit_text(drafts, false).map(|text| text.rows);
    let running: Vec<(SharedString, SharedString)> = tasks
        .iter()
        .filter(|task| is_at_work(task))
        .map(|task| (task.id.clone().into(), task.title.clone().into()))
        .collect();
    let (title, description) = match (&edits, running.is_empty()) {
        (None, true) => return None,
        (None, false) => (
            "Restart to update?",
            "These tasks are running. Restarting stops their agents, and a turn that is cut off \
             does not go on by itself.",
        ),
        (Some(_), true) => (
            "Restart and drop your changes?",
            "These edits are not saved. Restarting drops them.",
        ),
        (Some(_), false) => (
            "Restart and drop your changes?",
            "These edits are not saved and these tasks are running. Restarting drops the edits \
             and stops the agents.",
        ),
    };
    let mut rows = edits.unwrap_or_default();
    rows.extend(running);
    Some(QuitText {
        title: title.into(),
        description: description.into(),
        confirm: "Restart now",
        rows,
    })
}

/// An agent of the task may be in a turn: the task or one of its parallel stages runs, or it
/// waits for background work, which also shows while another stage needs the user.
fn is_at_work(task: &Task) -> bool {
    let running = Some(TaskState::Running);
    !task.state.is_finished()
        && (task.state == TaskState::Running
            || task.background_since.is_some()
            || task
                .lanes
                .keys()
                .any(|stage| lane_state(task, stage) == running))
}

#[cfg(test)]
#[path = "window_files_tests.rs"]
mod tests;
