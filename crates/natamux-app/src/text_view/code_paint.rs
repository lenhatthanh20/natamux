//! What a code view paints past the plain input (plan 6.4): indent guides, the matching
//! brackets, the other places of the selected text, the matches of find, the gutter, the sticky
//! rows, the scrollbars, and the hunks of a diff side.

use std::ops::Range;

use gpui::{App, Bounds, Hsla, Pixels, point, px};

use super::code_bar::BarBounds;
use super::code_gutter::{GutterPaint, StickyPaint};
use super::diff_paint::DiffPaint;
use super::element::Layout;
use super::text_input::{TAB_SIZE, TextInput};
use crate::app::appearance::Appearance;

/// What a code view paints past the plain input, in window coordinates.
#[derive(Default)]
pub(super) struct CodePaint {
    /// Each indent guide line, and whether it is active.
    pub guides: Vec<(Bounds<Pixels>, bool)>,
    /// The matching brackets and the other places of the selected text.
    pub backgrounds: Vec<Bounds<Pixels>>,
    /// The matches of find, and whether each is the active one.
    pub search: Vec<(Bounds<Pixels>, bool)>,
    /// Whitespace marks for the whole text, not only inside the selection.
    pub all_whitespace: bool,
    /// The scrollbar, hovered, dragged.
    pub bar: Option<(BarBounds, bool, bool)>,
    /// The markers on the scrollbar, painted before its thumb.
    pub markers: Vec<(Bounds<Pixels>, Hsla)>,
    /// The horizontal scrollbar, hovered, dragged.
    pub hbar: Option<(BarBounds, bool, bool)>,
    pub gutter: Option<GutterPaint>,
    /// The pinned rows, outermost first.
    pub sticky: Vec<StickyPaint>,
    /// The hunks, gaps and words of a diff side.
    pub diff: Option<DiffPaint>,
    /// The word under the pointer with Mod held (T-0434).
    pub link: Vec<Bounds<Pixels>>,
}

impl TextInput {
    /// The parts of a code view to paint over `bounds`, where the text starts at `origin`.
    pub(super) fn code_paint(
        &self,
        laid: &Layout,
        bounds: Bounds<Pixels>,
        origin: gpui::Point<Pixels>,
        cx: &App,
    ) -> CodePaint {
        let Some(code) = self.code.as_ref() else {
            return CodePaint::default();
        };
        let line_height = laid.line_height;
        let mut paint = CodePaint {
            all_whitespace: cx
                .try_global::<Appearance>()
                .is_some_and(|look| look.show_whitespace),
            bar: self
                .bar_bounds(laid, bounds, cx)
                .map(|bar| (bar, self.bar_hovered(), self.bar_dragged())),
            hbar: self
                .hbar_bounds(laid, bounds, cx)
                .map(|bar| (bar, self.hbar_hovered(), self.hbar_dragged())),
            ..CodePaint::default()
        };
        self.gutter_paint(laid, bounds, origin, &mut paint);
        paint.diff = self.diff_paint(laid, bounds, origin, cx);
        if let Some((bar, _, _)) = &paint.bar {
            paint.markers = self.markers(laid, bar, cx);
        }
        if code.guides {
            let caret_row = self.with_lines(|lines, _| lines.row_of(self.model.head()));
            let (found, active) = self.cached_guides(caret_row);
            for (index, guide) in found.iter().enumerate() {
                let (Some(first), Some(last)) =
                    (laid.lines.get(guide.start), laid.lines.get(guide.end))
                else {
                    continue;
                };
                let top = origin.y + line_height * first.first_row as f32;
                let rows = last.first_row + last.row_starts.len() - first.first_row;
                let height = line_height * rows as f32;
                if top + height < bounds.top() || top > bounds.bottom() {
                    continue;
                }
                let x = origin.x + laid.em * (guide.depth * TAB_SIZE) as f32;
                paint.guides.push((
                    Bounds::new(point(x, top), gpui::size(px(1.), height)),
                    active.contains(&index),
                ));
            }
        }
        let version = self.model.version();
        let mut ranges: Vec<Range<usize>> = if code.brackets_version == version {
            code.brackets.clone()
        } else {
            Vec::new()
        };
        // The selected text itself shows only in the selection colour.
        ranges.extend(
            code.other_occurrences(self.model.selection().range())
                .cloned(),
        );
        // Offsets of the shown text: blame labels come before their rows.
        let shown = |range: &Range<usize>| self.to_display(range.start)..self.to_display(range.end);
        // Only the rows near the box: a place off screen draws nothing.
        let near = laid.rows_near(bounds, origin);
        for range in ranges {
            for rect in laid.selection_rects_in(shown(&range), near.clone()) {
                let rect = Bounds::new(rect.origin + origin, rect.size);
                if rect.bottom() >= bounds.top() && rect.top() <= bounds.bottom() {
                    paint.backgrounds.push(rect);
                }
            }
        }
        let search: &[Range<usize>] = if code.search_version == version {
            &code.search
        } else {
            &[]
        };
        for (index, range) in search.iter().enumerate() {
            for rect in laid.selection_rects_in(shown(range), near.clone()) {
                let rect = Bounds::new(rect.origin + origin, rect.size);
                if rect.bottom() >= bounds.top() && rect.top() <= bounds.bottom() {
                    paint.search.push((rect, code.search_active == Some(index)));
                }
            }
        }
        paint.link = self.link_rects(laid, origin, near);
        paint
    }
}
