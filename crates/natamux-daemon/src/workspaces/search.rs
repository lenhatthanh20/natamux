//! Search in files (T-0432): every file of the worktree that git tracks or would add, in the
//! folder and the file mask asked for, read with the guards of the files explorer and matched
//! with the rule of the editor find bar (`text_find`).

use std::collections::HashMap;
use std::ops::Range;
use std::path::{Component, Path};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use natamux_core::workspaces::file_mask::FileMask;
use natamux_core::workspaces::text_find::{FindOptions, MAX_MATCHES, Matcher};
use natamux_git::file_diff::MAX_FILE_BYTES;
use natamux_git::tracked::list_files;
use natamux_proto::workspaces::search::{
    FileMatches, LineMatch, SearchAnswer, SearchQuery, Truncated,
};

use crate::workspaces::errors::{WorkspaceError, WorkspaceResult};
use crate::workspaces::files::{resolve_inside, resolve_inside_real, text_of, version_of};
use crate::workspaces::symbols::queue::pool_size;

/// Matching lines in one answer, over all files.
pub const MAX_LINES: usize = 1000;
/// A longer line is cut around its first match.
pub const MAX_LINE_CHARS: usize = 400;
pub const SEARCH_TIME: Duration = Duration::from_secs(10);
/// Chars kept before the first match when a long line is cut.
const CONTEXT_CHARS: usize = 100;

pub fn options_of(query: &SearchQuery) -> FindOptions {
    FindOptions {
        match_case: query.match_case,
        whole_word: query.whole_word,
        regex: query.regex,
    }
}

/// Whether a path of the worktree has only plain parts: not absolute, no `.`, `..` or `.git`.
pub fn is_plain_path(path: &str) -> bool {
    Path::new(path)
        .components()
        .all(|part| matches!(part, Component::Normal(name) if !name.eq_ignore_ascii_case(".git")))
}

/// The folder without a `/` at the end; refused when it is not a plain path.
fn folder_of(folder: &str) -> WorkspaceResult<&str> {
    let folder = folder.trim_end_matches('/');
    if is_plain_path(folder) {
        Ok(folder)
    } else {
        Err(WorkspaceError::BadRequest(format!(
            "folder: {folder} is not a folder of the workspace"
        )))
    }
}

/// The text and the version of a file the search may read. None for a file it skips: outside
/// the worktree, in `.git`, not a file, too large, binary or not UTF-8.
pub(super) fn read_text(root: &Path, path: &str) -> Option<(String, String)> {
    let file = resolve_inside(root, path).ok()?;
    if !file.is_file || file.size > MAX_FILE_BYTES {
        return None;
    }
    let bytes = file.read().ok()?;
    let version = version_of(&bytes);
    Some((text_of(bytes)?, version))
}

/// The files of `root` with the term, in path order. `stop` is asked between two files: true
/// ends the search (a newer one of the same task runs).
pub fn search(
    root: &Path,
    query: &SearchQuery,
    max_files: usize,
    stop: &dyn Fn() -> bool,
) -> WorkspaceResult<SearchAnswer> {
    let folder = folder_of(&query.folder)?;
    let prefix = format!("{folder}/");
    let options = options_of(query);
    let mask = FileMask::parse(&query.mask);
    let (paths, cut) = list_files(root, max_files)?;
    let deadline = Instant::now() + SEARCH_TIME;
    let mut answer = SearchAnswer {
        truncated: cut.then_some(Truncated::Files),
        ..SearchAnswer::default()
    };
    let wanted: Vec<String> = paths
        .into_iter()
        .filter(|path| {
            let name = path.rsplit('/').next().unwrap_or(path.as_str());
            (folder.is_empty() || path.starts_with(&prefix)) && mask.passes(name)
        })
        .collect();
    let ended = || stop() || Instant::now() >= deadline;
    let matcher = match Matcher::new(&query.term, options) {
        Ok(matcher) => matcher,
        Err(_) => return bad_term(root, &wanted, &ended, answer),
    };
    // A root that cannot be resolved has no file to read, as before.
    let Ok(real_root) = root.canonicalize() else {
        if !wanted.is_empty() && ended() {
            answer.truncated = Some(Truncated::Time);
        }
        return Ok(answer);
    };
    let scan = Scan {
        root,
        real_root: &real_root,
        paths: &wanted,
        matcher: matcher.as_ref(),
    };
    scan.run(&ended, &mut answer);
    Ok(answer)
}

