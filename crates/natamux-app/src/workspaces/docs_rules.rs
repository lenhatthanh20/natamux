//! The rules of the Docs tab that need no window (`features/workspaces/DocsTab.tsx`): which file
//! shows, the edit draft, the questions, the view mode, which links open.

use natamux_core::tasks::attachments::preview_type_of;

use super::new_workspace_rules::format_bytes;
use crate::git::change_rules::{lines_label, whole_lines};

/// The file "Write context.md" starts.
pub const FIRST_FILE: &str = "context.md";

pub const STALE_LINE: &str =
    "This file changed after you began editing. Saving replaces the new text.";

pub const EMPTY_TEXT: &str = "No stage files yet. The Context stage writes context.md, and each \
                              stage after it adds its own.";

/// The crumb before the name in the file bar: where a stage file or an attachment lives.
pub const STAGE_CRUMB: &str = ".natamux-task \u{203a}";
pub const ATTACHMENT_CRUMB: &str = "Attachments \u{203a}";

pub const NOT_TEXT_LINE: &str = "This file is not text, so it is not shown.";

/// How a stage file shows in Docs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocKind {
    Markdown,
    Image,
    Html,
    Text,
    Binary,
}

/// By name first; `Binary` only once the text is read. SVG is text, as for attachments.
pub fn doc_kind(name: &str, text: Option<&str>) -> DocKind {
    let ext = name
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "md" | "markdown" => DocKind::Markdown,
        "html" | "htm" => DocKind::Html,
        _ if preview_type_of(name).is_some() => DocKind::Image,
        // Git's own test: a NUL in the first 8000 bytes.
        _ if text.is_some_and(|text| text.bytes().take(8000).any(|byte| byte == 0)) => {
            DocKind::Binary
        }
        _ => DocKind::Text,
    }
}

/// The buttons of a shown file's header, besides its name and Terminals.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DocControls {
    /// Rendered | Source.
    pub switch: bool,
    pub open_in_browser: bool,
    pub edit: bool,
}

/// `failed`: the text read failed. `has_workspace`: the file has a real path to open.
pub fn doc_controls(kind: DocKind, failed: bool, has_workspace: bool) -> DocControls {
    DocControls {
        switch: kind == DocKind::Markdown && !failed,
        open_in_browser: kind == DocKind::Html && has_workspace,
        edit: !matches!(kind, DocKind::Image | DocKind::Binary),
    }
}

/// Which file shows: the picked one when the list has it, else the first, else `context.md` after
/// "Write context.md", else none.
pub fn current_doc(picked: Option<&str>, names: &[String], start_new: bool) -> Option<String> {
    if let Some(name) = picked.filter(|p| names.iter().any(|n| n == p)) {
        return Some(name.to_string());
    }
    match names.first() {
        Some(first) => Some(first.clone()),
        None => start_new.then(|| FIRST_FILE.to_string()),
    }
}

/// An unsaved edit of a stage file. `base` is the `modifiedAt` of the file when the edit began.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocDraft {
    pub text: String,
    pub original: String,
    pub base: Option<String>,
}

impl DocDraft {
    pub fn is_dirty(&self) -> bool {
        self.text != self.original
    }
}

/// The draft after a save of the text `sent`, now on disk as of `modified`: gone, unless the
/// user typed on while the save ran. Then it stays, as an edit of the saved text.
pub fn draft_after_save(
    draft: Option<DocDraft>,
    sent: &str,
    modified: Option<String>,
) -> Option<DocDraft> {
    let draft = draft.filter(|draft| draft.text != sent)?;
    Some(DocDraft {
        text: draft.text,
        original: sent.to_owned(),
        base: modified.or(draft.base),
    })
}

/// The file changed since the edit began.
pub fn is_stale(draft: &DocDraft, modified_at: Option<&str>) -> bool {
    draft.base.as_deref() != modified_at
}

/// Asked before Save, only when the file changed under the edit.
pub fn save_question(name: &str, changed: bool) -> Option<String> {
    changed.then(|| format!("{name} changed after you began editing. Replace it with your text?"))
}

/// Asked before Cancel drops a changed text; an unchanged edit closes at once.
pub fn cancel_question(name: &str, dirty: bool) -> Option<String> {
    dirty.then(|| format!("Drop your changes to {name}?"))
}

/// What the comment box writes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Aim {
    /// A new comment on these lines of a stage file; 0 and 0 is the whole file.
    Lines { name: String, start: u32, end: u32 },
    /// The text of the draft with this id.
    Draft(String),
}

impl Aim {
    pub fn label(&self) -> String {
        match self {
            Aim::Draft(id) => format!("Edit comment {id}"),
            Aim::Lines { name, start: 0, .. } => format!("Comment on {name} for the agent"),
            Aim::Lines { name, start, end } => {
                let lines = lines_label(*start, *end, "\u{2013}");
                format!("Comment on {name}, {lines} for the agent")
            }
        }
    }
}

/// The comment that is being written: it outlives the Docs tab, as a `DocDraft` does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommentDraft {
    pub aim: Aim,
    pub text: String,
}

/// The lines (1-based) that a selection from `anchor` to `head` touches, as byte offsets of
/// `text`; with nothing selected, the line of the caret. An empty text gives 0 and 0, the whole
/// file.
pub fn picked_lines(text: &str, anchor: usize, head: usize) -> (u32, u32) {
    let place = |at: usize| {
        let before = text.get(..at).unwrap_or(text);
        let column = before.len() - before.rfind('\n').map_or(0, |end| end + 1);
        (before.matches('\n').count() as u32 + 1, column as u32 + 1)
    };
    let (from, to) = (place(anchor.min(head)), place(anchor.max(head)));
    let (start, end) = whole_lines(from.0, to.0, to.1);
    // The caret can be after the last line break, where the file has no line.
    let last = text.lines().count() as u32;
    (start.min(last), end.min(last))
}

/// The web's stored `natamux.docs-source`; the app keeps a flag (`ViewState::docs_source`), so
/// this twin only carries the web's reading rule into the tests.
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ViewMode {
    #[default]
    Rendered,
    Source,
}

#[cfg(test)]
impl ViewMode {
    /// A value that is not known reads as Rendered.
    pub fn parse(value: &str) -> Self {
        match value {
            "source" => Self::Source,
            _ => Self::Rendered,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Rendered => "rendered",
            Self::Source => "source",
        }
    }
}

/// The line under an attachment's name. A file that is not an image only downloads.
pub fn attachment_meta(size: u64, download: bool) -> String {
    let size = format_bytes(size);
    if download {
        format!("{size} \u{b7} download")
    } else {
        size
    }
}

#[cfg(test)]
#[path = "docs_rules_tests.rs"]
mod tests;
