//! The files the user marked as viewed: `Shift+V` or the toolbar's check marks the shown file, a
//! row shows its mark. The daemon keeps each mark with the content the diff showed, so a file
//! that changed since has a mark of its own. A mark is the same in both scopes.

use std::collections::HashMap;

use gpui::{ClickEvent, Task};
use natamux_proto::workspaces::viewed_files::ViewedFile;
use natamux_proto::workspaces::workspace::ChangeEntry;
use ui::{Indicator, Tooltip, prelude::*};

use super::ChangesView;
use super::rows::zed_button;
use crate::components::chips::tip_with_keys;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mark {
    Viewed,
    Changed,
}

impl Mark {
    pub fn label(self) -> &'static str {
        match self {
            Mark::Viewed => "Viewed",
            Mark::Changed => "Changed since viewed",
        }
    }
}

/// The marks of the shown task.
#[derive(Default)]
pub(super) struct Viewed {
    files: HashMap<String, Mark>,
    _read: Option<Task<()>>,
}

impl Viewed {
    pub fn mark(&self, path: &str) -> Option<Mark> {
        self.files.get(path).copied()
    }

    /// How many files of `list` are viewed and did not change since.
    pub fn count(&self, list: &[ChangeEntry]) -> usize {
        if self.files.is_empty() {
            return 0;
        }
        list.iter()
            .filter(|entry| self.mark(&entry.path) == Some(Mark::Viewed))
            .count()
    }
}

impl ChangesView {
    /// The task's marks, compared with its files now. A failed read keeps what is shown.
    pub(super) fn read_viewed(&mut self, cx: &mut Context<Self>) {
        let (Some(id), Some(source)) = (
            self.task_id.clone(),
            self.dashboard.read(cx).source().cloned(),
        ) else {
            return;
        };
        let answer = source.viewed_files(&id);
        self.viewed._read = Some(cx.spawn(async move |this, cx| {
            let Ok(files) = answer.await else { return };
            this.update(cx, |this, cx| {
                if this.task_id.as_deref() == Some(id.as_str()) {
                    this.set_viewed(files, cx);
                }
            })
            .ok();
        }));
    }

    fn set_viewed(&mut self, files: Vec<ViewedFile>, cx: &mut Context<Self>) {
        let files: HashMap<String, Mark> = files
            .into_iter()
            .map(|file| {
                let mark = if file.changed {
                    Mark::Changed
                } else {
                    Mark::Viewed
                };
                (file.path, mark)
            })
            .collect();
        if self.viewed.files != files {
            self.viewed.files = files;
            cx.notify();
        }
    }

    /// The shown file and the content its diff shows; None until the diff is read.
    fn shown_content(&self, cx: &App) -> Option<(String, String)> {
        let path = self.shown_path(cx)?;
        let file = self.file.as_ref().filter(|file| file.path == path)?;
        let diff = file.diff.as_ref()?.as_ref().ok()?;
        Some((path, diff.content_id.clone()?))
    }

    /// Marks the shown file as viewed, or takes the mark away. A file that changed since is
    /// marked again.
    pub(super) fn toggle_viewed(&mut self, cx: &mut Context<Self>) {
        let (Some(id), Some((path, content))) = (self.task_id.clone(), self.shown_content(cx))
        else {
            return;
        };
        let viewed = self.viewed.mark(&path) == Some(Mark::Viewed);
        let seen = (!viewed).then_some(content);
        let answer = self
            .dashboard
            .update(cx, |dashboard, cx| dashboard.mark_viewed(&id, &path, seen, cx));
        cx.spawn(async move |this, cx| {
            // The dashboard showed the error.
            let Ok(files) = answer.await else { return };
            this.update(cx, |this, cx| {
                if this.task_id.as_deref() == Some(id.as_str()) {
                    // A read asked for before this write must not bring the old marks back.
                    this.viewed._read = None;
                    this.set_viewed(files, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// The toolbar's check: on while the shown file is viewed and did not change since.
    pub(super) fn viewed_toggle(
        &self,
        path: &str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        zed_button("diff-viewed", IconName::Check)
            .toggle_state(self.viewed.mark(path) == Some(Mark::Viewed))
            .disabled(self.shown_content(cx).is_none())
            .tooltip(tip_with_keys("Mark as viewed", "Shift+V"))
            .on_click(cx.listener(|view, _: &ClickEvent, _, cx| view.toggle_viewed(cx)))
    }
}

/// The mark in a file row: a check, or a dot for a file that changed since.
pub(super) fn mark_icon(path: &str, mark: Mark) -> impl IntoElement + use<> {
    let shape = match mark {
        Mark::Viewed => Icon::new(IconName::Check)
            .size(IconSize::XSmall)
            .color(Color::Muted)
            .into_any_element(),
        Mark::Changed => Indicator::dot().color(Color::Accent).into_any_element(),
    };
    h_flex()
        .id(SharedString::from(format!("viewed-{path}")))
        .flex_none()
        .size_3()
        .justify_center()
        .tooltip(Tooltip::text(mark.label()))
        .child(shape)
}
