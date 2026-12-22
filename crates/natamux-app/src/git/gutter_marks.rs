//! The change marks of the editor tab (T-0402): which lines of the text in the editor differ from
//! the last commit. The last commit's text comes with `GET /tasks/:id/changes/file`, read when
//! the tab opens and after each new read or save of the file; the marks are worked out here, so
//! they follow the typing: 300 ms after the last edit, on a background thread for a large text.
//! A read that fails shows no marks.

use std::sync::Arc;
use std::time::Duration;

use gpui::Task;
use natamux_client::ClientError;
use natamux_proto::workspaces::changes::{ChangeScope, FileDiff};
use ui::prelude::*;

use super::diff_model::{line_diff, normalize};
use crate::app::source::Source;
use crate::text_view::code_marks::{LineMark, MarkKind};
use crate::text_view::code_view::CodeView;

/// The marks are worked out this long after the last edit.
const RECOUNT_AFTER: Duration = Duration::from_millis(300);
/// From this many bytes in the two texts, they are worked out on a background thread (the limit
/// of the diff view, `diff_update.rs`).
const BACKGROUND_BYTES: usize = 128 * 1024;

/// What the editor's text is compared with.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Base {
    /// Not read, or the read failed: no marks.
    Unknown,
    /// The file is not in the last commit: every line is added.
    New,
    /// The last commit's text.
    Text(Arc<str>),
}

/// The marks of `text` against the last commit's text `base`; no base: a new file.
pub fn line_marks(base: Option<&str>, text: &str) -> Vec<LineMark> {
    let Some(base) = base else {
        let lines = text.split_inclusive('\n').count();
        return (lines > 0)
            .then_some(LineMark {
                lines: 0..lines,
                kind: MarkKind::Added,
            })
            .into_iter()
            .collect();
    };
    line_diff(base, text)
        .into_iter()
        .map(|(old, new)| LineMark {
            lines: new.start as usize..new.end as usize,
            kind: match (old.is_empty(), new.is_empty()) {
                (true, _) => MarkKind::Added,
                (_, true) => MarkKind::Deleted,
                _ => MarkKind::Modified,
            },
        })
        .collect()
}

fn in_background(bytes: usize) -> bool {
    bytes >= BACKGROUND_BYTES
}

/// The base an answer of the daemon gives. A file that is not in the list of changes (404) is
/// the same as in the last commit: `disk`, the text on disk, is that text.
fn base_of(answer: Result<FileDiff, ClientError>, disk: Option<Arc<str>>) -> Base {
    match answer {
        Ok(diff) if diff.binary || diff.too_large => Base::Unknown,
        Ok(diff) => match diff.original {
            Some(text) => Base::Text(normalize(&text).into()),
            None => Base::New,
        },
        Err(ClientError::Status { status: 404, .. }) => disk.map_or(Base::Unknown, Base::Text),
        Err(_) => Base::Unknown,
    }
}

pub struct GutterMarks {
    source: Option<Arc<Source>>,
    task_id: String,
    path: String,
    view: Option<CodeView>,
    base: Base,
    /// Drops an answer when a newer request came after it.
    asked: u64,
    /// Drops the marks of a background thread when a newer count started after it.
    counted: u64,
    _delay: Option<Task<()>>,
    _work: Option<Task<()>>,
}

impl Default for GutterMarks {
    fn default() -> Self {
        GutterMarks {
            source: None,
            task_id: String::new(),
            path: String::new(),
            view: None,
            base: Base::Unknown,
            asked: 0,
            counted: 0,
            _delay: None,
            _work: None,
        }
    }
}

impl GutterMarks {
    /// The editor of `path` now, with the text on disk.
    pub fn attach(
        &mut self,
        source: Arc<Source>,
        (task_id, path): (&str, &str),
        view: CodeView,
        disk: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        self.source = Some(source);
        self.task_id = task_id.to_owned();
        self.path = path.to_owned();
        self.view = Some(view);
        self.base = Base::Unknown;
        self.refresh(disk, cx);
    }

    /// The editor is gone (the body shows a notice): let go of it.
    pub fn detach(&mut self) {
        self.asked += 1;
        self.counted += 1;
        self.view = None;
        self._delay = None;
        self._work = None;
    }

