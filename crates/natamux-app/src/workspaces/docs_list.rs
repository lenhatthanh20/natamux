//! The list of Docs (`DocsTab.tsx` `nav`; the left column, or the details panel since T-0183):
//! the stage files, then the attachments, and the image view an attached image opens in place of
//! the file. A stage image file draws the same way (T-0422).

use std::sync::Arc;

use gpui::{FontWeight, Image, ImageFormat, ObjectFit, Stateful, img};
use natamux_core::tasks::attachments::preview_type_of;
use natamux_proto::stages::actions::StageFile;
use natamux_proto::tasks::attachments::Attachment;
use ui::prelude::*;

use super::docs_rules::{ATTACHMENT_CRUMB, DocDraft, attachment_meta};
use super::docs_tab::DocsTab;
use crate::app::clock::now_ms;
use crate::app::source::reason;
use crate::app::view_rules::WorkspaceTab;
use crate::components::colors::signal;
use crate::components::icons::icon_path;
use crate::components::text_size::row_text;
use crate::files::file_editor_header::divider;
use crate::files::file_icon_view::file_icon;
use crate::tasks::task_time::{AgeStyle, format_age};

type ImageRead = Option<Result<Arc<Image>, String>>;

/// An attached image shown in place of the file; `read` is None while it loads.
pub(super) struct ShownAttachment {
    pub name: String,
    pub read: ImageRead,
}

/// The image of a stage image file, for its name and `modified_at`.
pub(super) struct StageImage {
    pub key: (String, String),
    pub read: ImageRead,
}

