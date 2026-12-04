//! A newer read of the shown file: work the diff out again, or do nothing when no text changed.
//! A large one is worked out on a background thread (C7): the old rows stay on screen meanwhile,
//! and a result whose read is no longer the newest is dropped.

use gpui::{AppContext as _, Context};

use super::super::change_rules::Side;
use super::super::diff_model::{self, Collapse, FileDiff, Row, inline_rows, word_chars};
use super::super::diff_rows::{self, RowsWork, SideRows};
use super::super::diff_rules::HunkRows;
use super::super::whitespace_rules::diff_base;
use super::{DiffEvent, DiffOptions, DiffView, LEFT, RIGHT};
use crate::text::minimal;
use crate::text_view::diff_side::{DiffSide, Prepared};

/// Over this many bytes in the two texts, a newer read is worked out on a background thread:
/// about 4,000 lines of 30 chars. Smaller ones take a few ms and show in the same frame.
pub(super) const BACKGROUND_BYTES: usize = 128 * 1024;

/// What a background thread worked out for read `version`.
pub(super) struct Worked {
    version: u64,
    options: DiffOptions,
    no_base: bool,
    diff: FileDiff,
    hunks: Vec<HunkRows>,
    /// Per side shown: its rows, and the edits from its text when the work started.
    sides: Vec<(usize, RowsWork, Prepared)>,
}

/// The diff of `original` (None: a new file) and `modified`.
fn diff_of(path: &str, options: DiffOptions, original: Option<&str>, modified: &str) -> FileDiff {
    let base = diff_base(original, modified, options.ignore_whitespace);
    diff_model::diff(base.as_deref(), modified, word_chars(path))
}

/// What each side shows, the left side first, before its `above` (see `RowsWork`).
fn side_works(
    diff: &FileDiff,
    hunks: &[HunkRows],
    (closed, opened): (&[usize], &[u32]),
    options: DiffOptions,
    two_sides: bool,
) -> Vec<(usize, RowsWork)> {
    let (old_rows, new_rows) = (diff.old_rows(), diff.new_rows());
    let opened = diff_model::opened_changes(hunks, opened);
    let collapse = Collapse {
        on: options.collapse,
        opened: &opened,
    };
    if two_sides {
        let rows = |side| diff_model::side_rows(hunks, side, old_rows, new_rows, collapse);
        return vec![
            (LEFT, diff_rows::side_work(diff, &rows(Side::Old), false)),
            (RIGHT, diff_rows::side_work(diff, &rows(Side::New), true)),
        ];
    }
    let closed = |row: u32| {
        closed
            .iter()
            .any(|&index| hunks.get(index).is_some_and(|hunk| hunk.old.contains(&row)))
    };
    let rows: Vec<Row> = inline_rows(hunks, new_rows, collapse)
        .into_iter()
        .filter(|row| !matches!(row, Row::Deleted { row } if closed(*row)))
        .collect();
    vec![(RIGHT, diff_rows::side_work(diff, &rows, true))]
}

/// The background part: the diff, the rows of each side and the edits from each side's `shown`
/// text (side, text, its version). Plain data in and out.
pub(super) fn work(
    (version, options, path): (u64, DiffOptions, String),
    (original, modified): (Option<String>, String),
    shown: Vec<(usize, String, u64)>,
) -> Worked {
    let diff = diff_of(&path, options, original.as_deref(), &modified);
    let hunks = diff.hunk_rows();
    let mut sides = Vec::new();
    for (index, rows) in side_works(&diff, &hunks, (&[], &[]), options, shown.len() == 2) {
        let Some((_, text, at)) = shown.iter().find(|(side, ..)| *side == index) else {
            continue;
        };
        let edits = minimal::edits(text, &rows.text);
        sides.push((
            index,
            rows,
            Prepared {
                version: *at,
                edits,
            },
        ));
    }
    Worked {
        version,
        options,
        no_base: original.is_none(),
        diff,
        hunks,
        sides,
    }
}

impl DiffView {
    /// The hunks and the changed words of `original` (None: a new file) and `modified`.
    pub(super) fn work_out(&mut self, original: Option<&str>, modified: &str) {
        let Some(options) = self.options else {
            return;
        };
        let path = self.path.as_deref().unwrap_or_default();
        let diff = diff_of(path, options, original, modified);
        self.hunks = diff.hunk_rows();
        self.diff = Some(diff);
        self.hunks_for = Some(self.version);
        self.no_base = original.is_none();
    }

    /// The texts of a newer read are the ones shown. With ignored whitespace the shown base is
    /// not the read text, so it never matches.
    fn same_texts(&self, original: Option<&str>, modified: &str) -> bool {
        let ignore = self
            .options
            .is_some_and(|options| options.ignore_whitespace);
        !ignore
            && self.no_base == original.is_none()
            && self.diff.as_ref().is_some_and(|diff| {
                diff.new.len() == modified.len()
                    && diff.old.len() == original.map_or(0, str::len)
                    && diff.new == modified
                    && diff.old == original.unwrap_or_default()
            })
    }

