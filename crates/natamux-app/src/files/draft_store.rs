//! The unsaved edits of the app, while it runs: the files of the editor tab, and the stage files
//! and the review comment of the Docs tab (`useFileDrafts` and the drafts `DocsTab.tsx` keeps).
//! One entity, so the Files tree, the Docs list and the quit question see the same drafts; views
//! observe it.

use std::collections::BTreeMap;

use gpui::{App, AppContext, Context, Entity, Global};

use super::file_drafts::{Drafts, FileDraft, QuitQuestion, quit_question};
use crate::workspaces::docs_rules::{CommentDraft, DocDraft};

#[derive(Default)]
pub struct DraftStore {
    files: Drafts,
    docs: BTreeMap<(String, String), DocDraft>,
    /// By task: the text in the comment box of Docs.
    comments: BTreeMap<String, CommentDraft>,
}

struct GlobalDraftStore(Entity<DraftStore>);

impl Global for GlobalDraftStore {}

impl DraftStore {
    /// The store of the app; made the first time it is asked for.
    pub fn global(cx: &mut App) -> Entity<DraftStore> {
        if let Some(store) = cx.try_global::<GlobalDraftStore>() {
            return store.0.clone();
        }
        let store = cx.new(|_| DraftStore::default());
        cx.set_global(GlobalDraftStore(store.clone()));
        store
    }

    pub fn file(&self, task: &str, path: &str) -> Option<&FileDraft> {
        self.files.get(task, path)
    }

    /// None drops the draft. The text is stored on each key; observers wake only when the file
    /// becomes dirty or clean, or its version moves (they show dirty and stale, not the text).
    pub fn set_file(
        &mut self,
        task: &str,
        path: &str,
        draft: Option<FileDraft>,
        cx: &mut Context<Self>,
    ) {
        let before = self.files.get(task, path);
        if before == draft.as_ref() {
            return;
        }
        let shown_same = match (before, draft.as_ref()) {
            (Some(old), Some(new)) => old.version == new.version,
            (None, None) => true,
            _ => false,
        };
        self.files.set(task, path, draft);
        if !shown_same {
            cx.notify();
        }
    }

    pub fn doc(&self, task: &str, name: &str) -> Option<&DocDraft> {
        self.docs.get(&(task.to_owned(), name.to_owned()))
    }

    /// None drops the draft.
    pub fn set_doc(
        &mut self,
        task: &str,
        name: &str,
        draft: Option<DocDraft>,
        cx: &mut Context<Self>,
    ) {
        let key = (task.to_owned(), name.to_owned());
        match draft {
            Some(draft) => self.docs.insert(key, draft),
            None => self.docs.remove(&key),
        };
        cx.notify();
    }

    pub fn comment(&self, task: &str) -> Option<&CommentDraft> {
        self.comments.get(task)
    }

    /// None drops the comment.
    pub fn set_comment(
        &mut self,
        task: &str,
        comment: Option<CommentDraft>,
        cx: &mut Context<Self>,
    ) {
        match comment {
            Some(comment) => self.comments.insert(task.to_owned(), comment),
            None => self.comments.remove(task),
        };
        cx.notify();
    }

    /// Each key in the comment box. Wakes nobody: only the box shows the text.
    pub fn set_comment_text(&mut self, task: &str, text: String) {
        if let Some(comment) = self.comments.get_mut(task) {
            comment.text = text;
        }
    }

    /// The paths of the task's files with an unsaved edit.
    pub fn unsaved_paths(&self, task_id: &str) -> Vec<String> {
        self.files
            .unsaved()
            .into_iter()
            .filter(|(task, _)| task == task_id)
            .map(|(_, path)| path)
            .collect()
    }

    /// What quitting would drop: files of the editor, and Docs edits that changed the text.
    pub fn quit_question(&self) -> Option<QuitQuestion> {
        let docs: Vec<(String, String)> = self
            .docs
            .iter()
            .filter(|(_, draft)| draft.is_dirty())
            .map(|(key, _)| key.clone())
            .collect();
        quit_question(&self.files.unsaved(), &docs)
    }
}

#[cfg(test)]
#[path = "draft_store_tests.rs"]
mod tests;