    /// The file was read again or saved, with `disk` as its text: asks for the last commit's
    /// text again.
    pub fn refresh(&mut self, disk: Option<&str>, cx: &mut Context<Self>) {
        let (Some(source), Some(_)) = (self.source.clone(), self.view.as_ref()) else {
            return;
        };
        self.asked += 1;
        let asked = self.asked;
        let answer = source.file_diff(&self.task_id, ChangeScope::Uncommitted, &self.path);
        let disk: Option<Arc<str>> = disk.map(Arc::from);
        cx.spawn(async move |this, cx| {
            let base = base_of(answer.await, disk);
            this.update(cx, |this, cx| {
                if this.asked == asked {
                    this.base = base;
                    this.recount(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// The text changed: the marks follow once the typing rests.
    pub fn edited(&mut self, cx: &mut Context<Self>) {
        if self.view.is_none() || self.base == Base::Unknown {
            return;
        }
        self._delay = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(RECOUNT_AFTER).await;
            this.update(cx, |this, cx| this.recount(cx)).ok();
        }));
    }

    fn recount(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.view.clone() else {
            return;
        };
        self.counted += 1;
        let base = match &self.base {
            Base::Unknown => {
                view.set_marks(Vec::new(), cx);
                return;
            }
            Base::New => None,
            Base::Text(text) => Some(text.clone()),
        };
        let text = view.text_box().text(cx);
        if !in_background(text.len() + base.as_ref().map_or(0, |base| base.len())) {
            view.set_marks(line_marks(base.as_deref(), &text), cx);
            return;
        }
        let counted = self.counted;
        self._work = Some(cx.spawn(async move |this, cx| {
            let marks = cx
                .background_spawn(async move { line_marks(base.as_deref(), &text) })
                .await;
            this.update(cx, |this, cx| {
                if this.counted == counted
                    && let Some(view) = &this.view
                {
                    view.set_marks(marks, cx);
                }
            })
            .ok();
        }));
    }
}

#[cfg(test)]
mod tests {
    use natamux_proto::workspaces::changes::ChangeStatus;

    use super::*;

    fn mark(lines: std::ops::Range<usize>, kind: MarkKind) -> LineMark {
        LineMark { lines, kind }
    }

    #[test]
    fn marks_added_changed_and_deleted_lines() {
        let base = "a\nb\nc\nd\ne\n";
        let text = "a\nB\nc\ne\nf\n";
        assert_eq!(
            line_marks(Some(base), text),
            [
                mark(1..2, MarkKind::Modified),
                mark(3..3, MarkKind::Deleted),
                mark(4..5, MarkKind::Added),
            ]
        );
        assert!(line_marks(Some(base), base).is_empty());
    }

    #[test]
    fn every_line_of_a_new_file_is_added() {
        assert_eq!(line_marks(None, "a\nb\n"), [mark(0..2, MarkKind::Added)]);
        assert_eq!(line_marks(None, "a\nb"), [mark(0..2, MarkKind::Added)]);
        assert!(line_marks(None, "").is_empty());
    }

    #[test]
    fn a_large_text_is_worked_out_on_a_background_thread() {
        assert!(!in_background(BACKGROUND_BYTES - 1));
        assert!(in_background(BACKGROUND_BYTES));
    }

    fn answer(original: Option<&str>, binary: bool) -> Result<FileDiff, ClientError> {
        Ok(FileDiff {
            path: "a.rs".into(),
            status: ChangeStatus::Modified,
            original: original.map(str::to_owned),
            modified: None,
            binary,
            too_large: false,
            content_id: None,
        })
    }

    #[test]
    fn the_base_is_the_last_commit_or_the_disk_text_of_an_unchanged_file() {
        let disk = || Some(Arc::<str>::from("disk"));
        assert_eq!(
            base_of(answer(Some("a\r\nb"), false), disk()),
            Base::Text("a\nb".into())
        );
        assert_eq!(base_of(answer(None, false), disk()), Base::New);
        assert_eq!(base_of(answer(Some("a"), true), disk()), Base::Unknown);
        let not_changed = ClientError::Status {
            status: 404,
            message: String::new(),
        };
        assert_eq!(base_of(Err(not_changed), disk()), Base::Text("disk".into()));
        // Any other failure shows no marks.
        assert_eq!(base_of(Err(ClientError::NoToken), disk()), Base::Unknown);
    }
}