    /// Shows a newer read of the same file in the same sides, so the cursor, the selection and
    /// the scroll stay.
    pub(super) fn update(
        &mut self,
        version: u64,
        original: Option<&str>,
        modified: &str,
        cx: &mut Context<Self>,
    ) {
        self.version = version;
        // A newer read wins: the work of an older one is dropped.
        (self._pending, self.arrived) = (None, None);
        if self.same_texts(original, modified) {
            self.hunks_for = Some(version);
            // The changes come back open, as Zed's editor opened them all again.
            if !self.closed.is_empty() {
                self.closed.clear();
                self.refresh_rows(cx);
            }
        } else if original.map_or(0, str::len) + modified.len() > BACKGROUND_BYTES {
            self.work_out_later(original, modified, cx);
            return;
        } else {
            self.work_out(original, modified);
            self.closed.clear();
            self.refresh_rows(cx);
        }
        cx.emit(DiffEvent::Ready);
        cx.notify();
    }

    /// Starts the work of a large read on a background thread; `put_worked` takes its result.
    fn work_out_later(&mut self, original: Option<&str>, modified: &str, cx: &mut Context<Self>) {
        let (Some(options), Some(sides)) = (self.options, self.sides.as_ref()) else {
            return;
        };
        let shown: Vec<(usize, String, u64)> = [LEFT, RIGHT]
            .into_iter()
            .filter_map(|index| {
                let (text, at) = sides.get(index)?.text_at(cx);
                Some((index, text, at))
            })
            .collect();
        let head = (self.version, options, self.path.clone().unwrap_or_default());
        let texts = (original.map(str::to_owned), modified.to_owned());
        self._pending = Some(cx.spawn(async move |view, cx| {
            let worked = cx
                .background_spawn(async move { work(head, texts, shown) })
                .await;
            view.update(cx, |view, cx| {
                view.arrived = Some(worked);
                cx.notify();
            })
            .ok();
        }));
    }

    /// Puts in the work of a background thread, unless a newer read came after it started.
    pub(super) fn put_worked(&mut self, worked: Worked, cx: &mut Context<Self>) {
        if worked.version != self.version || self.sides.is_none() {
            return;
        }
        self._pending = None;
        self.diff = Some(worked.diff);
        self.hunks = worked.hunks;
        self.hunks_for = Some(worked.version);
        self.no_base = worked.no_base;
        self.closed.clear();
        let two_sides = self
            .sides
            .as_ref()
            .is_some_and(|sides| sides.left.is_some());
        // Other options since (wrap, collapse, side by side), or gaps the user opened: the rows
        // are worked out again here.
        let stale = self.options != Some(worked.options) || !self.opened.is_empty();
        if stale || two_sides != (worked.sides.len() == 2) {
            self.refresh_rows(cx);
        } else {
            let mut prepared = [None, None];
            let mut shown = Vec::new();
            for (index, work, edits) in worked.sides {
                if let Some(slot) = prepared.get_mut(index) {
                    *slot = Some(edits);
                }
                shown.push((index, work.rows()));
            }
            self.put_rows(shown, prepared, cx);
        }
        cx.emit(DiffEvent::Ready);
    }

    /// The rows of each side for the shown diff, the options, the closed changes and the
    /// comments, put into the sides (the same sides: the caret and the scroll stay).
    pub(in crate::git) fn refresh_rows(&mut self, cx: &mut Context<Self>) {
        let Some(options) = self.options else {
            return;
        };
        let (Some(diff), Some(sides)) = (self.diff.as_ref(), self.sides.as_ref()) else {
            return;
        };
        let shown = self.side_rows(diff, options, sides.left.is_some());
        self.put_rows(shown, [None, None], cx);
    }

    /// Puts `shown` (side, rows) with the comments into the sides; `prepared` are the edits to
    /// each side's text, worked out on a background thread.
    fn put_rows(
        &mut self,
        mut shown: Vec<(usize, SideRows)>,
        mut prepared: [Option<Prepared>; 2],
        cx: &mut Context<Self>,
    ) {
        let comments = self.comment_blocks(&mut shown);
        let (Some(diff), Some(sides)) = (self.diff.as_ref(), self.sides.as_ref()) else {
            return;
        };
        let path = self.path.clone().unwrap_or_default();
        let targets: Vec<(DiffSide, SideRows, bool, Option<Prepared>)> = shown
            .into_iter()
            .filter_map(|(index, rows)| {
                let edits = prepared.get_mut(index).and_then(Option::take);
                Some((sides.get(index)?.clone(), rows, index == RIGHT, edits))
            })
            .collect();
        for (side, rows, new_side, edits) in targets {
            side.show_rows(&path, diff, rows, new_side, edits, cx);
        }
        if let Some(sides) = self.sides.as_mut() {
            sides.comments = comments;
        }
    }

    /// What each side shows: (side, rows), the left side first.
    fn side_rows(
        &self,
        diff: &FileDiff,
        options: DiffOptions,
        two_sides: bool,
    ) -> Vec<(usize, SideRows)> {
        let shown = (self.closed.as_slice(), self.opened.as_slice());
        let works = side_works(diff, &self.hunks, shown, options, two_sides);
        works
            .into_iter()
            .map(|(index, work)| {
                let mut rows = work.rows();
                if !two_sides {
                    rows.close(&self.closed);
                }
                (index, rows)
            })
            .collect()
    }
}
