//! The fake's search and replace in files (T-0432): the daemon's `POST /tasks/:id/search` and
//! `POST /tasks/:id/replace` on the fake worktree, with the same rows, cap and version check.

use natamux_core::workspaces::file_mask::FileMask;
use natamux_core::workspaces::text_find::{FindOptions, find_ranges, is_valid, replacements};
use natamux_proto::workspaces::search::{
    FileMatches, LineMatch, ReplaceAnswer, ReplaceFile, ReplaceRequest, ReplacedFile, SearchAnswer,
    SearchQuery, Skipped, Truncated,
};

use super::{Answer, FakeDaemon, FileState, check_inside, status};

/// The matching lines one answer holds.
const MAX_ROWS: usize = 1000;
/// The size limit of a saved file, as in `write_workspace_file`.
const MAX_BYTES: usize = 1_000_000;

fn options(query: &SearchQuery) -> FindOptions {
    FindOptions {
        match_case: query.match_case,
        whole_word: query.whole_word,
        regex: query.regex,
    }
}

fn bad_regex(term: &str) -> natamux_client::ClientError {
    status(400, format!("{term} is not a valid regular expression"))
}

/// Whether `path` is inside `folder` (empty: the whole worktree).
fn in_folder(path: &str, folder: &str) -> bool {
    let folder = folder.trim_matches('/');
    folder.is_empty()
        || path
            .strip_prefix(folder)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// One row per line: the lines of `text` that hold the `ranges`, in order.
fn rows(text: &str, ranges: &[std::ops::Range<usize>]) -> Vec<LineMatch> {
    let mut out: Vec<LineMatch> = Vec::new();
    for range in ranges {
        let line_start = text[..range.start].rfind('\n').map_or(0, |at| at + 1);
        if let Some(row) = out
            .last_mut()
            .filter(|row| row.line_start == line_start as u64)
        {
            let from = text[line_start..range.start].chars().count() as u32;
            let to = from + text[range.clone()].chars().count() as u32;
            row.ranges
                .push((from, to.min(row.line_text.chars().count() as u32)));
            row.starts.push(range.start as u64);
            continue;
        }
        let rest = &text[line_start..];
        let line_end = rest.find('\n').map_or(text.len(), |at| line_start + at);
        let line_text = text[line_start..line_end].trim_end_matches('\r');
        let from = text[line_start..range.start].chars().count() as u32;
        let width = text[range.clone()].chars().count() as u32;
        let shown = line_text.chars().count() as u32;
        out.push(LineMatch {
            line: text[..line_start].matches('\n').count() as u32 + 1,
            column: from + 1,
            start: range.start as u64,
            end: range.end as u64,
            line_start: line_start as u64,
            line_text: line_text.to_owned(),
            ranges: vec![(from.min(shown), (from + width).min(shown))],
            starts: vec![range.start as u64],
        });
    }
    out
}

/// What a replace does to one file. The file is written only when something changed.
fn replace_one(
    file: &mut FileState,
    asked: &ReplaceFile,
    request: &ReplaceRequest,
) -> ReplacedFile {
    let path = asked.path.as_str();
    let skip = |skipped| ReplacedFile {
        path: path.to_owned(),
        replaced: 0,
        version: None,
        skipped: Some(skipped),
    };
    let Some(text) = file.text.as_deref().filter(|_| !file.too_large) else {
        return skip(Skipped::Unreadable);
    };
    if file.version(path) != asked.version {
        return skip(Skipped::Changed);
    }
    let found = replacements(
        text,
        &request.query.term,
        options(&request.query),
        &request.with,
        request.preserve_case,
    );
    let Ok(mut found) = found else {
        return skip(Skipped::Unreadable);
    };
    if let Some(starts) = &asked.starts {
        found.retain(|(range, _)| starts.contains(&(range.start as u64)));
    }
    let mut new = text.to_owned();
    for (range, with) in found.iter().rev() {
        new.replace_range(range.clone(), with);
    }
    if !found.is_empty() {
        if new.len() > MAX_BYTES {
            return skip(Skipped::TooLarge);
        }
        file.text = Some(new);
        file.generation += 1;
    }
    ReplacedFile {
        path: path.to_owned(),
        replaced: found.len() as u32,
        version: Some(file.version(path)),
        skipped: None,
    }
}

impl FakeDaemon {
    /// The matching lines of the text files, in path order; 1000 rows at most.
    pub fn search_files(&self, task_id: &str, query: SearchQuery) -> Answer<SearchAnswer> {
        check_inside(&query.folder)?;
        let options = options(&query);
        if !is_valid(&query.term, options) {
            return Err(bad_regex(&query.term));
        }
        let mask = FileMask::parse(&query.mask);
        let data = self.data();
        let mut answer = SearchAnswer::default();
        let mut row_count = 0;
        for (path, file) in data.worktree(task_id)? {
            let name = path.rsplit('/').next().unwrap_or(path);
            let Some(text) = file.text.as_deref() else {
                continue;
            };
            if !in_folder(path, &query.folder) || !mask.passes(name) {
                continue;
            }
            let ranges =
                find_ranges(text, &query.term, options).map_err(|_| bad_regex(&query.term))?;
            if ranges.is_empty() {
                continue;
            }
            let mut matches = rows(text, &ranges);
            if row_count + matches.len() > MAX_ROWS {
                matches.truncate(MAX_ROWS - row_count);
                answer.truncated = Some(Truncated::Matches);
            }
            row_count += matches.len();
            answer.match_count += ranges.len() as u32;
            answer.files.push(FileMatches {
                path: path.clone(),
                version: file.version(path),
                matches,
                match_count: ranges.len() as u32,
            });
            if answer.truncated.is_some() {
                break;
            }
        }
        answer.file_count = answer.files.len() as u32;
        Ok(answer)
    }

    /// One entry per file asked for. A file that changed since the search is left as it was.
    pub fn replace_in_files(
        &self,
        task_id: &str,
        request: ReplaceRequest,
    ) -> Answer<ReplaceAnswer> {
        if !is_valid(&request.query.term, options(&request.query)) {
            return Err(bad_regex(&request.query.term));
        }
        let mut data = self.data();
        data.worktree(task_id)?;
        let mut answer = ReplaceAnswer::default();
        for asked in &request.files {
            let path = asked.path.as_str();
            let file = match check_inside(path) {
                Ok(()) => data
                    .files
                    .trees
                    .get_mut(task_id)
                    .and_then(|tree| tree.get_mut(path)),
                Err(_) => None,
            };
            answer.files.push(match file {
                Some(file) => replace_one(file, asked, &request),
                None => ReplacedFile {
                    path: path.to_owned(),
                    replaced: 0,
                    version: None,
                    skipped: Some(Skipped::Unreadable),
                },
            });
        }
        if answer.files.iter().any(|file| file.replaced > 0) {
            data.changed_workspace(task_id);
        }
        Ok(answer)
    }
}

#[cfg(test)]
#[path = "fake_search_tests.rs"]
mod tests;
