//! The look of Go to File (T-0442): rows, section heads with counts, the note row and the key
//! footer. Sizes follow the app text scale (`components/text_size.rs`): 13 px names, 12 px meta,
//! 11 px upper-case heads.

use std::ops::Range;

use gpui::{FontWeight, HighlightStyle, Stateful, StyledText};
use ui::prelude::*;

use super::file_icon_view::file_icon;
use super::file_picker_rules::{FileGroup, FileRow, MAX_ROWS};
use crate::components::button_style::key_hint;
use crate::git::change_rules::split_path;

pub const ROW_H: f32 = 28.;
pub const LABEL_H: f32 = 24.;
/// Space above a head that is not the first line.
pub const LABEL_GAP: f32 = 4.;
/// Space between the list and the dialog sides, and above the list.
pub const LIST_PAD: f32 = 4.;
const FOOTER_H: f32 = 32.;
const PATTERNS: &str = "name:line \u{b7} dir/name \u{b7} *.rs";

/// The count at the right of a head: the list is cut at `MAX_ROWS`, so a cut group says "50+".
pub fn count_text(count: usize, cut: bool) -> String {
    if cut {
        format!("{count}+")
    } else {
        count.to_string()
    }
}

/// Whether the rows were cut at `MAX_ROWS`; only the last group loses rows then.
pub fn is_cut(rows: &[FileRow], group: FileGroup) -> bool {
    rows.len() >= MAX_ROWS && rows.last().is_some_and(|row| row.group == group)
}

/// `text` with the char `ranges` in the accent colour, and in `weight` when one is given.
fn marked(text: &str, ranges: &[Range<usize>], weight: Option<FontWeight>, cx: &App) -> StyledText {
    let style = HighlightStyle {
        color: Some(cx.theme().colors().text_accent),
        font_weight: weight,
        ..Default::default()
    };
    let starts: Vec<usize> = text
        .char_indices()
        .map(|(byte, _)| byte)
        .chain([text.len()])
        .collect();
    let marks = ranges
        .iter()
        .filter_map(|range| Some(*starts.get(range.start)?..*starts.get(range.end)?))
        .filter(|bytes| bytes.start < bytes.end)
        .map(|bytes| (bytes, style))
        .collect::<Vec<_>>();
    StyledText::new(text.to_owned()).with_highlights(marks)
}

pub fn render_head(group: FileGroup, count: String, first: bool, cx: &App) -> AnyElement {
    let colors = cx.theme().colors();
    h_flex()
        .flex_none()
        .h(rems_from_px(LABEL_H))
        .when(!first, |this| this.mt(rems_from_px(LABEL_GAP)))
        .px_2()
        .items_center()
        .justify_between()
        .text_size(rems_from_px(11.0_f32))
        .child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.text_muted)
                .child(group.label().to_uppercase()),
        )
        .child(div().text_color(colors.text_placeholder).child(count))
        .into_any_element()
}

pub fn render_note(text: &'static str, cx: &App) -> AnyElement {
    h_flex()
        .flex_none()
        .h(rems_from_px(ROW_H))
        .px_2()
        .items_center()
        .text_xs()
        .text_color(cx.theme().colors().text_muted)
        .child(text)
        .into_any_element()
}

/// A file row; the caller adds the click.
pub fn render_row(index: usize, row: &FileRow, selected: bool, cx: &App) -> Stateful<Div> {
    let colors = cx.theme().colors();
    let (folder, name) = split_path(&row.path);
    let folder = folder.trim_end_matches('/');
    let hover = colors.element_hover;
    let clipped = |text: StyledText| {
        div()
            .min_w_0()
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .child(text)
    };
    h_flex()
        .id(("file-picker-row", index))
        .flex_none()
        .w_full()
        .h(rems_from_px(ROW_H))
        .px_2()
        .gap_2()
        .items_center()
        .rounded(px(6.))
        .when(selected, |this| this.bg(colors.element_selected))
        .hover(move |style| style.bg(hover))
        .child(file_icon(&row.path, cx).size(rems_from_px(14.0_f32)))
        .child(
            clipped(marked(name, &row.name_ranges, Some(FontWeight::MEDIUM), cx))
                .flex_none()
                .text_size(rems_from_px(13.0_f32))
                .text_color(colors.text),
        )
        .child(
            clipped(marked(folder, &row.folder_ranges, None, cx))
                .flex_1()
                .text_xs()
                .text_color(colors.text_muted),
        )
}

pub fn render_footer(cx: &App) -> AnyElement {
    let colors = cx.theme().colors();
    let hint = |keys: &str, word: &'static str| {
        h_flex()
            .gap_1()
            .items_center()
            .children(key_hint(keys, false))
            .child(word)
    };
    h_flex()
        .flex_none()
        .h(rems_from_px(FOOTER_H))
        .px(rems_from_px(12.0_f32))
        .gap(rems_from_px(12.0_f32))
        .items_center()
        .border_t_1()
        .border_color(colors.border_variant)
        .bg(colors.panel_background)
        .text_xs()
        .text_color(colors.text_muted)
        .child(hint("up down", "Move"))
        .child(hint("enter", "Open"))
        .child(hint("escape", "Close"))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_right()
                .text_color(colors.text_placeholder)
                .child(PATTERNS),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(group: FileGroup) -> FileRow {
        FileRow {
            path: "a.rs".to_owned(),
            line: None,
            name_ranges: Vec::new(),
            folder_ranges: Vec::new(),
            group,
        }
    }

    #[test]
    fn a_cut_group_counts_with_a_plus() {
        assert_eq!(count_text(3, false), "3");
        assert_eq!(count_text(48, true), "48+");
    }

    #[test]
    fn only_the_last_group_of_a_full_list_is_cut() {
        let mut rows = vec![row(FileGroup::Recent), row(FileGroup::Recent)];
        rows.extend((2..MAX_ROWS).map(|_| row(FileGroup::Results)));
        assert!(is_cut(&rows, FileGroup::Results));
        assert!(!is_cut(&rows, FileGroup::Recent));
        rows.pop();
        assert!(!is_cut(&rows, FileGroup::Results));
    }
}
