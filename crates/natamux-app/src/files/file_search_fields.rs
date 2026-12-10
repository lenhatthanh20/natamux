//! The top of the Find in Files dialog (T-0432, mockup "B. Grouped by file"): the title bar,
//! the search field with its history arrow and toggles, the replace field, the scope row, and
//! the history menu.

use gpui::{ClickEvent, DismissEvent, Focusable, FontWeight, point};
use ui::{ButtonLike, ContextMenu, Tooltip, prelude::*};

use super::file_search::{FileSearch, SearchMode, Switch, search_history};
use super::file_search_rules::count_label;
use crate::app::settings_rules::sheet_fill_size;
use crate::components::button_style::button_icon;
use crate::components::chips::tip_with_keys;
use crate::components::menu::MenuLayer;
use crate::components::segmented::Segmented;
use crate::components::spinner::Spinner;
use crate::text_view::text_box::TextBox;

/// The column right of the fields, with the count label.
const COUNT_WIDTH: f32 = 150.;

impl FileSearch {
    pub(super) fn render_title(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let title = match self.mode {
            SearchMode::Find => "Find in Files",
            SearchMode::Replace => "Replace in Files",
        };
        h_flex()
            .flex_none()
            .h(rems_from_px(36_f32))
            .px(rems_from_px(12_f32))
            .justify_between()
            .child(Label::new(title).weight(FontWeight::SEMIBOLD))
            .child(
                IconButton::new("file-search-close", IconName::Close)
                    .icon_size(IconSize::Small)
                    .tooltip(tip_with_keys("Close", "escape"))
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(DismissEvent))),
            )
    }

    /// The search field, the replace field in Replace mode, and the scope row.
    pub(super) fn render_fields(&self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let term = self.field.text(cx);
        let count = count_label(
            &term,
            self.invalid,
            self.slow,
            self.failed,
            self.answer.as_deref(),
        );
        let search_end: Vec<AnyElement> = [self.history_button(cx)]
            .into_iter()
            .chain(self.switches(cx))
            .collect();
        let lens = button_icon("search").into_any_element();
        let search = h_flex()
            .gap(rems_from_px(8_f32))
            .child(field_box(
                &self.field,
                Some(lens),
                search_end,
                self.invalid,
                cx,
            ))
            .child(
                h_flex()
                    .flex_none()
                    .w(rems_from_px(COUNT_WIDTH))
                    .justify_end()
                    .gap_1()
                    .when(self.slow, |column| {
                        column.child(Spinner::new(IconSize::Small))
                    })
                    .child(
                        Label::new(count)
                            .size(LabelSize::Custom(rems_from_px(12_f32)))
                            .color(Color::Muted)
                            .single_line(),
                    ),
            );
        let replace = (self.mode == SearchMode::Replace).then(|| {
            h_flex()
                .gap(rems_from_px(8_f32))
                .child(field_box(
                    &self.replace,
                    None,
                    vec![self.keep_case_button(cx)],
                    false,
                    cx,
                ))
                .child(div().flex_none().w(rems_from_px(COUNT_WIDTH)))
        });
        v_flex()
            .flex_none()
            .px(rems_from_px(12_f32))
            .pt(rems_from_px(12_f32))
            .pb(rems_from_px(8_f32))
            .gap(rems_from_px(6_f32))
            .child(search)
            .children(replace)
            .child(self.scope_row(cx))
    }

    fn scope_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.weak_entity();
        let scope = Segmented::new(
            "file-search-scope",
            &self.scope_focus,
            [
                (SharedString::from("In Project"), IconName::ListTree),
                (SharedString::from("Directory"), IconName::Folder),
            ],
            usize::from(self.in_folder),
            move |index, _, cx| {
                this.update(cx, |this, cx| this.set_scope(index == 1, cx))
                    .ok();
            },
        );
        let folder = self.in_folder.then(|| {
            let icon = Icon::new(IconName::Folder)
                .size(IconSize::Small)
                .color(Color::Muted)
                .into_any_element();
            field_box(&self.folder, Some(icon), Vec::new(), false, cx)
        });
        let filter = button_icon("list-filter").into_any_element();
        h_flex()
            .gap(rems_from_px(8_f32))
            .child(scope)
            .children(folder)
            .when(!self.in_folder, |row| row.child(div().flex_1()))
            .child(
                h_flex()
                    .flex_none()
                    .w(rems_from_px(260_f32))
                    .child(field_box(&self.mask, Some(filter), Vec::new(), false, cx)),
            )
    }

    fn history_button(&self, cx: &mut Context<Self>) -> AnyElement {
        ButtonLike::new("file-search-history")
            .width(rems_from_px(24_f32))
            .child(button_icon("chevron-down"))
            .tooltip(tip_with_keys("Search history", "alt-down"))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.open_history(window, cx)))
            .into_any_element()
    }

    /// Match case, Match whole word and Use regular expression, as in the editor's find bar.
    fn switches(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let options = self.options;
        [
            (
                ("file-search-case", "case-sensitive", "Match case"),
                options.match_case,
                Switch::Case,
            ),
            (
                ("file-search-word", "whole-word", "Match whole word"),
                options.whole_word,
                Switch::Word,
            ),
            (
                ("file-search-regex", "regex", "Use regular expression"),
                options.regex,
                Switch::Regex,
            ),
        ]
        .into_iter()
        .map(|((id, icon, tip), on, switch)| {
            ButtonLike::new(id)
                .width(rems_from_px(24_f32))
                .toggle_state(on)
                .child(button_icon(icon))
                .tooltip(Tooltip::text(tip))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle(switch, cx)))
                .into_any_element()
        })
        .collect()
    }

    /// Preserve case: off and dimmed while Regex is on.
    fn keep_case_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let regex = self.options.regex;
        ButtonLike::new("file-search-keep-case")
            .width(rems_from_px(24_f32))
            .toggle_state(self.preserve_case && !regex)
            .disabled(regex)
            .child(
                Label::new("AB")
                    .size(LabelSize::XSmall)
                    .weight(FontWeight::SEMIBOLD)
                    .color(Color::Muted),
            )
            .tooltip(Tooltip::text("Preserve case"))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle(Switch::KeepCase, cx)))
            .into_any_element()
    }

    /// The terms that ran, newest first; one puts it in the field and searches.
    pub(super) fn open_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let history = search_history(cx);
        if history.is_empty() {
            return;
        }
        let this = cx.weak_entity();
        let menu = ContextMenu::build(window, cx, move |menu, _, _| {
            history.into_iter().fold(menu, |menu, term| {
                let this = this.clone();
                menu.entry(term.clone(), None, move |window, cx| {
                    this.update(cx, |this, cx| {
                        this.field.set_text(term.clone(), window, cx);
                        window.focus(&this.field.focus_handle(cx), cx);
                        this.run_search(cx);
                    })
                    .ok();
                })
            })
        });
        // Under the search field: the dialog sits in the middle of the window.
        let size = window.viewport_size();
        let (width, height) = (f32::from(size.width), f32::from(size.height));
        let (dialog_width, dialog_height) = sheet_fill_size(width, height);
        let left = (width - dialog_width) / 2. + 12.;
        let top = (height - dialog_height) / 2. + 36. + 12. + 30.;
        MenuLayer::open(menu, point(px(left), px(top)), window, cx);
    }
}

/// A 30 px field with an icon at the left and buttons at its right end. `invalid` gives it the
/// error border, as a field with a wrong value has.
fn field_box(
    text_box: &TextBox,
    lead: Option<AnyElement>,
    end: Vec<AnyElement>,
    invalid: bool,
    cx: &App,
) -> Div {
    let colors = cx.theme().colors();
    let border = if invalid {
        cx.theme().status().error
    } else {
        colors.border
    };
    h_flex()
        .flex_1()
        .min_w_0()
        .h(rems_from_px(30_f32))
        .pl(rems_from_px(8_f32))
        .pr(rems_from_px(3_f32))
        .gap(rems_from_px(4_f32))
        .rounded(rems_from_px(5_f32))
        .border_1()
        .border_color(border)
        .bg(colors.editor_background)
        .children(lead)
        .child(div().flex_1().min_w_0().child(text_box.clone()))
        .children(end)
}
