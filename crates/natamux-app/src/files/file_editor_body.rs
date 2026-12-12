//! The writable code view of the editor tab (`MonacoFile.tsx`, kind `edit`). It tells its owner
//! the text after each edit; the owner turns that into a draft.

use std::ops::Range;

use gpui::{EventEmitter, FocusHandle, Focusable, Subscription};
use ui::prelude::*;

use super::file_status_bar::{Status, caret_info, status_bar};
use crate::git::code_target::FindTarget;
use crate::text_view::code_view::CodeView;
use crate::text_view::text_box::TextEvent;

/// The text of the editor after a change. A text set by `set_disk_text` comes too; the owner
/// compares it with the disk text, so it makes no draft.
pub struct Edited(pub String);

/// A click on the position in the status bar: the owner opens Go to line.
pub struct GoToLineAsked;

/// A Mod+click on the name at this byte (T-0434): the owner goes to its definition.
pub struct GoToDefinitionAsked(pub usize);

/// Mod was held and the pointer rested on the word at this byte: the owner may show a hint.
pub struct HoverAsked(pub usize);

pub struct FileEditorBody {
    view: CodeView,
    /// The file on disk has CRLF line ends: the status bar says so.
    crlf: bool,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<Edited> for FileEditorBody {}
impl EventEmitter<GoToLineAsked> for FileEditorBody {}
impl EventEmitter<GoToDefinitionAsked> for FileEditorBody {}
impl EventEmitter<HoverAsked> for FileEditorBody {}

impl FileEditorBody {
    /// `text` is what the editor shows first: the draft, or the file as read.
    pub fn new(path: &str, text: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let view = CodeView::editor(path, text, window, cx);
        view.set_jumps(true, cx);
        let subscription = view
            .text_box()
            .subscribe(cx, |_, text_box, event, cx| match event {
                TextEvent::Edited => cx.emit(Edited(text_box.text(cx))),
                TextEvent::GoToDefinition(at) => cx.emit(GoToDefinitionAsked(at)),
                TextEvent::HoverLookup(at) => cx.emit(HoverAsked(at)),
                TextEvent::Blurred => {}
            });
        // The status bar follows the caret.
        let caret = view.text_box().observe(cx, |_, _, cx| cx.notify());
        FileEditorBody {
            view,
            crlf: false,
            _subscriptions: [subscription, caret],
        }
    }

    pub fn set_crlf(&mut self, crlf: bool, cx: &mut Context<Self>) {
        if self.crlf != crlf {
            self.crlf = crlf;
            cx.notify();
        }
    }

    fn status(&self, cx: &App) -> Status {
        Status {
            caret: self.view.read_selection(cx, caret_info),
            spaces: self.view.indent_spaces(cx),
            crlf: self.crlf,
            language: self.view.language_name(cx),
        }
    }

    pub fn view(&self) -> &CodeView {
        &self.view
    }

    /// The file's language is parsed, so its colours show; a `--shot` waits for it.
    pub fn parsed(&self, cx: &App) -> bool {
        self.view.parsed(cx)
    }

    pub fn text(&self, cx: &App) -> String {
        self.view.text_box().text(cx)
    }

    pub fn wraps(&self, cx: &App) -> bool {
        self.view.wraps(cx)
    }

    /// The header's Wrap long lines toggle. Not stored: a reopened file has its default again.
    pub fn toggle_wrap(&mut self, cx: &mut Context<Self>) {
        let wrap = !self.view.wraps(cx);
        self.view.set_wrap(wrap, cx);
        cx.notify();
    }

    /// A new text from disk: only the changed parts are edited, so the cursor and the scroll
    /// stay. The undo history goes with it (T-0316).
    pub fn set_disk_text(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.text(cx) == text {
            return;
        }
        self.view.set_disk_text(text, cx);
    }

    /// Clean on save: no trailing whitespace, and one line break at the end. One undo step.
    pub fn clean(&self, cx: &mut Context<Self>) -> gpui::Task<()> {
        let text = self.text(cx);
        let cleaned = cleaned(&text);
        if cleaned != text {
            self.view.replace_minimal(&cleaned, cx);
        }
        gpui::Task::ready(())
    }

    /// Go to line: the cursor goes to `line` and `column` (1-based), clamped to the text, and
    /// the row is centred.
    pub fn go_to(&self, line: u32, column: Option<u32>, window: &mut Window, cx: &mut App) {
        let at = line_offset(&self.text(cx), line, column);
        self.view.go_to_offset(at, window, cx);
    }

    /// Select `len` characters from `line` and `column` (1-based), the row in the middle.
    pub fn select_match(
        &self,
        line: u32,
        column: Option<u32>,
        len: u32,
        window: &mut Window,
        cx: &mut App,
    ) {
        let range = match_range(&self.text(cx), line, column, len);
        self.view.select(range, window, cx);
    }
}

/// `text` as Zed's clean on save left it: spaces and tabs off each line end; then, unless the
/// text is empty, the whitespace at its end becomes one line break.
fn cleaned(text: &str) -> String {
    let trimmed: Vec<&str> = text
        .split('\n')
        .map(|line| line.trim_end_matches([' ', '\t']))
        .collect();
    let trimmed = trimmed.join("\n");
    if trimmed.is_empty() {
        return trimmed;
    }
    let end = trimmed.trim_end_matches(|c: char| c.is_ascii_whitespace());
    format!("{end}\n")
}

/// The byte offset of `line` and `column` (1-based, the column in characters) in `text`: the
/// line clamped to the last one, the column to the end of its line.
pub(crate) fn line_offset(text: &str, line: u32, column: Option<u32>) -> usize {
    let row = line.saturating_sub(1) as usize;
    let mut start = 0;
    for _ in 0..row {
        match text[start..].find('\n') {
            Some(at) => start += at + 1,
            None => break,
        }
    }
    let line_text = text[start..].split('\n').next().unwrap_or_default();
    let chars = column.map_or(0, |column| column.saturating_sub(1)) as usize;
    start
        + line_text
            .char_indices()
            .nth(chars)
            .map_or(line_text.len(), |(at, _)| at)
}

/// The byte range of `len` characters from `line` and `column` (see `line_offset`), cut at the
/// end of the line.
pub(crate) fn match_range(text: &str, line: u32, column: Option<u32>, len: u32) -> Range<usize> {
    let start = line_offset(text, line, column);
    let rest = text.get(start..).unwrap_or_default();
    let line_end = rest.find('\n').unwrap_or(rest.len());
    let end = rest
        .get(..line_end)
        .unwrap_or_default()
        .char_indices()
        .nth(len as usize)
        .map_or(line_end, |(at, _)| at);
    start..start + end
}

impl Focusable for FileEditorBody {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.view.text_box().focus_handle(cx)
    }
}

#[cfg(test)]
#[path = "file_editor_body_tests.rs"]
mod tests;

impl Render for FileEditorBody {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let go_to_line = cx.listener(|_, _: &gpui::ClickEvent, _, cx| cx.emit(GoToLineAsked));
        v_flex()
            .size_full()
            .child(div().flex_1().min_h_0().child(self.view.text_box()))
            .child(status_bar(&self.status(cx), go_to_line, cx))
    }
}
