//! The status bar under the editor of the editor tab (T-0402): the caret's line and column, the
//! size of the selection, the indent, the line ends and the language. A click on the position
//! opens Go to line; the other items are text only.

use gpui::ClickEvent;
use ui::{Tooltip, prelude::*};

/// Where the caret is, and how much is selected. Lines and columns start at 1; columns and the
/// selection count characters, not bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CaretInfo {
    pub line: usize,
    pub column: usize,
    pub selected: usize,
    /// The lines the selection touches.
    pub lines: usize,
}

fn breaks(text: &str) -> usize {
    text.bytes().filter(|byte| *byte == b'\n').count()
}

/// The caret at `head` of `text`, with a selection from `anchor`.
pub fn caret_info(text: &str, anchor: usize, head: usize) -> CaretInfo {
    let before = text.get(..head).unwrap_or(text);
    let line_start = before.rfind('\n').map_or(0, |at| at + 1);
    let picked = text
        .get(anchor.min(head)..anchor.max(head))
        .unwrap_or_default();
    CaretInfo {
        line: breaks(before) + 1,
        column: before[line_start..].chars().count() + 1,
        selected: picked.chars().count(),
        lines: breaks(picked) + 1,
    }
}

pub fn position_label(caret: CaretInfo) -> String {
    format!("Ln {}, Col {}", caret.line, caret.column)
}

/// "(34 selected)", with the lines when it spans more than one. None with no selection.
pub fn selection_label(caret: CaretInfo) -> Option<String> {
    match (caret.selected, caret.lines) {
        (0, _) => None,
        (selected, 1) => Some(format!("({selected} selected)")),
        (selected, lines) => Some(format!("({selected} selected, {lines} lines)")),
    }
}

/// `spaces`: the width of one indent level, or None for a language that indents with tabs.
pub fn indent_label(spaces: Option<usize>) -> String {
    match spaces {
        Some(width) => format!("Spaces: {width}"),
        None => "Tabs".to_owned(),
    }
}

pub fn line_end_label(crlf: bool) -> &'static str {
    if crlf { "CRLF" } else { "LF" }
}

/// What the bar shows.
pub struct Status {
    pub caret: CaretInfo,
    pub spaces: Option<usize>,
    pub crlf: bool,
    pub language: Option<&'static str>,
}

pub fn status_bar(
    status: &Status,
    go_to_line: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let item = |text: String| {
        Label::new(text)
            .size(LabelSize::XSmall)
            .color(Color::Muted)
            .single_line()
    };
    h_flex()
        .flex_none()
        .w_full()
        .h(px(24.))
        .px_3()
        .gap_4()
        .justify_end()
        .border_t_1()
        .border_color(cx.theme().colors().border)
        .child(
            div()
                .id("editor-status-position")
                .cursor_pointer()
                .tooltip(Tooltip::text("Go to line"))
                .on_click(go_to_line)
                .child(item(position_label(status.caret))),
        )
        .children(selection_label(status.caret).map(item))
        .child(item(indent_label(status.spaces)))
        .child(item(line_end_label(status.crlf).to_owned()))
        .child(item(status.language.unwrap_or("Plain Text").to_owned()))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_position_starts_at_one_and_counts_characters() {
        let text = "ab\né日本x";
        assert_eq!(position_label(caret_info(text, 0, 0)), "Ln 1, Col 1");
        assert_eq!(position_label(caret_info(text, 2, 2)), "Ln 1, Col 3");
        // After `é日本`: 2 + 3 + 3 bytes, 3 characters.
        assert_eq!(position_label(caret_info(text, 11, 11)), "Ln 2, Col 4");
    }

    #[test]
    fn the_selection_shows_only_when_there_is_one() {
        let text = "ab\né日本x";
        assert_eq!(selection_label(caret_info(text, 1, 1)), None);
        assert_eq!(
            selection_label(caret_info(text, 3, 11)).as_deref(),
            Some("(3 selected)")
        );
        // Backwards over the line break.
        assert_eq!(
            selection_label(caret_info(text, 5, 1)).as_deref(),
            Some("(3 selected, 2 lines)")
        );
    }

    #[test]
    fn an_offset_past_the_text_or_inside_a_character_does_not_panic() {
        assert_eq!(position_label(caret_info("é", 1, 1)), "Ln 1, Col 2");
        assert_eq!(position_label(caret_info("a", 9, 9)), "Ln 1, Col 2");
    }

    #[test]
    fn names_the_indent_and_the_line_ends() {
        assert_eq!(indent_label(Some(4)), "Spaces: 4");
        assert_eq!(indent_label(None), "Tabs");
        assert_eq!(line_end_label(true), "CRLF");
        assert_eq!(line_end_label(false), "LF");
    }
}