impl DocsTab {
    pub(super) fn list_column(
        &self,
        entries: &[StageFile],
        current: &str,
        fill: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rows: Vec<AnyElement> = entries
            .iter()
            .map(|file| {
                let name = file.name.clone();
                let edited = self
                    .store
                    .read(cx)
                    .doc(&self.task_id, &file.name)
                    .is_some_and(DocDraft::is_dirty);
                let look = DocRow {
                    id: SharedString::from(format!("doc-{name}")),
                    icon: file_icon(&file.name, cx).into_any_element(),
                    name: file.name.clone(),
                    edited,
                    right: format_age(&file.modified_at, now_ms(), AgeStyle::Short, 0),
                    picked: file.name == current && self.image.is_none(),
                };
                doc_row(look, cx)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.pick(name.clone(), cx);
                        this.show_docs(cx);
                    }))
                    .into_any_element()
            })
            .collect();
        v_flex()
            .id("docs-list")
            .debug_selector(|| "docs-list".into())
            .when(fill, |list| list.w_full())
            .when(!fill, |list| {
                list.w(rems_from_px(208.0_f32))
                    .border_r_1()
                    .border_color(cx.theme().colors().border)
            })
            .flex_none()
            .h_full()
            .p_1()
            .gap_px()
            .overflow_y_scroll()
            .children(rows)
            .child(self.attachment_rows(false, cx))
            .into_any_element()
    }

    /// `all_download`: with no stage file every attachment downloads, as the web lists them.
    pub(super) fn attachment_rows(&self, all_download: bool, cx: &mut Context<Self>) -> AnyElement {
        if self.attachments.is_empty() {
            return div().into_any_element();
        }
        let rows: Vec<AnyElement> = self
            .attachments
            .iter()
            .map(|item| {
                let download = all_download || item.kind.is_none();
                let icon = if download {
                    Icon::from_path(icon_path("download"))
                        .size(IconSize::Small)
                        .color(Color::Muted)
                        .into_any_element()
                } else {
                    file_icon(&item.name, cx).into_any_element()
                };
                let look = DocRow {
                    id: SharedString::from(format!("attachment-{}", item.name)),
                    icon,
                    name: item.name.clone(),
                    edited: false,
                    right: attachment_meta(item.size, download),
                    picked: self
                        .image
                        .as_ref()
                        .is_some_and(|image| image.name == item.name),
                };
                let own = item.clone();
                doc_row(look, cx)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_attachment(own.clone(), all_download, cx)
                    }))
                    .into_any_element()
            })
            .collect();
        v_flex()
            .w_full()
            .gap_px()
            .child(
                h_flex().h(rems_from_px(ROW_HEIGHT)).px_2().child(
                    Label::new("ATTACHMENTS")
                        .size(LabelSize::Custom(rems_from_px(11_f32)))
                        .weight(FontWeight::SEMIBOLD)
                        .color(Color::Muted),
                ),
            )
            .children(rows)
            .into_any_element()
    }

    /// A picked row makes main show Docs, also when the list sits in the details panel.
    fn show_docs(&self, cx: &mut Context<Self>) {
        self.dashboard
            .update(cx, |d, cx| d.pick_tab(WorkspaceTab::Docs, cx));
    }

    /// An image opens in the tab; any other file downloads.
    fn open_attachment(&mut self, item: Attachment, all_download: bool, cx: &mut Context<Self>) {
        let Some(kind) = item.kind.clone().filter(|_| !all_download) else {
            self.download(item, cx);
            return;
        };
        let Some(source) = self.dashboard.read(cx).source().cloned() else {
            return;
        };
        self.show_docs(cx);
        let name = item.name;
        self.image = Some(ShownAttachment {
            name: name.clone(),
            read: None,
        });
        let answer = source.read_attachment(&self.task_id, &name);
        cx.spawn(async move |this, cx| {
            let read = answer
                .await
                .map(|bytes| Arc::new(Image::from_bytes(image_format(&kind), bytes)))
                .map_err(|error| reason(&error));
            this.update(cx, |this, cx| {
                // A file picked meanwhile leaves the view.
                if let Some(shown) = this.image.as_mut().filter(|shown| shown.name == name) {
                    shown.read = Some(read);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Reads the bytes of a stage image when it is new or its time changed. The old image stays
    /// until the new one is read.
    pub(super) fn ensure_image(&mut self, key: (String, String), cx: &mut Context<Self>) {
        if self
            .stage_image
            .as_ref()
            .is_some_and(|shown| shown.key == key)
        {
            return;
        }
        let Some(source) = self.dashboard.read(cx).source().cloned() else {
            return;
        };
        let kept = self.stage_image.take().filter(|shown| shown.key.0 == key.0);
        self.stage_image = Some(StageImage {
            key: key.clone(),
            read: kept.and_then(|shown| shown.read),
        });
        let format = image_format(preview_type_of(&key.0).unwrap_or_default());
        let answer = source.read_stage_file_bytes(&self.task_id, &key.0);
        cx.spawn(async move |this, cx| {
            let read = answer
                .await
                .map(|bytes| Arc::new(Image::from_bytes(format, bytes)))
                .map_err(|error| reason(&error));
            this.update(cx, |this, cx| {
                // Another file or a newer time has its own read.
                if let Some(shown) = this.stage_image.as_mut().filter(|shown| shown.key == key) {
                    shown.read = Some(read);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// The body of a stage image file.
    pub(super) fn stage_image_body(&self, name: &str) -> AnyElement {
        let read = self
            .stage_image
            .as_ref()
            .filter(|shown| shown.key.0 == name)
            .and_then(|shown| shown.read.as_ref());
        v_flex()
            .size_full()
            .min_h_0()
            .child(image_body("docs-stage-image", read))
            .into_any_element()
    }

    pub(super) fn image_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(shown) = &self.image else {
            return div().into_any_element();
        };
        let size = self
            .attachments
            .iter()
            .find(|item| item.name == shown.name)
            .map(|item| attachment_meta(item.size, false));
        let bar = self
            .file_bar(&shown.name, ATTACHMENT_CRUMB, size, cx)
            .child(divider(cx))
            .child(self.terminals_end(cx));
        v_flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(bar)
            .child(image_body("docs-image", shown.read.as_ref()))
            .into_any_element()
    }
}

const ROW_HEIGHT: f32 = 28.;

/// What one row of the list shows.
struct DocRow {
    id: SharedString,
    icon: AnyElement,
    name: String,
    edited: bool,
    /// The age of a stage file, the size of an attachment.
    right: String,
    picked: bool,
}

/// One line, as a row of the Files tab (`tree_row`): icon, name, `edited`, then the right text.
/// The caller adds the click.
fn doc_row(row: DocRow, cx: &App) -> Stateful<Div> {
    let colors = cx.theme().colors();
    let (hover, selected) = (colors.ghost_element_hover, colors.ghost_element_selected);
    let selector = row.id.clone();
    h_flex()
        .id(row.id)
        .debug_selector(move || selector.to_string())
        .w_full()
        .h(rems_from_px(ROW_HEIGHT))
        .flex_none()
        .pl_1()
        .pr_2()
        .gap_1p5()
        .rounded_sm()
        .cursor_pointer()
        .hover(move |this| this.bg(hover))
        .when(row.picked, move |this| this.bg(selected))
        .child(
            div()
                .w(rems_from_px(16.0_f32))
                .flex_none()
                .flex()
                .justify_center()
                .child(row.icon),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(Label::new(row.name).size(row_text()).truncate()),
        )
        .when(row.edited, |this| {
            this.child(
                Label::new("edited")
                    .size(LabelSize::XSmall)
                    .color(Color::Custom(signal(cx).fg)),
            )
        })
        .child(
            Label::new(row.right)
                .size(LabelSize::Small)
                .color(Color::Muted)
                .single_line(),
        )
}

/// An image that scrolls, "Loading the image" while `read` is None, or the error.
fn image_body(id: &'static str, read: Option<&Result<Arc<Image>, String>>) -> AnyElement {
    let body = match read {
        None => Label::new("Loading the image")
            .color(Color::Muted)
            .into_any_element(),
        Some(Err(message)) => Label::new(message.clone())
            .color(Color::Error)
            .into_any_element(),
        Some(Ok(image)) => img(image.clone())
            .max_w_full()
            .object_fit(ObjectFit::Contain)
            .into_any_element(),
    };
    div()
        .id(id)
        .debug_selector(move || id.into())
        .flex_1()
        .min_h_0()
        .p_4()
        .overflow_scroll()
        .child(body)
        .into_any_element()
}

fn image_format(kind: &str) -> ImageFormat {
    match kind {
        "image/jpeg" => ImageFormat::Jpeg,
        "image/gif" => ImageFormat::Gif,
        "image/webp" => ImageFormat::Webp,
        "image/svg+xml" => ImageFormat::Svg,
        _ => ImageFormat::Png,
    }
}
