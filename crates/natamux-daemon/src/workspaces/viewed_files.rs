//! The files of the Changes tab that a person marked as viewed, kept in `viewed-files.json` of
//! the task's archive folder: each path with the content it had (`content_id`). A mark names no
//! scope: Uncommitted and Whole branch show the same file of the worktree, so a commit keeps it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use natamux_proto::workspaces::viewed_files::ViewedFile;
use natamux_store::task_files::{VIEWED_FILES_STORE, archive_dir, write_atomic};

use crate::workspaces::changes::lock;
use crate::workspaces::errors::{WorkspaceError, WorkspaceResult};
use crate::workspaces::files::content_id;
use crate::workspaces::service::WorkspaceService;

/// The content of each marked path when it was marked.
type Marks = BTreeMap<String, String>;

// One lock for the whole daemon: a read-change-write of one task never runs beside another.
static WRITES: Mutex<()> = Mutex::new(());

// A file that is missing or broken has no marks: a mark is quick to set again.
fn load(store: &Path) -> Marks {
    let bytes = std::fs::read(store).unwrap_or_default();
    serde_json::from_slice(&bytes).unwrap_or_default()
}

fn save(store: &Path, marks: &Marks) -> std::io::Result<()> {
    if let Some(folder) = store.parent() {
        std::fs::create_dir_all(folder)?;
    }
    write_atomic(store, &serde_json::to_vec_pretty(marks)?)
}

fn listed(workspace: &Path, marks: Marks) -> Vec<ViewedFile> {
    marks
        .into_iter()
        .map(|(path, seen)| ViewedFile {
            changed: content_id(workspace, &path) != seen,
            path,
        })
        .collect()
}

impl WorkspaceService {
    fn viewed_store(&self, task_id: &str) -> PathBuf {
        archive_dir(&self.data_dir, task_id).join(VIEWED_FILES_STORE)
    }

    /// Every mark of the task, by path.
    pub fn viewed_files(&self, task_id: &str) -> WorkspaceResult<Vec<ViewedFile>> {
        let workspace = self.workspace_of(task_id)?;
        Ok(listed(&workspace, load(&self.viewed_store(task_id))))
    }

    /// Marks `path` with the content its reader saw, which can be older than the file now: the
    /// mark then says at once that the file changed. None takes the mark away.
    pub fn mark_viewed(
        &self,
        task_id: &str,
        path: &str,
        seen: Option<String>,
    ) -> WorkspaceResult<Vec<ViewedFile>> {
        let workspace = self.workspace_of(task_id)?;
        let store = self.viewed_store(task_id);
        let _guard = lock(&WRITES);
        let mut marks = load(&store);
        match seen {
            Some(seen) => marks.insert(path.to_string(), seen),
            None => marks.remove(path),
        };
        save(&store, &marks).map_err(|error| WorkspaceError::Io(error.to_string()))?;
        Ok(listed(&workspace, marks))
    }
}
