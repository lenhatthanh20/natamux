//! The files open in the editor screen and the stage file the Docs tab should pick, while the
//! app runs (`editorFileByTask`, `openFile`, `closeFile` and the `open-doc` event of the web).
//! Each task keeps its open files as tabs, in the order they opened, one of them active (T-0220).
//! The files closed last are kept too, for Reopen (T-0402).

use std::sync::Arc;

use crate::app::view_rules::WorkspaceTab;
use crate::git::change_rules::split_path;

struct OpenFiles {
    task_id: String,
    paths: Vec<String>,
    active: String,
}

/// How many closed files a task keeps for Reopen.
const CLOSED_KEPT: usize = 10;

/// The task, the path, the line, the column and the length of a go-to request.
type LineRequest = (String, String, u32, Option<u32>, Option<u32>);

/// A stage file to show, and the line (1-based) to go to.
pub type DocRequest = (String, Option<u32>);

#[derive(Default)]
pub struct FileViews {
    editor: Vec<OpenFiles>,
    doc_request: Option<(String, DocRequest)>,
    /// The task and path of each closed file, the one closed last at the end.
    closed: Vec<(String, String)>,
    /// The line and column (1-based) the editor of a task's file should go to, once, and how
    /// many characters to select from there.
    line_request: Option<LineRequest>,
    /// The files of each task's worktree for Open a file by name, kept until the workspace
    /// changes.
    file_lists: Vec<(String, Arc<Vec<String>>)>,
    /// Goes up with each change of a workspace: a list read before it is not kept.
    list_changes: u64,
}

impl FileViews {
    fn of(&self, task_id: &str) -> Option<&OpenFiles> {
        self.editor.iter().find(|open| open.task_id == task_id)
    }

    /// The active file of the task: the one the editor shows.
    pub fn editor_file(&self, task_id: &str) -> Option<&str> {
        self.of(task_id).map(|open| open.active.as_str())
    }

    /// The open files of the task, in the order of their tabs.
    pub fn editor_files(&self, task_id: &str) -> &[String] {
        self.of(task_id).map_or(&[], |open| open.paths.as_slice())
    }

    /// `openFile`: the file is active, with a new tab at the end when it was not open; the
    /// task's workspace shows the editor tab.
    pub fn open(&mut self, task_id: &str, path: &str) -> WorkspaceTab {
        match self.editor.iter_mut().find(|open| open.task_id == task_id) {
            Some(open) => {
                if !open.paths.iter().any(|known| known == path) {
                    open.paths.push(path.to_owned());
                }
                open.active = path.to_owned();
            }
            None => self.editor.push(OpenFiles {
                task_id: task_id.to_owned(),
                paths: vec![path.to_owned()],
                active: path.to_owned(),
            }),
        }
        WorkspaceTab::Editor
    }

    /// `closeFile`: the file's tab closes. The active one hands over to the tab now at its place,
    /// else the one before. When the last tab closed, `shown` is the tab of the task's open
    /// workspace (None: it is not open) and `remembered` the tab the user picked last in it;
    /// gives the tab to show instead: the picked one, or the terminal.
    pub fn close(
        &mut self,
        task_id: &str,
        path: &str,
        shown: Option<WorkspaceTab>,
        remembered: Option<WorkspaceTab>,
    ) -> Option<WorkspaceTab> {
        let at = self
            .editor
            .iter()
            .position(|open| open.task_id == task_id)?;
        let open = &mut self.editor[at];
        let index = open.paths.iter().position(|known| known == path)?;
        open.paths.remove(index);
        remember_closed(&mut self.closed, task_id, path);
        if open.active == path {
            let next = index.min(open.paths.len().saturating_sub(1));
            if let Some(next) = open.paths.get(next).cloned() {
                open.active = next;
            }
        }
        if !open.paths.is_empty() {
            return None;
        }
        self.editor.remove(at);
        (shown == Some(WorkspaceTab::Editor)).then(|| remembered.unwrap_or(WorkspaceTab::Terminal))
    }

    /// The tabs that Close Others, or Close to the Right (`right_only`), closes for the tab of
    /// `path`.
    pub fn others(&self, task_id: &str, path: &str, right_only: bool) -> Vec<String> {
        let paths = self.editor_files(task_id);
        let Some(at) = paths.iter().position(|known| known == path) else {
            return Vec::new();
        };
        let closes = |index: usize| if right_only { index > at } else { index != at };
        paths
            .iter()
            .enumerate()
            .filter(|(index, _)| closes(*index))
            .map(|(_, path)| path.clone())
            .collect()
    }

    /// The tab after the active one (`forward`) or before it, around the ends. None with fewer
    /// than two tabs.
    pub fn step(&self, task_id: &str, forward: bool) -> Option<&str> {
        let open = self.of(task_id)?;
        let count = open.paths.len();
        if count < 2 {
            return None;
        }
        let at = open.paths.iter().position(|path| *path == open.active)?;
        let next = if forward {
            (at + 1) % count
        } else {
            (at + count - 1) % count
        };
        open.paths.get(next).map(String::as_str)
    }