/// A regex that does not parse fails at the first file the search could read, as it did when
/// each file compiled the term.
fn bad_term(
    root: &Path,
    paths: &[String],
    ended: &dyn Fn() -> bool,
    mut answer: SearchAnswer,
) -> WorkspaceResult<SearchAnswer> {
    for path in paths {
        if ended() {
            answer.truncated = Some(Truncated::Time);
            break;
        }
        if read_text(root, path).is_some() {
            return Err(WorkspaceError::BadRequest(
                "term: The regex is not valid".into(),
            ));
        }
    }
    Ok(answer)
}

/// What one file gave: its rows up to `MAX_LINES`, cut later by the rows of the files before it.
struct FileHit {
    version: String,
    matches: Vec<LineMatch>,
    /// More rows than `MAX_LINES`.
    left_out: bool,
    match_count: usize,
}

/// The files of one search, read on the parse threads and merged in path order, so the answer
/// equals that of one thread (ripgrep's shape, T-0438 B-E7).
struct Scan<'a> {
    root: &'a Path,
    real_root: &'a Path,
    paths: &'a [String],
    matcher: Option<&'a Matcher>,
}

impl Scan<'_> {
    fn run(&self, ended: &dyn Fn() -> bool, answer: &mut SearchAnswer) {
        let threads = pool_size().min(self.paths.len()).max(1);
        let next = AtomicUsize::new(0);
        let quit = AtomicBool::new(false);
        let (send, results) = mpsc::channel::<(usize, Option<FileHit>)>();
        std::thread::scope(|scope| {
            for _ in 0..threads {
                let send = send.clone();
                let (next, quit) = (&next, &quit);
                scope.spawn(move || {
                    while !quit.load(Ordering::Relaxed) {
                        let at = next.fetch_add(1, Ordering::Relaxed);
                        let Some(path) = self.paths.get(at) else {
                            break;
                        };
                        if send.send((at, self.file(path))).is_err() {
                            break;
                        }
                    }
                });
            }
            drop(send);
            self.merge(&results, ended, answer);
            quit.store(true, Ordering::Relaxed);
        });
    }

    /// None: the file is skipped or has no match. The SHA-256 is made only for a match.
    fn file(&self, path: &str) -> Option<FileHit> {
        let matcher = self.matcher?;
        let file = resolve_inside_real(self.root, self.real_root, path).ok()?;
        if !file.is_file || file.size > MAX_FILE_BYTES {
            return None;
        }
        let text = text_of(file.read().ok()?)?;
        let ranges = matcher.find_ranges(&text);
        if ranges.is_empty() {
            return None;
        }
        let (matches, left_out) = line_matches(&text, &ranges, MAX_LINES);
        Some(FileHit {
            version: version_of(text.as_bytes()),
            matches,
            left_out,
            match_count: ranges.len(),
        })
    }

    /// The loop of the one-thread search, over the results in path order.
    fn merge(
        &self,
        results: &mpsc::Receiver<(usize, Option<FileHit>)>,
        ended: &dyn Fn() -> bool,
        answer: &mut SearchAnswer,
    ) {
        let mut early: HashMap<usize, Option<FileHit>> = HashMap::new();
        let mut rows = 0;
        for (at, path) in self.paths.iter().enumerate() {
            if rows >= MAX_LINES {
                answer.truncated = Some(Truncated::Matches);
                return;
            }
            // A stopped search answers too, but the app drops it: a newer request is out.
            if ended() {
                answer.truncated = Some(Truncated::Time);
                return;
            }
            let hit = loop {
                if let Some(hit) = early.remove(&at) {
                    break hit;
                }
                match results.recv() {
                    Ok((done, hit)) => {
                        early.insert(done, hit);
                    }
                    Err(_) => break None,
                }
            };
            let Some(mut hit) = hit else {
                continue;
            };
            let room = MAX_LINES - rows;
            if hit.left_out || hit.matches.len() > room || hit.match_count >= MAX_MATCHES {
                answer.truncated = Some(Truncated::Matches);
            }
            hit.matches.truncate(room);
            rows += hit.matches.len();
            let match_count = hit.match_count as u32;
            answer.match_count += match_count;
            answer.file_count += 1;
            answer.files.push(FileMatches {
                path: path.clone(),
                version: hit.version,
                matches: hit.matches,
                match_count,
            });
        }
    }
}

