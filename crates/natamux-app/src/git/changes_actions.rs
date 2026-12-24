//! The keys of the Changes tab (`lib/commands`): Refresh (Shift+R), the previous and next file
//! (`[`, `]`), mark the shown file as viewed (Shift+V), the previous and next change (Shift+F7,
//! F7, Shift+Alt+F5, Alt+F5; on into the next file at the edge), comment or Ask agent
//! (Mod+Shift+A), roll back the shown file (Mod+Alt+Z) and draft the commit message
//! (Mod+Shift+G in the commit box), add a review comment (Mod+Enter in the comment box) and
//! send them (Mod+Alt+Enter), and undo the last revert arrow (Mod+Z in the diff). Tab goes to the
//! scope switch (`changes_scope.rs`).

use gpui::Focusable;
use ui::prelude::*;

use super::ChangesView;
use crate::app::shortcuts::{
    AddReviewComment, CommentOnDiff, DraftCommit, NextChange, NextFile, PrevChange, PrevFile,
    RefreshChanges, RollbackFile, SendReviewComments, ToggleViewed, UndoMove,
};
use crate::components::toast_rules::ToastTone;
use crate::components::toasts::toast;
use crate::git::change_rules::{BodyKind, Step, step_file};
use crate::git::diff_cursor::Walk;

impl ChangesView {
    /// Refresh: the list past the daemon's cache, and the shown file again.
    pub(super) fn refresh(&mut self, cx: &mut Context<Self>) {
        // The workspace view updates this view back, so it runs after this update ends.
        let workspace = self.workspace.clone();
        cx.defer(move |cx| {
            workspace
                .update(cx, |workspace, cx| workspace.read_git_fresh(cx))
                .ok();
        });
    }

    /// `[` and `]`: files in the panel's order; they stop at the ends.
    pub(super) fn step_file(&mut self, step: Step, cx: &mut Context<Self>) {
        let order = self.order(cx);
        let current = self.shown_path(cx);
        if let Some(path) = step_file(&order, current.as_deref(), step).map(str::to_owned) {
            self.pick(&path, cx);
        }
    }

    /// F7, Shift+F7, Alt+F5, Shift+Alt+F5 and the toolbar's arrows (T-0448): the next or the
    /// previous change; at the file's edge a hint first, then the next or the previous file in
    /// the panel's order, at its first or last change. Changes wrap only with no file that way.
    pub(super) fn step_change(&mut self, by: Step, window: &mut Window, cx: &mut Context<Self>) {
        let order = self.order(cx);
        let current = self.shown_path(cx);
        let Some(current) = current else {
            return;
        };
        let other = step_file(&order, Some(current.as_str()), by)
            .filter(|path| *path != current)
            .map(str::to_owned);
        let kind = self.body_kind();
        let drawn = self.diff.read(cx).shown(&current);
        // Not read or not drawn yet: its changes are not known, so a press must not skip it.
        if kind == BodyKind::Pending || (kind == BodyKind::Text && !drawn) {
            return;
        }
        // A whole file, an image, a notice: no change to step through.
        let text = kind == BodyKind::Text;
        let walk = if text {
            let has_more = other.is_some();
            self.diff
                .update(cx, |diff, cx| diff.walk(by, has_more, window, cx))
        } else {
            Walk::Leave
        };
        match (walk, other) {
            (Walk::Hinted, _) => {
                let text = match by {
                    Step::Next => "Last change in this file. Press again for the next file.",
                    Step::Prev => "First change in this file. Press again for the previous file.",
                };
                toast(text, ToastTone::Info, cx);
            }
            (Walk::Leave, Some(path)) => {
                self.diff
                    .update(cx, |diff, _| diff.step_after_show(&path, by));
                self.pick(&path, cx);
            }
            _ => {}
        }
    }

    /// The side or the find bar with the focus went away (another file, scope or option): the diff
    /// that shows takes the focus, or this view until one does. With the focus on a view that is
    /// gone, no shortcut works until a click. Runs once the body of the draw is built.
    pub(super) fn follow_diff_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let diff = self.diff.read(cx);
        let text = matches!(self.body_kind(), BodyKind::Text | BodyKind::Whole);
        // During a read the sides of the file before are still there, but not drawn.
        let sides = diff.sides.as_ref().filter(|_| {
            let file = self.file.as_ref();
            text && file.is_some_and(|file| diff.shown(&file.path))
        });
        let side = diff.side_with_focus(window, cx).filter(|_| sides.is_some());
        let find = self.find.as_ref().filter(|find| {
            // The toolbar, which has the bar, shows with a file.
            self.file.is_some() && diff.shows_side(find.read(cx).target().id())
        });
        let find = find.map(|find| find.focus_handle(cx));
        let drawn = side
            .map(|side| side.focus_handle(cx))
            .or(find.filter(|find| find.is_focused(window)));
        if drawn.is_some() {
            self.diff_focus = drawn;
            return;
        }
        // The focus is somewhere else: nothing moves. The handle stays, because a palette, a menu
        // or a dialog gives the focus back to it when it closes.
        let gone = self.diff_focus.clone();
        let Some(gone) = gone.filter(|gone| gone.is_focused(window)) else {
            return;
        };
        let next = match sides {
            Some(sides) => sides.right.focus_handle(cx),
            None => self.focus.clone(),
        };
        self.diff_focus = Some(next.clone());
        cx.defer_in(window, move |_, window, cx| {
            if gone.is_focused(window) {
                window.focus(&next, cx);
            }
        });
    }

    fn rollback_shown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(entry) = self.shown_entry(cx) {
            self.open_rollback(vec![entry], window, cx);
        }
    }

    pub(super) fn with_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_key_down(cx.listener(Self::on_tab))
            .on_action(cx.listener(|view, _: &RefreshChanges, _, cx| view.refresh(cx)))
            .on_action(cx.listener(|view, _: &PrevFile, _, cx| view.step_file(Step::Prev, cx)))
            .on_action(cx.listener(|view, _: &NextFile, _, cx| view.step_file(Step::Next, cx)))
            .on_action(cx.listener(|view, _: &ToggleViewed, _, cx| view.toggle_viewed(cx)))
            .on_action(cx.listener(|view, _: &NextChange, window, cx| {
                view.step_change(Step::Next, window, cx)
            }))
            .on_action(cx.listener(|view, _: &PrevChange, window, cx| {
                view.step_change(Step::Prev, window, cx)
            }))
            .on_action(
                cx.listener(|view, _: &CommentOnDiff, window, cx| view.comment_on_diff(window, cx)),
            )
            .on_action(
                cx.listener(|view, _: &RollbackFile, window, cx| view.rollback_shown(window, cx)),
            )
            .on_action(cx.listener(|view, _: &DraftCommit, window, cx| view.draft(window, cx)))
            .on_action(
                cx.listener(|view, _: &AddReviewComment, window, cx| view.add_comment(window, cx)),
            )
            .on_action(cx.listener(|view, _: &SendReviewComments, _, cx| view.send_comments(cx)))
            .on_action(cx.listener(|view, _: &UndoMove, _, cx| view.undo_move(cx)))
    }
}

#[cfg(test)]
#[path = "changes_walk_tests.rs"]
mod walk_tests;
