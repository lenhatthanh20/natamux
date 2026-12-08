//! The shown file of the Docs tab: its header, the stale line, and the body (edit box, source,
//! Markdown, an image, or the empty state). The header ends with the Terminals button (T-0183).
//! Only Markdown has Rendered | Source; an HTML file opens in the browser (T-0422).

use std::path::{Path, PathBuf};

use gpui::Entity;
use natamux_proto::stages::actions::STAGE_DIR;
use ui::prelude::*;

use super::docs_rules::{
    DocControls, DocKind, EMPTY_TEXT, NOT_TEXT_LINE, STALE_LINE, doc_controls, doc_kind, is_stale,
};
use super::docs_tab::DocsTab;
use crate::app::dashboard::Dashboard;
use crate::app::view_rules::WorkspaceTab;
use crate::components::button_style::{action_button, busy as busy_button, quiet_button};
use crate::components::colors::signal;
use crate::components::segmented::Segmented;
use crate::components::skeleton::{Loading, SkeletonList};
use crate::components::terminals_button::terminals_button;
use crate::text_view::code_view::CodeView;

impl DocsTab {
    pub(super) fn source_view(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let editor = match &self.source {
            Some((editor, _)) => editor.clone(),
            None => CodeView::plain(true, window, cx).text_box(),
        };
        if self.source.as_ref().is_none_or(|(_, shown)| shown != text) {
            editor.set_text(text.to_owned(), window, cx);
            self.source = Some((editor.clone(), text.to_owned()));
        }
        div()
            .debug_selector(|| "docs-source".into())
            .size_full()
            .min_h_0()
            .p_3()
            .child(editor)
            .into_any_element()
    }

