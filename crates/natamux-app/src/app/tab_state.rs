//! What main shows for the open workspace (`changesTab`, `rememberTab`, `openChanges`,
//! `showChangesOf`, `openFile` and `closeFile` of the web): the terminals, or Changes, Docs or the
//! open file over them (T-0183: no tab bar; the panel's rail picks them). What the user picks is
//! kept per task in `view.json`, except the open file.

use ui::prelude::*;

use super::Dashboard;
use crate::app::tab_rules::shown_tab;
use crate::app::view_rules::{DetailsView, ShellRequest, WorkspaceTab, request_on_open};
use crate::app::view_state::DiffFlags;
use crate::files::draft_store::DraftStore;
pub use crate::files::open_files::{DocRequest, FileViews};
use crate::git::change_tree::FileViewMode;
use crate::workspaces::workspace_rules::{shown_after_remember, tab_to_open};

impl Dashboard {
    /// The screen the workspace of `task` opens on: its terminals while its agent works or
    /// waits, or when it is the open task, else the one the user used last in it.
    pub(super) fn tab_on_open(&self, id: &str) -> WorkspaceTab {
        if self.open_task.as_deref() == Some(id) {
            return WorkspaceTab::Terminal;
        }
        let saved = self.view.tab_of(id);
        let state = self.data.task(id).map(|task| task.state);
        state.map_or(WorkspaceTab::Terminal, |state| tab_to_open(state, saved))
    }

    /// The terminal request of a task that opens on `tab`. The open task again: its terminals
    /// show in place of what covered them, and take the focus as they do for another task.
    pub(super) fn shell_request_on_open(
        &self,
        id: &str,
        tab: WorkspaceTab,
    ) -> Option<ShellRequest> {
        let uncovers = tab == WorkspaceTab::Terminal && self.shown_workspace_tab() != tab;
        request_on_open(
            self.open_task.as_deref().filter(|_| !uncovers),
            self.shell_request.as_ref(),
            id,
        )
    }

    /// Mod+W: the active file closes, its draft stays. The other screens stay.
    pub fn close_open_file(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(path) = self.files.editor_file(id).map(String::from) {
            self.close_file(id, &path, cx);
        }
    }

    /// Close Others, or Close to the Right (`right_only`), of a tab's menu. A tab with unsaved
    /// text stays open, so nothing is asked.
    pub fn close_other_files(
        &mut self,
        id: &str,
        path: &str,
        right_only: bool,
        cx: &mut Context<Self>,
    ) {
        let drafts = DraftStore::global(cx);
        for other in self.files.others(id, path, right_only) {
            if drafts.read(cx).file(id, &other).is_none() {
                self.close_file(id, &other, cx);
            }
        }
    }

    /// Ctrl+Tab and Ctrl+Shift+Tab: the next or the previous file tab, while the editor shows.
    pub fn step_file_tab(&mut self, id: &str, forward: bool, cx: &mut Context<Self>) {
        if self.shown_workspace_tab() != WorkspaceTab::Editor {
            return;
        }
        if let Some(path) = self.files.step(id, forward).map(String::from) {
            self.open_file(id, &path, cx);
        }
    }

