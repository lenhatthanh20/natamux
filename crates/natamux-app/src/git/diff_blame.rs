//! Annotate with Git Blame in the Changes tab: each time the diff view has new sides or a new
//! text, they get the blame menu (and the labels again while it is on). A failure is a toast.

use std::rc::Rc;

use gpui::{Entity, Subscription};
use natamux_proto::workspaces::changes::ImageSide;
use ui::prelude::*;

use super::blame_marks::{BlameFailed, BlameMarks};
use super::changes_view::ChangesView;
use super::code_target::BlameTarget;
use super::diff_view::{DiffEvent, DiffView};
use crate::components::toast_rules::ToastTone;

impl ChangesView {
    pub(super) fn blame_subscriptions(
        diff: &Entity<DiffView>,
        marks: &Entity<BlameMarks>,
        cx: &mut Context<Self>,
    ) -> Vec<Subscription> {
        vec![
            cx.subscribe(diff, |view, diff, event: &DiffEvent, cx| {
                if *event == DiffEvent::Ready {
                    view.attach_blame(&diff, cx);
                }
            }),
            cx.subscribe(marks, |view, _, failed: &BlameFailed, cx| {
                view.dashboard.update(cx, |dashboard, cx| {
                    dashboard.toast(&failed.0, ToastTone::Error, None, cx)
                });
            }),
        ]
    }

    fn attach_blame(&mut self, diff: &Entity<DiffView>, cx: &mut Context<Self>) {
        let source = self.dashboard.read(cx).source().cloned();
        let (Some(file), Some(source)) = (&self.file, source) else {
            return;
        };
        let (task_id, path, scope) = (file.task_id.clone(), file.path.clone(), self.scope());
        let editors = diff.read(cx).blame_editors(cx);
        self.blame.update(cx, |marks, cx| {
            marks.attach(source, (&task_id, &path, scope), editors, cx)
        });
    }
}

impl DiffView {
    /// The working tree at the right (or alone), and what it is compared with at the left.
    fn blame_editors(&self, _: &App) -> Vec<(Rc<dyn BlameTarget>, ImageSide)> {
        let Some(sides) = &self.sides else {
            return Vec::new();
        };
        let right: Rc<dyn BlameTarget> = Rc::new(sides.right.clone());
        let mut editors = vec![(right, ImageSide::Modified)];
        if let Some(left) = &sides.left {
            editors.push((Rc::new(left.clone()), ImageSide::Original));
        }
        editors
    }
}