    pub(super) fn header(&self, name: &str, cx: &mut Context<Self>) -> AnyElement {
        let draft = self.store.read(cx).doc(&self.task_id, name).is_some();
        let busy = self.saving;
        let row = h_flex()
            .min_h(rems_from_px(40.0_f32))
            .flex_none()
            .flex_wrap()
            .gap_2()
            .px_3()
            .border_b_1()
            .border_color(cx.theme().colors().border)
            .child(
                Label::new(name.to_owned())
                    .size(LabelSize::Small)
                    .buffer_font(cx)
                    .color(Color::Muted),
            )
            .child(div().flex_1());
        if draft {
            return row
                .child(
                    quiet_button("docs-cancel", "Cancel")
                        .label_size(LabelSize::Small)
                        .on_click(cx.listener(|this, _, window, cx| this.cancel(window, cx))),
                )
                .child(
                    busy_button(action_button("docs-save", "Save"), busy)
                        .label_size(LabelSize::Small)
                        .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                )
                .child(terminals_to_main(&self.dashboard))
                .into_any_element();
        }
        let source = self.dashboard.read(cx).view().docs_source;
        let dashboard = self.dashboard.clone();
        let off = self.text_of(name).is_none() && self.modified_of(name).is_some();
        let own = name.to_owned();
        let (controls, page) = self.controls(name, cx);
        let page_name = name.to_owned();
        row.when(controls.switch, |row| {
            row.child(Segmented::new(
                "docs-view",
                &self.view_focus,
                [
                    ("Rendered".into(), IconName::FileMarkdown),
                    ("Source".into(), IconName::FileCode),
                ],
                usize::from(source),
                move |index, _, cx| {
                    dashboard.update(cx, |d, cx| d.set_docs_source(index == 1, cx));
                },
            ))
        })
        .when_some(page, |row, page| {
            row.child(
                quiet_button("docs-open-browser", "Open in browser")
                    .label_size(LabelSize::Small)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_in_browser(&page, &page_name, cx)
                    })),
            )
        })
        .when(controls.edit, |row| {
            row.child(
                action_button("docs-edit", "Edit")
                    .label_size(LabelSize::Small)
                    .disabled(off)
                    .on_click(cx.listener(move |this, _, _, cx| this.start_edit(&own, cx))),
            )
        })
        .child(terminals_to_main(&self.dashboard))
        .into_any_element()
    }

    /// The header buttons of `name`, and the real path that Open in browser opens.
    pub(super) fn controls(&self, name: &str, cx: &App) -> (DocControls, Option<PathBuf>) {
        let kind = doc_kind(name, self.text_of(name));
        // The real file, so links to files beside it work; an archived task has no such folder.
        let workspace = self
            .dashboard
            .read(cx)
            .data
            .task(&self.task_id)
            .and_then(|task| task.workspace.as_deref())
            .map(|workspace| Path::new(workspace).join(STAGE_DIR).join(name));
        let controls = doc_controls(kind, self.text_failed(name), workspace.is_some());
        (controls, workspace.filter(|_| controls.open_in_browser))
    }

    pub(super) fn text_failed(&self, name: &str) -> bool {
        self.text_error.as_ref().is_some_and(|(own, _)| own == name)
    }

    pub(super) fn body(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Some(edit) = self.edit.as_ref().filter(|edit| edit.name == name) {
            return div()
                .size_full()
                .min_h_0()
                .p_3()
                .child(edit.editor.clone())
                .into_any_element();
        }
        if doc_kind(name, None) == DocKind::Image {
            return self.stage_image_body(name);
        }
        if let Some((_, message)) = self.text_error.as_ref().filter(|(own, _)| own == name) {
            return div()
                .p_4()
                .child(Label::new(message.clone()).color(Color::Error))
                .into_any_element();
        }
        let Some(text) = self.text_of(name).map(str::to_owned) else {
            if self.modified_of(name).is_none() {
                return div().into_any_element();
            }
            return Loading::new("docs-loading", true, SkeletonList::new(6, 28.))
                .content(div())
                .into_any_element();
        };
        match doc_kind(name, Some(&text)) {
            DocKind::Binary => div()
                .debug_selector(|| "docs-not-text".into())
                .p_4()
                .child(Label::new(NOT_TEXT_LINE).color(Color::Muted))
                .into_any_element(),
            DocKind::Markdown if !self.dashboard.read(cx).view().docs_source => {
                self.markdown.set_text(&text, cx);
                self.markdown.view(window, cx)
            }
            _ => self.source_view(&text, window, cx),
        }
    }

    pub(super) fn section(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let stale = self
            .store
            .read(cx)
            .doc(&self.task_id, name)
            .is_some_and(|draft| is_stale(draft, self.modified_of(name).as_deref()));
        let line = stale.then(|| {
            div()
                .flex_none()
                .px_3()
                .py_1p5()
                .border_b_1()
                .border_color(cx.theme().colors().border)
                .child(
                    Label::new(STALE_LINE)
                        .size(LabelSize::Small)
                        .color(Color::Custom(signal(cx).fg)),
                )
        });
        v_flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(self.header(name, cx))
            .children(line)
            .child(div().flex_1().min_h_0().child(self.body(name, window, cx)))
            .into_any_element()
    }

    pub(super) fn empty(&self, cx: &mut Context<Self>) -> AnyElement {
        v_flex()
            .p_4()
            .gap_3()
            .items_start()
            .child(Label::new(EMPTY_TEXT).color(Color::Muted))
            .child(
                action_button("docs-write-first", "Write context.md")
                    .label_size(LabelSize::Small)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.start_new = true;
                        this.start_edit(super::docs_rules::FIRST_FILE, cx);
                    })),
            )
            .child(self.attachment_rows(true, cx))
            .into_any_element()
    }
}

/// The Terminals button of the file bars: main shows the terminals again.
pub(super) fn terminals_to_main(dashboard: &Entity<Dashboard>) -> Button {
    let dashboard = dashboard.clone();
    terminals_button("docs-terminals").on_click(move |_, _, cx| {
        dashboard.update(cx, |d, cx| d.pick_tab(WorkspaceTab::Terminal, cx));
    })
}
