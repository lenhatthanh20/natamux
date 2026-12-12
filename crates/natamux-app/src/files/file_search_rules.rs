//! The pure rules of Find in Files and Replace in Files (T-0432): the form and its query, the
//! grouped rows of an answer, fold and dismiss, the count label and the notes, the replace plan,
//! and the confirm and toast texts. The dialog is in `file_search.rs`.

use std::collections::BTreeSet;
use std::rc::Rc;

use natamux_core::workspaces::text_find::{FindOptions, replacements};
use natamux_proto::workspaces::search::{
    LineMatch, ReplaceAnswer, ReplaceFile, SearchAnswer, SearchQuery, Skipped, Truncated,
};

/// Terms the history keeps.
pub const HISTORY_KEPT: usize = 20;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SearchMode {
    #[default]
    Find,
    Replace,
}

/// What the fields and toggles of the dialog hold.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchForm {
    pub term: String,
    pub with: String,
    pub options: FindOptions,
    pub preserve_case: bool,
    /// The Directory scope is on.
    pub in_folder: bool,
    pub folder: String,
    pub mask: String,
}

impl SearchForm {
    pub fn query(&self) -> SearchQuery {
        SearchQuery {
            term: self.term.clone(),
            match_case: self.options.match_case,
            whole_word: self.options.whole_word,
            regex: self.options.regex,
            mask: self.mask.trim().to_owned(),
            folder: if self.in_folder {
                clean_folder(&self.folder)
            } else {
                String::new()
            },
        }
    }

    /// Preserve case does nothing with Regex on.
    pub fn keeps_case(&self) -> bool {
        self.preserve_case && !self.options.regex
    }
}

/// A folder as the daemon wants it: `/` between parts, none at the ends.
pub fn clean_folder(folder: &str) -> String {
    folder
        .trim()
        .replace('\\', "/")
        .trim_matches('/')
        .to_owned()
}

/// A line of a file, by its path and line number.
pub type LineKey = (String, u32);
/// A row by its path, and its line for a match row.
pub type RowKey = (String, Option<u32>);

/// What the dialog keeps of a task while the app runs.
#[derive(Clone, Debug, Default)]
pub struct TaskSearch {
    pub form: SearchForm,
    pub mode: SearchMode,
    pub answer: Option<Rc<SearchAnswer>>,
    /// The query the answer is for.
    pub searched: Option<SearchQuery>,
    pub folded: BTreeSet<String>,
    pub dismissed: BTreeSet<LineKey>,
    pub selected: Option<RowKey>,
}

/// The term goes first; an older copy of it and the terms past the limit go.
pub fn push_history(history: &mut Vec<String>, term: &str) {
    if term.is_empty() {
        return;
    }
    history.retain(|kept| kept != term);
    history.insert(0, term.to_owned());
    history.truncate(HISTORY_KEPT);
}

/// A row of the list: indexes into the answer's files and their lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchRow {
    Header { file: usize },
    Match { file: usize, line: usize },
}

impl SearchRow {
    pub fn file(self) -> usize {
        match self {
            SearchRow::Header { file } | SearchRow::Match { file, .. } => file,
        }
    }
}

/// A header per file, then a row per matching line unless the file is folded. `hide_dismissed`
/// (Find mode) leaves out the dismissed lines, and a file with all its lines dismissed.
pub fn rows_of(
    answer: &SearchAnswer,
    folded: &BTreeSet<String>,
    dismissed: &BTreeSet<LineKey>,
    hide_dismissed: bool,
) -> Vec<SearchRow> {
    let mut rows = Vec::new();
    for (file, matches) in answer.files.iter().enumerate() {
        let shown: Vec<usize> = (0..matches.matches.len())
            .filter(|&line| {
                let key = line_key(answer, file, line);
                !hide_dismissed || key.is_none_or(|key| !dismissed.contains(&key))
            })
            .collect();
        if shown.is_empty() && !matches.matches.is_empty() {
            continue;
        }
        rows.push(SearchRow::Header { file });
        if !folded.contains(&matches.path) {
            rows.extend(
                shown
                    .into_iter()
                    .map(|line| SearchRow::Match { file, line }),
            );
        }
    }
    rows
}

