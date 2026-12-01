//! Parts of the editor tab's body: the notice line and the Rendered view of a Markdown file.

use std::cell::Cell;

use natamux_proto::workspaces::files::WorkspaceFile;
use ui::prelude::*;

use super::super::file_drafts::body_notice;
use crate::components::docs_markdown::MarkdownDoc;

pub(super) fn notice_of(file: &WorkspaceFile) -> Option<&'static str> {
    body_notice(file.binary, file.too_large, file.text.is_none())
}

pub(super) fn notice(text: String, color: Color) -> AnyElement {
    div()
        .flex_1()
        .p_4()
        .child(Label::new(text).color(color))
        .into_any_element()
}

/// The Rendered view. The editor says when the text may have changed, so a frame with the same
/// text neither copies the file text nor compares it.
pub(super) struct RenderedMarkdown {
    pub(super) doc: MarkdownDoc,
    pub(super) stale: Cell<bool>,
}

impl RenderedMarkdown {
    pub(super) fn new(cx: &mut App) -> Self {
        Self {
            doc: MarkdownDoc::new(cx),
            stale: Cell::new(true),
        }
    }

    /// The text of the editor may be another one now.
    pub(super) fn mark(&self) {
        self.stale.set(true);
    }

    /// Takes the text only when it may have changed. True when it did.
    pub(super) fn sync(&self, text: impl FnOnce(&App) -> String, cx: &mut App) -> bool {
        if !self.stale.replace(false) {
            return false;
        }
        let text = text(cx);
        self.doc.set_text(&text, cx);
        true
    }
}

#[cfg(test)]
#[path = "file_editor_rendered_tests.rs"]
mod tests;