    /// Mod+Shift+T: opens the file closed last again. One that can no longer be read is
    /// skipped, and the one closed before it is tried.
    pub fn reopen_closed_file(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(path) = self.files.take_closed(id) else {
            return;
        };
        let Some(source) = self.source().cloned() else {
            return;
        };
        let answer = source.read_workspace_file(id, &path);
        let id = id.to_owned();
        cx.spawn(async move |this, cx| {
            let found = answer.await.is_ok();
            this.update(cx, |this, cx| {
                if found {
                    this.open_file(&id, &path, cx);
                } else {
                    this.reopen_closed_file(&id, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Key 1, Terminals, Esc, a pick in the Changes or Docs list, History's "N files not
    /// committed.": the open workspace shows `tab`, and its task remembers it. The editor needs
    /// an open file.
    pub fn pick_tab(&mut self, tab: WorkspaceTab, cx: &mut Context<Self>) {
        let Some(id) = self.open_task.clone() else {
            return;
        };
        if shown_tab(tab, self.files.editor_file(&id).is_some()) != tab {
            return;
        }
        self.workspace_tab =
            shown_after_remember(self.open_task.as_deref(), self.workspace_tab, &id, tab);
        self.update_view(cx, |view| view.remember_tab(&id, tab));
    }

    /// The task's terminals show one at a time, full size (T-0287).
    pub fn is_maximized(&self, id: &str) -> bool {
        self.view.is_maximized(id)
    }

    /// Maximize or restore: kept per task in `view.json`, until the user restores it.
    pub fn set_maximized(&mut self, id: &str, on: bool, cx: &mut Context<Self>) {
        if self.view.is_maximized(id) != on {
            self.update_view(cx, |view| view.set_maximized(id, on));
        }
    }

    /// The terminal the user last looked at in the task while it is maximized (T-0304).
    pub fn remembered_terminal(&self, id: &str) -> Option<String> {
        let name = self
            .view
            .terminal_of(id)
            .filter(|_| self.view.is_maximized(id));
        name.map(str::to_owned)
    }

    /// Keeps the terminal a maximized task shows in `view.json`, so the task opens on it again.
    /// Nothing on screen shows it, so the view is not drawn again.
    pub fn remember_terminal(&mut self, id: &str, name: &str, cx: &mut Context<Self>) {
        if self.view.terminal_of(id) != Some(name) {
            self.view.remember_terminal(id, name);
            self.save_view(cx);
        }
    }

    /// The count of files to commit in the open task's workspace, as the workspace last read
    /// it: the badge of the rail's Changes.
    pub fn open_changes_of(&self, id: &str) -> Option<usize> {
        self.open_changes
            .as_ref()
            .filter(|(task, _)| task == id)
            .map(|(_, count)| *count)
    }

    /// The workspace read the changes of `id`: draws the rail again when the count moved.
    pub fn set_open_changes(&mut self, id: &str, count: usize, cx: &mut Context<Self>) {
        if self.open_changes_of(id) != Some(count) {
            self.open_changes = Some((id.to_owned(), count));
            self.touch_view(cx);
        }
    }

    /// View changes and Commit… (`showChangesOf`): the task's workspace with the panel on
    /// Changes and the diff over main. With `commit`, the commit box drafts a message when it is
    /// empty, and takes the focus.
    pub fn open_changes(&mut self, id: &str, commit: bool, cx: &mut Context<Self>) {
        self.open(id, cx);
        if self.open_task.as_deref() != Some(id) {
            return;
        }
        self.show_view(DetailsView::Changes, cx);
        if commit {
            self.commit_request = Some(id.to_owned());
        }
        self.touch_view(cx);
    }

    /// The tab the open workspace shows: the editor tab is nothing without its file.
    pub fn shown_workspace_tab(&self) -> WorkspaceTab {
        let file_open = self
            .open_task
            .as_deref()
            .is_some_and(|id| self.files.editor_file(id).is_some());
        shown_tab(self.workspace_tab, file_open)
    }

    /// A file of the Files tab or a click on its tab (`openFile`): the task's workspace on the
    /// editor tab with it.
    pub fn open_file(&mut self, id: &str, path: &str, cx: &mut Context<Self>) {
        if self.open_task.as_deref() != Some(id) {
            self.open(id, cx);
        }
        if self.open_task.as_deref() != Some(id) {
            return;
        }
        self.workspace_tab = self.files.open(id, path);
        self.touch_view(cx);
    }

    /// Open in editor of the diff, and a file picked by name with a line: the file's editor
    /// with the cursor on `line` and `column` (1-based).
    pub fn open_file_at(
        &mut self,
        id: &str,
        path: &str,
        (line, column): (u32, Option<u32>),
        cx: &mut Context<Self>,
    ) {
        self.files.request_line(id, path, line, column);
        self.open_file(id, path, cx);
    }

    /// A match of a search: the file's editor selects `len` characters (columns in characters,
    /// from 1) from `line` and `column`, the line in the middle of the view.
    pub fn open_file_match(
        &mut self,
        id: &str,
        path: &str,
        line: u32,
        column: u32,
        len: u32,
        cx: &mut Context<Self>,
    ) {
        self.files.request_match(id, path, (line, column), len);
        self.open_file(id, path, cx);
    }

    /// The editor of the task's file takes the line, column and length it should go to, once.
    pub fn take_match_request(
        &mut self,
        id: &str,
        path: &str,
    ) -> Option<(u32, Option<u32>, Option<u32>)> {
        self.files.take_match_request(id, path)
    }

    /// `closeFile`: the file's tab closes. After the last one, back to the tab the user picked
    /// last in the workspace, or the terminal.
    pub fn close_file(&mut self, id: &str, path: &str, cx: &mut Context<Self>) {
        let shown = (self.open_task.as_deref() == Some(id)).then_some(self.workspace_tab);
        if let Some(tab) = self.files.close(id, path, shown, self.view.tab_of(id)) {
            self.workspace_tab = tab;
        }
        self.touch_view(cx);
    }

    /// The output chip of a stage card (`openStageFile`): the task's workspace with the panel on
    /// Docs and that file over main.
    pub fn open_stage_file(&mut self, id: &str, name: &str, cx: &mut Context<Self>) {
        self.open_doc(id, name, None, cx);
    }

    /// A comment on a stage file: the file shows as source with the cursor on `line`.
    pub fn open_stage_file_at(&mut self, id: &str, name: &str, line: u32, cx: &mut Context<Self>) {
        self.set_docs_source(true, cx);
        self.open_doc(id, name, Some(line), cx);
    }

    fn open_doc(&mut self, id: &str, name: &str, line: Option<u32>, cx: &mut Context<Self>) {
        if self.open_task.as_deref() != Some(id) {
            self.open(id, cx);
        }
        if self.open_task.as_deref() != Some(id) {
            return;
        }
        self.files.request_doc(id, name, line);
        self.show_view(DetailsView::Docs, cx);
        self.touch_view(cx);
    }

    /// The Docs tab takes the file picked for its task, and its line, once.
    pub fn take_doc_request(&mut self, id: &str) -> Option<DocRequest> {
        self.files.take_doc_request(id)
    }

    /// The Changes tab takes the Commit… request meant for its task, once.
    pub fn take_commit_request(&mut self, id: &str) -> bool {
        let ours = self.commit_request.as_deref() == Some(id);
        if ours {
            self.commit_request = None;
        }
        ours
    }

    /// A comment on the code in the list of Docs: Changes shows and goes to it.
    pub fn show_comment(&mut self, id: &str, comment: &str, cx: &mut Context<Self>) {
        self.comment_request = Some((id.to_owned(), comment.to_owned()));
        self.show_view(DetailsView::Changes, cx);
        self.touch_view(cx);
    }

    pub fn set_changes_view(&mut self, mode: FileViewMode, cx: &mut Context<Self>) {
        self.update_view(cx, |view| view.changes_view = mode);
    }

    pub fn set_files_width(&mut self, width: f32, cx: &mut Context<Self>) {
        self.update_view(cx, |view| view.set_files_width(width.round() as u32));
    }

    /// One of the diff toggles of the toolbar, kept for every workspace.
    pub fn set_diff_flags(&mut self, change: impl FnOnce(&mut DiffFlags), cx: &mut Context<Self>) {
        let before = self.view.diff.show_whitespace;
        self.update_view(cx, |view| change(&mut view.diff));
        // Every code view reads Show whitespace from the Appearance global.
        if self.view.diff.show_whitespace != before {
            crate::app::appearance::apply(&self.view, cx);
        }
    }

    /// Clean on save of the editor tab (Settings, Editor).
    pub fn toggle_clean_on_save(&mut self, cx: &mut Context<Self>) {
        self.update_view(cx, |view| view.clean_on_save = !view.clean_on_save);
    }

    /// Show root folder of the Files tab (Settings, Editor).
    pub fn toggle_show_root_folder(&mut self, cx: &mut Context<Self>) {
        self.update_view(cx, |view| view.show_root_folder = !view.show_root_folder);
    }
}