pub fn line_of(answer: &SearchAnswer, file: usize, line: usize) -> Option<&LineMatch> {
    answer.files.get(file)?.matches.get(line)
}

fn line_key(answer: &SearchAnswer, file: usize, line: usize) -> Option<LineKey> {
    let path = &answer.files.get(file)?.path;
    Some((path.clone(), line_of(answer, file, line)?.line))
}

pub fn row_key(answer: &SearchAnswer, row: SearchRow) -> Option<RowKey> {
    let path = answer.files.get(row.file())?.path.clone();
    match row {
        SearchRow::Header { .. } => Some((path, None)),
        SearchRow::Match { file, line } => Some((path, Some(line_of(answer, file, line)?.line))),
    }
}

/// The row of `key` in the new rows, else the first.
pub fn keep_selection(answer: &SearchAnswer, rows: &[SearchRow], key: Option<&RowKey>) -> usize {
    let Some(key) = key else {
        return 0;
    };
    rows.iter()
        .position(|row| row_key(answer, *row).as_ref() == Some(key))
        .unwrap_or(0)
}

/// The header of the file of row `at`.
pub fn header_of(rows: &[SearchRow], at: usize) -> Option<usize> {
    let file = rows.get(at)?.file();
    rows.iter()
        .position(|row| *row == SearchRow::Header { file })
}

/// The row one step up or down, around the ends; or a page, stopping at the ends.
pub fn step_row(count: usize, at: usize, down: bool, page: Option<usize>) -> usize {
    if count == 0 {
        return 0;
    }
    match (page, down) {
        (Some(page), true) => (at + page).min(count - 1),
        (Some(page), false) => at.saturating_sub(page),
        (None, true) => (at + 1) % count,
        (None, false) => (at + count - 1) % count,
    }
}

/// The lines of a match row, or every line of a header's file.
fn lines_of_row(answer: &SearchAnswer, row: SearchRow) -> Vec<LineKey> {
    match row {
        SearchRow::Match { file, line } => line_key(answer, file, line).into_iter().collect(),
        SearchRow::Header { file } => {
            let count = answer
                .files
                .get(file)
                .map_or(0, |found| found.matches.len());
            (0..count)
                .filter_map(|line| line_key(answer, file, line))
                .collect()
        }
    }
}

/// Dismiss, or bring back: a header does it for all lines of its file.
pub fn toggle_dismissed(answer: &SearchAnswer, row: SearchRow, dismissed: &mut BTreeSet<LineKey>) {
    let lines = lines_of_row(answer, row);
    if lines.iter().all(|key| dismissed.contains(key)) {
        for key in &lines {
            dismissed.remove(key);
        }
    } else {
        dismissed.extend(lines);
    }
}

pub fn is_dismissed(answer: &SearchAnswer, row: SearchRow, dismissed: &BTreeSet<LineKey>) -> bool {
    let lines = lines_of_row(answer, row);
    !lines.is_empty() && lines.iter().all(|key| dismissed.contains(key))
}

fn counted(count: u64, one: &str, many: &str) -> String {
    if count == 1 {
        format!("1 {one}")
    } else {
        format!("{count} {many}")
    }
}

/// What sits right of the search field.
pub fn count_label(
    term: &str,
    invalid: bool,
    slow: bool,
    failed: bool,
    answer: Option<&SearchAnswer>,
) -> String {
    if term.is_empty() {
        return String::new();
    }
    if invalid {
        return "Invalid regex".to_owned();
    }
    if slow {
        return "Searching\u{2026}".to_owned();
    }
    if failed {
        return "Search failed".to_owned();
    }
    let Some(answer) = answer else {
        return String::new();
    };
    if answer.files.is_empty() {
        return "No results".to_owned();
    }
    let (matches, files) = (u64::from(answer.match_count), u64::from(answer.file_count));
    if answer.truncated.is_some() {
        return format!("{matches}+ matches in {files}+ files");
    }
    format!(
        "{} in {}",
        counted(matches, "match", "matches"),
        counted(files, "file", "files")
    )
}

