//! The header of the editor tab (T-0425, design A "Breadcrumbs"): on the left the file icon,
//! the folders as crumbs, the name and the outline items around the caret; on the right the
//! view switch, the tools, the draft actions, Close and Terminals.

use gpui::{AnyView, ClickEvent, FontWeight};
use ui::{ButtonLike, Tooltip, prelude::*};

use super::file_drafts::can_save;
use super::file_editor::FileEditor;
use super::file_icon_view::file_icon;
use crate::app::commands::shortcut_of;
use crate::app::view_rules::WorkspaceTab;
use crate::components::button_style::{action_button, button_icon, key_hint, quiet_button};
use crate::components::chips::tip_with_keys;
use crate::components::colors::signal;
use crate::components::icons::icon_path;
use crate::components::terminals_button::{terminals_button, terminals_icon_button};
use crate::git::change_rules::split_path;
use crate::tasks::state_filter::width_probe;

/// Also the height of the Docs file bar (T-0426).
pub const HEADER_HEIGHT: f32 = 34.;
pub const TOOL_SIZE: f32 = 24.;
/// Below this header width Terminals shows only its icon.
pub const TERMINALS_LABEL_FROM: f32 = 720.;

/// The folders of `path`, outer first; none for a file at the root.
pub fn header_crumbs(path: &str) -> Vec<&str> {
    split_path(path)
        .0
        .split('/')
        .filter(|part| !part.is_empty())
        .collect()
}

impl FileEditor {
    pub(super) fn render_header(&self, stale: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let has_draft = self.draft_ref(cx).is_some();
        let can = can_save(self.draft_ref(cx), stale, self.saving);
        let narrow = self
            .header_width
            .read(cx)
            .is_some_and(|width| width < TERMINALS_LABEL_FROM);
        let colors = cx.theme().colors();
        let dashboard = self.dashboard.clone();
        let show_terminals = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            dashboard.update(cx, |d, cx| d.pick_tab(WorkspaceTab::Terminal, cx));
        };
        h_flex()
            .relative()
            .h(rems_from_px(HEADER_HEIGHT))
            .flex_none()
            .items_center()
            .gap(rems_from_px(6.0_f32))
            .pl_3()
            .pr(rems_from_px(10.0_f32))
            .bg(colors.editor_background)
            .border_b_1()
            .border_color(colors.border_variant)
            .child(width_probe(&self.header_width))
            .child(self.crumbs(cx))
            .children(self.view_switch(cx))
            .children(self.wrap_button(cx))
            .child(
                tool_button("file-find", "search", "Find", IconSize::Small)
                    .tooltip(tool_tip("Find", "editor.find"))
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.find(false, window, cx)
                        }),
                    ),
            )
            .child(
                tool_button("file-outline", "list-tree", "Go to symbol", IconSize::Small)
                    .tooltip(tool_tip("Go to symbol", "editor.outline"))
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| this.outline(window, cx)),
                    ),
            )
            .child(divider(cx))
            .children(has_draft.then(|| {
                Label::new("Modified")
                    .size(LabelSize::XSmall)
                    .color(Color::Custom(signal(cx).fg))
            }))
            .child(
                quiet_button("file-revert", "Revert")
                    .label_size(LabelSize::Small)
                    .height(rems_from_px(TOOL_SIZE).into())
                    .disabled(!has_draft)
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| this.revert(window, cx)),
                    ),
            )
            .child(
                action_button("file-save", "Save")
                    .label_size(LabelSize::Small)
                    .height(rems_from_px(TOOL_SIZE).into())
                    .key_binding(key_hint("mod-s", !can))
                    .disabled(!can)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.save(cx))),
            )
            .child(divider(cx))
            .child(
                tool_button("file-close", "x", "Close the file", IconSize::XSmall)
                    .tooltip(Tooltip::text("Close the file"))
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| this.close(window, cx)),
                    ),
            )
            .child(if narrow {
                terminals_icon_button("editor-terminals")
                    .on_click(show_terminals)
                    .into_any_element()
            } else {
                terminals_button("editor-terminals")
                    .on_click(show_terminals)
                    .into_any_element()
            })
    }

    /// Icon, folders, name and symbol. Only the folders and the symbol truncate: the name and
    /// the icon keep their size.
    fn crumbs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let folders = header_crumbs(&self.path);
        let folder_text = (!folders.is_empty()).then(|| {
            let mut text = folders.join(" › ");
            text.push_str(" ›");
            text
        });
        let symbol = self.symbol.clone().filter(|_| !self.rendered);
        h_flex()
            .flex_1()
            .min_w_0()
            .gap_1()
            .overflow_hidden()
            .child(file_icon(&self.path, cx).size(rems_from_px(14.0_f32)))
            .children(folder_text.map(|text| {
                div().min_w_0().child(
                    Label::new(text)
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .truncate(),
                )
            }))
            .child(
                div().flex_none().child(
                    Label::new(split_path(&self.path).1.to_owned())
                        .size(LabelSize::Small)
                        .weight(FontWeight::MEDIUM),
                ),
            )
            .children(symbol.map(|symbol| {
                let this = cx.entity();
                let hover = cx.theme().colors().ghost_element_hover;
                // Not a ButtonLike: a button never shrinks, so the text could not end in "…".
                h_flex()
                    .id("file-symbol")
                    .min_w_0()
                    .overflow_hidden()
                    .gap_1()
                    .px_0p5()
                    .rounded_sm()
                    .cursor_pointer()
                    .hover(move |style| style.bg(hover))
                    .tooltip(tool_tip("Go to symbol", "editor.outline"))
                    .on_click(move |_, window, cx| {
                        this.update(cx, |this, cx| this.outline(window, cx))
                    })
                    .child(chevron())
                    .child(
                        Icon::from_path(icon_path("braces"))
                            .size(IconSize::XSmall)
                            .color(Color::Accent),
                    )
                    .child(
                        div().min_w_0().child(
                            Label::new(symbol)
                                .size(LabelSize::Small)
                                .color(Color::Muted)
                                .truncate(),
                        ),
                    )
            }))
    }
}

/// A 24 px square icon button of the header.
pub(super) fn tool_button(
    id: &'static str,
    icon: &str,
    label: &'static str,
    size: IconSize,
) -> ButtonLike {
    ButtonLike::new(id)
        .width(rems_from_px(TOOL_SIZE))
        .height(rems_from_px(TOOL_SIZE).into())
        .aria_label(label)
        .child(button_icon(icon).size(size))
}

/// Builds a tooltip view, as `.tooltip(...)` takes it.
type TipBuilder = Box<dyn Fn(&mut Window, &mut App) -> AnyView + 'static>;

fn tool_tip(title: &'static str, command: &str) -> TipBuilder {
    match shortcut_of(command) {
        Some(keys) => Box::new(tip_with_keys(title, keys)),
        None => Box::new(Tooltip::text(title)),
    }
}

fn chevron() -> Icon {
    Icon::from_path(icon_path("chevron-right"))
        .size(IconSize::Indicator)
        .color(Color::Placeholder)
}

pub fn divider(cx: &App) -> Div {
    div()
        .flex_none()
        .w_px()
        .h(rems_from_px(16.0_f32))
        .bg(cx.theme().colors().border)
}
