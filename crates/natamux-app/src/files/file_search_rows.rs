//! The result list of Find in Files (T-0432): a header row per file (fold arrow, icon, name,
//! folder, Unsaved chip, match count) and a row per matching line (line number, the line with
//! its matches marked, or in Replace mode the old text struck through and the new text after
//! it). The selected and the hovered row show their actions: Dismiss, and in Replace mode
//! Replace or Replace All in File. A dismissed row shows struck through at 45 %.

use std::ops::Range;
use std::rc::Rc;

use gpui::{ClickEvent, FontWeight, HighlightStyle, StrikethroughStyle, StyledText, uniform_list};
use natamux_proto::workspaces::search::SearchAnswer;
use ui::{ButtonLike, Tooltip, prelude::*};

use super::file_icon_view::file_icon;
use super::file_search::{FileSearch, SearchMode};
use super::file_search_rules::{
    Piece, PieceKind, SearchForm, SearchRow, is_dismissed, line_of, line_pieces, no_such_folder,
    truncated_note,
};
use crate::components::button_style::{busy_icon, button_icon};
use crate::components::chips::{CountBadge, label_chip};
use crate::components::icons::icon_path;
use crate::git::change_rules::split_path;

const ROW_HEIGHT: f32 = 26.;
const UNSAVED_TIP: &str = "This file has unsaved edits. The search read the saved file.";

impl FileSearch {
    /// The rows, and a muted note under them when the answer is cut or the folder is missing.
    pub(super) fn render_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let note = self
            .answer
            .as_ref()
            .and_then(|answer| self.note(answer, cx));
        let note = note.map(|text| {
            div()
                .flex_none()
                .px(rems_from_px(12_f32))
                .py_1()
                .child(Label::new(text).size(LabelSize::Small).color(Color::Muted))
        });
        let list = self
            .answer
            .clone()
            .filter(|_| !self.rows.is_empty())
            .map(|answer| {
                let rows = self.rows.clone();
                let form = (self.mode == SearchMode::Replace).then(|| self.form(cx));
                uniform_list(
                    "file-search-rows",
                    rows.len(),
                    cx.processor(move |this, range: Range<usize>, _, cx| {
                        range
                            .filter_map(|index| Some((index, *rows.get(index)?)))
                            .map(|(index, row)| {
                                this.render_row(&answer, index, row, form.as_ref(), cx)
                            })
                            .collect()
                    }),
                )
                .track_scroll(&self.scroll)
                .flex_1()
                .min_h_0()
            });
        v_flex()
            .size_full()
            .children(list)
            .children(note)
            .into_any_element()
    }

    fn note(&self, answer: &SearchAnswer, cx: &App) -> Option<&'static str> {
        if let Some(note) = truncated_note(answer) {
            return Some(note);
        }
        let folder = self.folder.text(cx);
        let files = self.dashboard.read(cx).files.file_list(&self.task_id);
        let missing = files.is_some_and(|files| no_such_folder(&files, &folder));
        (answer.files.is_empty() && self.in_folder && missing).then_some("No such folder.")
    }

    fn render_row(
        &self,
        answer: &Rc<SearchAnswer>,
        index: usize,
        row: SearchRow,
        form: Option<&SearchForm>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected = index == self.selected;
        let group = SharedString::from(format!("file-search-row-{index}"));
        let colors = cx.theme().colors();
        let (selected_bg, hover_bg) = (colors.element_selected, colors.element_hover);
        let dismissed =
            self.mode == SearchMode::Replace && is_dismissed(answer, row, &self.dismissed);
        let body = match row {
            SearchRow::Header { file } => self.header_body(answer, index, file, cx),
            SearchRow::Match { file, line } => {
                match_body(answer, (file, line), form, dismissed, cx)
            }
        };
        let count = match row {
            SearchRow::Header { file } => answer
                .files
                .get(file)
                .map(|found| CountBadge::new(found.match_count as usize).into_any_element()),
            SearchRow::Match { .. } => None,
        };
        let actions = self.row_actions(index, row, cx);
        let actions = h_flex()
            .flex_none()
            .gap_0p5()
            .children(actions)
            .when(!selected, |actions| actions.visible_on_hover(group.clone()));
        h_flex()
            .id(("file-search-row", index))
            .group(group)
            .w_full()
            .h(rems_from_px(ROW_HEIGHT))
            .gap(rems_from_px(8_f32))
            .map(|line| match row {
                SearchRow::Header { .. } => line.px(rems_from_px(12_f32)),
                SearchRow::Match { .. } => line.pl(rems_from_px(40_f32)).pr(rems_from_px(12_f32)),
            })
            .when(selected, |line| line.bg(selected_bg))
            .when(!selected, |line| line.hover(|style| style.bg(hover_bg)))
            .when(dismissed, |line| line.opacity(0.45))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                window.focus(&this.list_focus, cx);
                this.select(index, cx);
                if event.click_count() > 1 {
                    this.open_row(index, window, cx);
                }
            }))
            .child(body)
            .child(actions)
            .children(count)
            .into_any_element()
    }

    fn header_body(
        &self,
        answer: &SearchAnswer,
        index: usize,
        file: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(found) = answer.files.get(file) else {
            return div().into_any_element();
        };
        let (folder, name) = split_path(&found.path);
        let folded = self.folded.contains(&found.path);
        let arrow = if folded {
            "chevron-right"
        } else {
            "chevron-down"
        };
        let unsaved = self.unsaved.contains(&found.path).then(|| {
            div()
                .id(("file-search-unsaved", index))
                .flex_none()
                .tooltip(Tooltip::text(UNSAVED_TIP))
                .child(label_chip("Unsaved"))
        });
        h_flex()
            .flex_1()
            .min_w_0()
            .gap(rems_from_px(8_f32))
            .child(
                ButtonLike::new(("file-search-fold", index))
                    .child(
                        Icon::from_path(icon_path(arrow))
                            .size(IconSize::XSmall)
                            .color(Color::Muted),
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.fold(file, folded, cx);
                        cx.stop_propagation();
                    })),
            )
            .child(file_icon(&found.path, cx).flex_none().size_3p5())
            .child(
                Label::new(name.to_owned())
                    .size(LabelSize::Small)
                    .weight(FontWeight::SEMIBOLD)
                    .single_line(),
            )
            .child(
                div().flex_1().min_w_0().child(
                    Label::new(folder.trim_end_matches('/').to_owned())
                        .size(LabelSize::Custom(rems_from_px(12_f32)))
                        .color(Color::Muted)
                        .truncate(),
                ),
            )
            .children(unsaved)
            .into_any_element()
    }

    /// Dismiss on every row; in Replace mode Replace (a line) or Replace All in File (a header)
    /// before it.
    fn row_actions(&self, index: usize, row: SearchRow, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut actions = Vec::new();
        if self.mode == SearchMode::Replace {
            let (id, tip) = match row {
                SearchRow::Header { .. } => ("file-search-replace-file", "Replace All in File"),
                SearchRow::Match { .. } => ("file-search-replace-row", "Replace"),
            };
            let replace = cx.listener(move |this, _: &ClickEvent, _, cx| {
                match row {
                    SearchRow::Header { file } => this.replace_file(file, cx),
                    SearchRow::Match { .. } => {
                        this.select(index, cx);
                        this.replace_selected(cx);
                    }
                }
                cx.stop_propagation();
            });
            actions.push(action_button(
                (id, index),
                "pencil",
                tip,
                self.replacing,
                replace,
            ));
        }
        let dismiss = cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.dismiss(index, cx);
            cx.stop_propagation();
        });
        actions.push(action_button(
            ("file-search-dismiss", index),
            "x",
            "Dismiss",
            false,
            dismiss,
        ));
        actions
    }
}

