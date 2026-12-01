//! A newer read of the shown file: work the diff out again, or do nothing when no text changed.

use gpui::Context;

use super::super::diff_model::{self, word_chars};
use super::super::whitespace_rules::diff_base;
use super::{DiffEvent, DiffView};

impl DiffView {
    /// The hunks and the changed words of `original` (None: a new file) and `modified`.
    pub(super) fn work_out(&mut self, original: Option<&str>, modified: &str) {
        let Some(options) = self.options else {
            return;
        };
        let path = self.path.as_deref().unwrap_or_default();
        let base = diff_base(original, modified, options.ignore_whitespace);
        let diff = diff_model::diff(base.as_deref(), modified, word_chars(path));
        self.hunks = diff.hunk_rows();
        self.diff = Some(diff);
        self.hunks_for = Some(self.version);
        self.no_base = original.is_none();
    }

    /// The texts of a newer read are the ones shown. With ignored whitespace the shown base is
    /// not the read text, so it never matches.
    fn same_texts(&self, original: Option<&str>, modified: &str) -> bool {
        let ignore = self
            .options
            .is_some_and(|options| options.ignore_whitespace);
        !ignore
            && self.no_base == original.is_none()
            && self.diff.as_ref().is_some_and(|diff| {
                diff.new.len() == modified.len()
                    && diff.old.len() == original.map_or(0, str::len)
                    && diff.new == modified
                    && diff.old == original.unwrap_or_default()
            })
    }

    /// Shows a newer read of the same file in the same sides, so the cursor, the selection and
    /// the scroll stay.
    pub(super) fn update(
        &mut self,
        version: u64,
        original: Option<&str>,
        modified: &str,
        cx: &mut Context<Self>,
    ) {
        self.version = version;
        if self.same_texts(original, modified) {
            self.hunks_for = Some(version);
            // The changes come back open, as Zed's editor opened them all again.
            if !self.closed.is_empty() {
                self.closed.clear();
                self.refresh_rows(cx);
            }
        } else {
            self.work_out(original, modified);
            self.closed.clear();
            self.refresh_rows(cx);
        }
        cx.emit(DiffEvent::Ready);
        cx.notify();
    }
}