/// The note under the rows of an answer that does not hold every match.
pub fn truncated_note(answer: &SearchAnswer) -> Option<&'static str> {
    Some(match answer.truncated? {
        Truncated::Matches => "1000+ matches. Narrow the search.",
        Truncated::Files => "Only the first 200000 files were searched.",
        Truncated::Time => "The search took too long. Narrow the search.",
    })
}

/// No file of the worktree is under `folder`.
pub fn no_such_folder(files: &[String], folder: &str) -> bool {
    let folder = clean_folder(folder);
    if folder.is_empty() {
        return false;
    }
    let inside = format!("{folder}/");
    !files.iter().any(|path| path.starts_with(&inside))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PieceKind {
    Plain,
    /// A match, in Find mode.
    Found,
    /// A match that a replace removes.
    Old,
    /// What a replace puts in.
    New,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    pub text: String,
    pub kind: PieceKind,
}

fn byte_at(text: &str, chars: u32) -> usize {
    text.char_indices()
        .nth(chars as usize)
        .map_or(text.len(), |(at, _)| at)
}

fn push(pieces: &mut Vec<Piece>, text: &str, kind: PieceKind) {
    if !text.is_empty() {
        pieces.push(Piece {
            text: text.to_owned(),
            kind,
        });
    }
}

/// The text of a match row: its leading white space dropped, every match marked. With `replace`
/// each match is followed by what goes in its place; that is only shown, the daemon replaces.
pub fn line_pieces(line: &LineMatch, replace: Option<&SearchForm>) -> Vec<Piece> {
    let text = line.line_text.as_str();
    let new_texts = replace
        .and_then(|form| {
            replacements(
                text,
                &form.term,
                form.options,
                &form.with,
                form.keeps_case(),
            )
            .ok()
        })
        .unwrap_or_default();
    let mut pieces = Vec::new();
    let mut at = text.len() - text.trim_start().len();
    for &(from, to) in &line.ranges {
        let (start, end) = (byte_at(text, from).max(at), byte_at(text, to));
        if end <= start {
            continue;
        }
        push(
            &mut pieces,
            text.get(at..start).unwrap_or(""),
            PieceKind::Plain,
        );
        let found = text.get(start..end).unwrap_or("");
        match replace {
            None => push(&mut pieces, found, PieceKind::Found),
            Some(form) => {
                push(&mut pieces, found, PieceKind::Old);
                let new = new_texts
                    .iter()
                    .find(|(range, _)| range.start == start)
                    .map_or(form.with.as_str(), |(_, new)| new.as_str());
                push(&mut pieces, new, PieceKind::New);
            }
        }
        at = end;
    }
    push(&mut pieces, text.get(at..).unwrap_or(""), PieceKind::Plain);
    pieces
}

/// What a replace acts on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReplaceScope {
    Line(LineKey),
    File(String),
    All,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReplacePlan {
    pub files: Vec<ReplaceFile>,
    /// The matches the files hold, as far as the answer tells.
    pub matches: u64,
    /// Files left out: they have unsaved edits.
    pub unsaved: usize,
}

/// The files a replace sends, with the starts of the matches to replace: a file with no
/// dismissed line sends None (all its matches, also those past a cut list). Dismissed lines and
/// files with unsaved edits are never sent.
pub fn replace_plan(
    answer: &SearchAnswer,
    scope: &ReplaceScope,
    dismissed: &BTreeSet<LineKey>,
    unsaved: &[String],
) -> ReplacePlan {
    let mut plan = ReplacePlan::default();
    for file in &answer.files {
        let in_scope = match scope {
            ReplaceScope::Line((path, _)) | ReplaceScope::File(path) => *path == file.path,
            ReplaceScope::All => true,
        };
        if !in_scope {
            continue;
        }
        let kept: Vec<&LineMatch> = file
            .matches
            .iter()
            .filter(|line| !dismissed.contains(&(file.path.clone(), line.line)))
            .filter(|line| match scope {
                ReplaceScope::Line((_, number)) => line.line == *number,
                _ => true,
            })
            .collect();
        if kept.is_empty() {
            continue;
        }
        if unsaved.contains(&file.path) {
            plan.unsaved += 1;
            continue;
        }
        let whole = !matches!(scope, ReplaceScope::Line(_)) && kept.len() == file.matches.len();
        let starts = (!whole).then(|| {
            kept.iter()
                .flat_map(|line| line.starts.iter().copied())
                .collect::<Vec<u64>>()
        });
        plan.matches += starts
            .as_ref()
            .map_or(u64::from(file.match_count), |starts| starts.len() as u64);
        plan.files.push(ReplaceFile {
            path: file.path.clone(),
            version: file.version.clone(),
            starts,
        });
    }
    plan
}

/// The title and the text of the Replace All confirm.
pub fn confirm_text(plan: &ReplacePlan, truncated: Option<Truncated>) -> (String, String) {
    let files = plan.files.len() as u64;
    let title = format!(
        "Replace {} in {}?",
        counted(plan.matches, "match", "matches"),
        counted(files, "file", "files")
    );
    let mut lines = Vec::new();
    match plan.unsaved {
        0 => {}
        1 => lines.push("1 file with unsaved edits is skipped.".to_owned()),
        many => lines.push(format!("{many} files with unsaved edits are skipped.")),
    }
    // Each way the answer was cut says what Replace All will and will not reach.
    match truncated {
        Some(Truncated::Matches) => lines.push(format!(
            "The list is cut at 1000 lines; all matches in the {files} files are replaced."
        )),
        Some(Truncated::Files) => lines.push("Only the first 200000 files were searched.".into()),
        Some(Truncated::Time) => lines.push("The search took too long and was cut.".into()),
        None => {}
    }
    (title, lines.join(" "))
}

fn skip_line(count: usize, one: &str, many: &str) -> Option<String> {
    match count {
        0 => None,
        1 => Some(format!("1 file {one}.")),
        _ => Some(format!("{count} files {many}.")),
    }
}

/// The toast after a replace: the text, the line of what was skipped, and whether any was.
pub fn toast_text(answer: &ReplaceAnswer, unsaved: usize) -> (String, Option<String>) {
    let done = answer.files.iter().filter(|file| file.replaced > 0);
    let files = done.clone().count() as u64;
    let matches: u64 = done.map(|file| u64::from(file.replaced)).sum();
    let skipped = |wanted: &[Skipped]| {
        answer
            .files
            .iter()
            .filter(|file| file.skipped.is_some_and(|why| wanted.contains(&why)))
            .count()
    };
    let changed = skipped(&[Skipped::Changed]);
    let failed = skipped(&[Skipped::TooLarge, Skipped::Unreadable, Skipped::WriteFailed]);
    let lines: Vec<String> = [
        skip_line(changed, "changed on disk", "changed on disk"),
        skip_line(unsaved, "has unsaved edits", "have unsaved edits"),
        skip_line(failed, "could not be written", "could not be written"),
    ]
    .into_iter()
    .flatten()
    .collect();
    let text = format!(
        "Replaced {} in {}.",
        counted(matches, "match", "matches"),
        counted(files, "file", "files")
    );
    (text, (!lines.is_empty()).then(|| lines.join(" ")))
}

#[cfg(test)]
#[path = "file_search_rules_tests.rs"]
mod tests;
