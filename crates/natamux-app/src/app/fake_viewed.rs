//! The fake's viewed marks (`/tasks/:id/viewed-files`): each path with the text it had.

use std::hash::{DefaultHasher, Hash, Hasher};

use natamux_proto::workspaces::changes::ChangeScope;
use natamux_proto::workspaces::viewed_files::ViewedFile;

use super::{Answer, Data, FakeDaemon};

/// Stands for the working-tree text of a file, as the daemon's `contentId` does.
pub(super) fn content_id(modified: Option<&str>) -> String {
    let mut hasher = DefaultHasher::new();
    modified.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

impl Data {
    fn marks(&self, task_id: &str) -> Vec<ViewedFile> {
        let files = self.git.files.get(task_id).map_or(&[][..], Vec::as_slice);
        let marks = self.git.viewed.get(task_id).into_iter().flatten();
        marks
            .map(|(path, seen)| {
                let file = files.iter().find(|file| &file.path == path);
                let text = file.and_then(|file| file.modified.as_deref());
                ViewedFile {
                    path: path.clone(),
                    changed: content_id(text) != *seen,
                }
            })
            .collect()
    }
}

impl FakeDaemon {
    pub fn viewed_files(&self, task_id: &str) -> Answer<Vec<ViewedFile>> {
        let mut data = self.data();
        data.task_mut(task_id)?;
        Ok(data.marks(task_id))
    }

    pub fn mark_viewed(
        &self,
        task_id: &str,
        path: &str,
        seen: Option<String>,
    ) -> Answer<Vec<ViewedFile>> {
        let mut data = self.data();
        data.task_mut(task_id)?;
        let marks = data.git.viewed.entry(task_id.into()).or_default();
        match seen {
            Some(seen) => marks.insert(path.into(), seen),
            None => marks.remove(path),
        };
        Ok(data.marks(task_id))
    }

    /// The `workspace-changes-branch` shot: `viewed` is marked as it is, `changed` before an edit.
    pub fn show_viewed_marks(&self, task_id: &str, viewed: &str, changed: &str) {
        let diff = self.file_diff_in(task_id, ChangeScope::Branch, viewed);
        let seen = diff.ok().and_then(|diff| diff.content_id);
        self.mark_viewed(task_id, viewed, seen).ok();
        let before = content_id(Some("before the edit"));
        self.mark_viewed(task_id, changed, Some(before)).ok();
    }
}