/// One row per line that holds the start of a match, `limit` rows at most, in line order. Also
/// says whether rows were left out.
pub fn line_matches(text: &str, ranges: &[Range<usize>], limit: usize) -> (Vec<LineMatch>, bool) {
    let mut rows = Vec::new();
    // The line of the byte `counted`.
    let (mut line, mut counted) = (1u32, 0);
    let mut index = 0;
    while let Some(first) = ranges.get(index) {
        if rows.len() >= limit {
            return (rows, true);
        }
        let before = text.get(counted..first.start).unwrap_or("");
        line += before.bytes().filter(|byte| *byte == b'\n').count() as u32;
        counted = first.start;
        let line_start = text
            .get(..first.start)
            .and_then(|head| head.rfind('\n'))
            .map_or(0, |at| at + 1);
        let line_end = text
            .get(first.start..)
            .and_then(|tail| tail.find('\n'))
            .map_or(text.len(), |at| first.start + at);
        // A match that starts on the line end itself (a regex with `\n`) belongs to the line.
        let on_line: Vec<&Range<usize>> = ranges
            .get(index..)
            .unwrap_or_default()
            .iter()
            .take_while(|range| range.start <= line_end)
            .collect();
        index += on_line.len().max(1);
        let full = text.get(line_start..line_end).unwrap_or("");
        let full = full.strip_suffix('\r').unwrap_or(full);
        rows.push(row(full, line_start, line, &on_line));
    }
    (rows, false)
}

/// The row of one line. `full` is the line without its line end; it starts at byte
/// `line_start` of the file.
fn row(full: &str, line_start: usize, line: u32, on_line: &[&Range<usize>]) -> LineMatch {
    let chars_to = |byte: usize| {
        let byte = byte.saturating_sub(line_start).min(full.len());
        full.get(..byte).map_or(0, |head| head.chars().count())
    };
    let spans: Vec<(usize, usize)> = on_line
        .iter()
        .map(|range| (chars_to(range.start), chars_to(range.end)))
        .collect();
    let first_char = spans.first().map_or(0, |span| span.0);
    let total = full.chars().count();
    let from = if total <= MAX_LINE_CHARS {
        0
    } else {
        first_char
            .saturating_sub(CONTEXT_CHARS)
            .min(total - MAX_LINE_CHARS)
    };
    let to = (from + MAX_LINE_CHARS).min(total);
    let line_text: String = full.chars().skip(from).take(to - from).collect();
    let ranges = spans
        .iter()
        .map(|&(start, end)| (start.clamp(from, to) - from, end.clamp(from, to) - from))
        .filter(|(start, end)| start < end)
        .map(|(start, end)| (start as u32, end as u32))
        .collect();
    let first = on_line.first().map_or(0..0, |r| r.start..r.end);
    LineMatch {
        line,
        column: first_char as u32 + 1,
        start: first.start as u64,
        end: first.end as u64,
        line_start: line_start as u64,
        line_text,
        ranges,
        starts: on_line.iter().map(|range| range.start as u64).collect(),
    }
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;