fn action_button(
    id: (&'static str, usize),
    icon: &str,
    tip: &'static str,
    running: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    ButtonLike::new(id)
        .width(rems_from_px(22_f32))
        .disabled(running)
        .child(busy_icon(button_icon(icon), IconSize::Small, running))
        .tooltip(Tooltip::text(tip))
        .on_click(on_click)
        .into_any_element()
}

/// The line number and the line, in the code font.
fn match_body(
    answer: &SearchAnswer,
    (file, line): (usize, usize),
    form: Option<&SearchForm>,
    dismissed: bool,
    cx: &App,
) -> AnyElement {
    let Some(found) = line_of(answer, file, line) else {
        return div().into_any_element();
    };
    let (text, marks) = styled_line(&line_pieces(found, form), dismissed, cx);
    let family = theme::theme_settings(cx).buffer_font.family.clone();
    h_flex()
        .flex_1()
        .min_w_0()
        .gap(rems_from_px(8_f32))
        .child(
            h_flex()
                .flex_none()
                .w(rems_from_px(30_f32))
                .justify_end()
                .child(
                    Label::new(found.line.to_string())
                        .size(LabelSize::Custom(rems_from_px(12_f32)))
                        .color(Color::Muted)
                        .buffer_font(cx),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .font_family(family)
                .text_size(rems_from_px(12_f32))
                .child(StyledText::new(text).with_highlights(marks)),
        )
        .into_any_element()
}

/// The pieces as one text with a style per piece: matches on the search colour, the old text
/// struck through in the removed colours, the new text in the added colours.
fn styled_line(
    pieces: &[Piece],
    dismissed: bool,
    cx: &App,
) -> (String, Vec<(Range<usize>, HighlightStyle)>) {
    let colors = cx.theme().colors();
    let status = cx.theme().status();
    let strike = |color| {
        Some(StrikethroughStyle {
            thickness: px(1.),
            color,
        })
    };
    let mut text = String::new();
    let mut marks = Vec::new();
    for piece in pieces {
        let mut style = match piece.kind {
            PieceKind::Plain => HighlightStyle::default(),
            PieceKind::Found => HighlightStyle {
                background_color: Some(colors.search_match_background),
                ..Default::default()
            },
            PieceKind::Old => HighlightStyle {
                color: Some(status.deleted),
                background_color: Some(status.deleted_background),
                strikethrough: strike(Some(status.deleted)),
                ..Default::default()
            },
            PieceKind::New => HighlightStyle {
                color: Some(status.created),
                background_color: Some(status.created_background),
                ..Default::default()
            },
        };
        if dismissed {
            style.strikethrough = strike(None);
        }
        let start = text.len();
        text.push_str(&piece.text);
        if piece.kind != PieceKind::Plain || dismissed {
            marks.push((start..text.len(), style));
        }
    }
    (text, marks)
}
