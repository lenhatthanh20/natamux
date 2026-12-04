//! Closing and opening a change of an inline diff (split from `diff_view.rs` in T-0402): Mod+'
//! at the caret, or a press on the change's strip or on the marker of a closed change. Side by
//! side keeps every change open.

use gpui::{Pixels, Point};
use ui::prelude::*;

use super::DiffView;
use crate::text_view::text_input::actions::ToggleSelectedDiffHunks;

impl DiffView {
    /// Mod+' in an inline diff: the change at the caret closes or opens its deleted lines. Side
    /// by side keeps every change open.
    pub(super) fn toggle_hunk(
        &mut self,
        _: &ToggleSelectedDiffHunks,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(sides) = &self.sides else {
            return;
        };
        if sides.left.is_some() {
            return;
        }
        let head = sides.right.selection(cx).1;
        // A closed hunk's lines keep their hunk, so the caret on one opens it again.
        let at = sides.right.rows(cx, |rows| {
            let line = rows.lines.get(rows.line_at(head))?;
            Some((line.hunk, line.old, line.row))
        });
        let Some((hunk, old, row)) = at.flatten() else {
            return;
        };
        // A closed change of deleted lines only has no line left: the caret is on the line below.
        let hunk = hunk.or_else(|| {
            (!old)
                .then(|| {
                    self.hunks
                        .iter()
                        .position(|hunk| hunk.new.is_empty() && hunk.new.start == row)
                })
                .flatten()
        });
        if let Some(hunk) = hunk {
            self.toggle(hunk, cx);
        }
    }

    /// Change `hunk` of an inline diff closes, or opens again.
    pub(super) fn toggle(&mut self, hunk: usize, cx: &mut Context<Self>) {
        match self.closed.iter().position(|&closed| closed == hunk) {
            Some(at) => {
                self.closed.remove(at);
            }
            None => self.closed.push(hunk),
        }
        self.refresh_rows(cx);
        cx.notify();
    }

    /// A press on the strip of a change in the gutter, or on the marker of a closed change of
    /// deleted lines only (the side left it to the view): an inline diff closes or opens the
    /// change, as Zed's editor did (T-MOUSE-1); side by side keeps it.
    pub(super) fn strip_press(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(sides) = &self.sides else {
            return;
        };
        if sides.left.is_some() {
            return;
        }
        let side = sides.right.clone();
        let Some(place) = side.place(window, cx) else {
            return;
        };
        let at = position - place.origin;
        let on_strip = at.x >= px(0.) && at.x < place.strip();
        let hunk = side
            .rows(cx, |rows| {
                // Unchanged lines have no hunk, but those of a closed change.
                let on_line = place
                    .line_at(at.y)
                    .filter(|_| on_strip)
                    .and_then(|line| rows.lines.get(line)?.hunk);
                on_line.or_else(|| place.closed_marker_at(rows, at))
            })
            .flatten();
        if let Some(hunk) = hunk {
            self.toggle(hunk, cx);
        }
    }
}