    /// Takes the file of the task that closed last and is not open again.
    pub fn take_closed(&mut self, task_id: &str) -> Option<String> {
        loop {
            let at = self.closed.iter().rposition(|(task, _)| task == task_id)?;
            let (_, path) = self.closed.remove(at);
            if !self.editor_files(task_id).contains(&path) {
                return Some(path);
            }
        }
    }

    /// The closed files of the task that are not open again, the one closed last first.
    pub fn closed_files(&self, task_id: &str) -> Vec<&str> {
        let open = self.editor_files(task_id);
        self.closed
            .iter()
            .rev()
            .filter(|(task, path)| task == task_id && !open.contains(path))
            .map(|(_, path)| path.as_str())
            .collect()
    }

    /// The kept file list of the task's worktree.
    pub fn file_list(&self, task_id: &str) -> Option<Arc<Vec<String>>> {
        let kept = self.file_lists.iter().find(|(task, _)| task == task_id);
        kept.map(|(_, list)| list.clone())
    }

    /// The mark a read of a file list starts with, for `keep_file_list`.
    pub fn list_mark(&self) -> u64 {
        self.list_changes
    }

    /// Keeps `list` for the task, unless a workspace changed since the read began at `mark`.
    pub fn keep_file_list(&mut self, task_id: &str, list: Arc<Vec<String>>, mark: u64) {
        if mark != self.list_changes {
            return;
        }
        self.file_lists.retain(|(task, _)| task != task_id);
        self.file_lists.push((task_id.to_owned(), list));
    }

    /// `workspace.dirty`: the files of the task may have changed.
    pub fn forget_file_list(&mut self, task_id: &str) {
        self.list_changes += 1;
        self.file_lists.retain(|(task, _)| task != task_id);
    }

    pub fn request_line(&mut self, task_id: &str, path: &str, line: u32, column: Option<u32>) {
        self.line_request = Some((task_id.to_owned(), path.to_owned(), line, column, None));
    }

    /// Like `request_line`, and the editor selects `len` characters from there.
    pub fn request_match(&mut self, task_id: &str, path: &str, at: (u32, u32), len: u32) {
        let (line, column) = at;
        self.line_request = Some((
            task_id.to_owned(),
            path.to_owned(),
            line,
            Some(column),
            Some(len),
        ));
    }

    /// The editor of the task's file takes its line, column and length once.
    pub fn take_match_request(
        &mut self,
        task_id: &str,
        path: &str,
    ) -> Option<(u32, Option<u32>, Option<u32>)> {
        let (task, file, line, column, len) = self.line_request.as_ref()?;
        let ours = task == task_id && file == path;
        let found = ours.then_some((*line, *column, *len));
        if ours {
            self.line_request = None;
        }
        found
    }

    pub fn request_doc(&mut self, task_id: &str, name: &str, line: Option<u32>) {
        self.doc_request = Some((task_id.to_owned(), (name.to_owned(), line)));
    }

    /// The Docs tab of the task takes its file once.
    pub fn take_doc_request(&mut self, task_id: &str) -> Option<DocRequest> {
        let ours = self
            .doc_request
            .as_ref()
            .is_some_and(|(task, _)| task == task_id);
        ours.then(|| self.doc_request.take().map(|(_, asked)| asked))
            .flatten()
    }
}

/// Puts the file at the end of `closed`, once, and drops the task's oldest ones past
/// `CLOSED_KEPT`.
fn remember_closed(closed: &mut Vec<(String, String)>, task_id: &str, path: &str) {
    closed.retain(|(task, known)| !(task == task_id && known == path));
    closed.push((task_id.to_owned(), path.to_owned()));
    let of_task = closed.iter().filter(|(task, _)| task == task_id).count();
    let mut extra = of_task.saturating_sub(CLOSED_KEPT);
    closed.retain(|(task, _)| {
        let drop = extra > 0 && task == task_id;
        extra -= usize::from(drop);
        !drop
    });
}

/// The label of each tab: the file name, and its folder when another open file has the same
/// name (`mod.rs` in two folders).
pub fn tab_labels(paths: &[String]) -> Vec<(String, Option<String>)> {
    paths
        .iter()
        .map(|path| {
            let (folder, name) = split_path(path);
            let shared = paths
                .iter()
                .filter(|other| split_path(other).1 == name)
                .count()
                > 1;
            let folder = folder.trim_end_matches('/');
            let folder = (shared && !folder.is_empty()).then(|| folder.to_owned());
            (name.to_owned(), folder)
        })
        .collect()
}

#[cfg(test)]
#[path = "open_files_tests.rs"]
mod tests;
