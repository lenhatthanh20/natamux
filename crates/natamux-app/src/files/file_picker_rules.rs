//! The rows of Go to File (Mod+P, T-0402, T-0432). The query is a file name, with an optional
//! line and column (`name:120:5`). Words split by spaces must all match, in any order: loose
//! chars with camel humps and word starts, `*` and `?` patterns, `dir/name` parts (the matcher
//! is `file_picker_match.rs`). An exact name comes first, then rows of recent files, then the
//! others. With no name the rows are the task's open files, then the ones closed last.

use std::cmp::Ordering;
use std::ops::Range;

use super::file_picker_match::{match_word, may_match};
use crate::components::go_to_line::parse_line_target;
use crate::git::change_rules::split_path;

/// More rows than this are never shown: a longer list is for typing to narrow.
pub const MAX_ROWS: usize = 50;

/// The group of a row; the view shows a label line where the group changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum FileGroup {
    Recent,
    Results,
}

impl FileGroup {
    pub fn label(self) -> &'static str {
        match self {
            FileGroup::Recent => "recently opened",
            FileGroup::Results => "file results",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileRow {
    pub path: String,
    /// The line and column (1-based) typed after the name.
    pub line: Option<(u32, Option<u32>)>,
    /// The char ranges that matched in the file name and in the folder label (no end slash).
    pub name_ranges: Vec<Range<usize>>,
    pub folder_ranges: Vec<Range<usize>>,
    pub group: FileGroup,
}

/// The name part of `query`, and the line and column after its first `:` when they are numbers.
pub fn parse_query(query: &str) -> (&str, Option<(u32, Option<u32>)>) {
    let query = query.trim();
    match query.split_once(':') {
        Some((name, target)) => match parse_line_target(target) {
            Some(line) => (name.trim(), Some(line)),
            // `name:` while the line is being typed.
            None if target.trim().is_empty() => (name.trim(), None),
            None => (query, None),
        },
        None => (query, None),
    }
}

/// Numbers the rankings of Go to File: only the newest one may show its rows, so a late result
/// never replaces a newer query's rows (T-0438 B-E8).
#[derive(Default)]
pub struct Newest(u64);

impl Newest {
    pub fn start(&mut self) -> u64 {
        self.0 += 1;
        self.0
    }

    pub fn is_newest(&self, ranking: u64) -> bool {
        ranking == self.0
    }
}

/// A matched row with what orders it.
struct Ranked {
    row: FileRow,
    exact: bool,
    in_name: bool,
    /// Higher for a file earlier in `recent`; 0 when it is not there.
    recent: usize,
    score: i32,
}

impl Ranked {
    /// An exact name first (row 1 even when it is not recent, so its label may show twice);
    /// then the recent group, a name match, a recent file, the score.
    fn order(&self, other: &Self) -> Ordering {
        other
            .exact
            .cmp(&self.exact)
            .then_with(|| self.row.group.cmp(&other.row.group))
            .then_with(|| other.in_name.cmp(&self.in_name))
            .then_with(|| other.recent.cmp(&self.recent))
            .then_with(|| other.score.cmp(&self.score))
            .then_with(|| self.row.path.cmp(&other.row.path))
    }
}

fn to_ranges(mut at: Vec<usize>) -> Vec<Range<usize>> {
    at.sort_unstable();
    at.dedup();
    let mut ranges: Vec<Range<usize>> = Vec::new();
    for index in at {
        match ranges.last_mut() {
            Some(last) if last.end == index => last.end = index + 1,
            _ => ranges.push(index..index + 1),
        }
    }
    ranges
}

fn plain_row(path: &str, line: Option<(u32, Option<u32>)>, group: FileGroup) -> FileRow {
    FileRow {
        path: path.to_owned(),
        line,
        name_ranges: Vec::new(),
        folder_ranges: Vec::new(),
        group,
    }
}

fn rank(
    path: &str,
    words: &[String],
    recent: &[String],
    line: Option<(u32, Option<u32>)>,
) -> Option<Ranked> {
    if !words.iter().all(|word| may_match(word, path)) {
        return None;
    }
    let (folder, name) = split_path(path);
    let folder_len = folder.chars().count();
    let (mut score, mut in_name, mut at) = (0, true, Vec::new());
    for word in words {
        let found = match_word(word, folder, name)?;
        score += found.score;
        in_name &= found.in_name;
        at.extend(found.at);
    }
    let (in_folder, in_file): (Vec<usize>, Vec<usize>) =
        at.into_iter().partition(|i| *i < folder_len);
    let place = recent.iter().position(|kept| kept == path);
    let mut row = plain_row(
        path,
        line,
        place.map_or(FileGroup::Results, |_| FileGroup::Recent),
    );
    row.folder_ranges = to_ranges(in_folder);
    row.name_ranges = to_ranges(in_file.into_iter().map(|i| i - folder_len).collect());
    Some(Ranked {
        exact: words.len() == 1 && words.first().is_some_and(|w| *w == name.to_lowercase()),
        in_name,
        recent: place.map_or(0, |place| recent.len() - place),
        score: score * 10 - name.chars().count() as i32,
        row,
    })
}

/// The rows for `query`: the best `MAX_ROWS` of `files`; with no name, `recent` in its order.
pub fn file_rows(files: &[String], recent: &[String], query: &str) -> Vec<FileRow> {
    let (name, line) = parse_query(query);
    let words: Vec<String> = name.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return recent
            .iter()
            .take(MAX_ROWS)
            .map(|path| plain_row(path, line, FileGroup::Recent))
            .collect();
    }
    let mut found: Vec<Ranked> = files
        .iter()
        .filter_map(|path| rank(path, &words, recent, line))
        .collect();
    found.sort_by(Ranked::order);
    found.into_iter().take(MAX_ROWS).map(|r| r.row).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files() -> Vec<String> {
        [
            "docs/editor/notes.md",
            "Cargo.toml",
            "crates/app/Cargo.toml",
            "src/files/file_editor.rs",
            "src/files/file_picker.rs",
            "src/files/file_picker_rules.rs",
            "src/f_i_l_e_s/pick.rs",
            "src/files/file_tree.rs",
            "src/git/editor_find.rs",
            "src/main.rs",
        ]
        .map(String::from)
        .to_vec()
    }

    fn paths_in(files: &[String], recent: &[String], query: &str) -> Vec<String> {
        file_rows(files, recent, query)
            .into_iter()
            .map(|row| row.path)
            .collect()
    }

    fn paths(query: &str) -> Vec<String> {
        paths_in(&files(), &[], query)
    }

    #[test]
    fn camel_humps_and_word_starts_find_a_file() {
        assert!(paths("fpr").contains(&"src/files/file_picker_rules.rs".to_owned()));
        let camel = ["app/FileEditor.php".to_owned(), "app/fine.php".to_owned()];
        assert_eq!(paths_in(&camel, &[], "FE")[0], "app/FileEditor.php");
        assert!(paths("zzz").is_empty());
    }

    #[test]
    fn several_words_match_in_any_order() {
        let found = paths("rules picker");
        assert_eq!(found, ["src/files/file_picker_rules.rs"]);
        assert_eq!(paths("picker rules"), found);
    }

    #[test]
    fn wildcards_match_as_a_pattern() {
        assert_eq!(paths("file_*_rules.rs"), ["src/files/file_picker_rules.rs"]);
        assert_eq!(
            paths("file_picker_rule?.rs"),
            ["src/files/file_picker_rules.rs"]
        );
        assert_eq!(paths("*.toml"), ["Cargo.toml", "crates/app/Cargo.toml"]);
    }

    #[test]
    fn path_parts_rank_a_folder_and_name_match_first() {
        let found = paths("files/pick");
        assert_eq!(
            found.first().map(String::as_str),
            Some("src/files/file_picker.rs")
        );
        assert!(found.contains(&"src/f_i_l_e_s/pick.rs".to_owned()));
        // Not a path part: loose chars over the whole path still work.
        assert_eq!(paths("git/find"), ["src/git/editor_find.rs"]);
    }

    #[test]
    fn a_recent_file_ranks_first_and_is_in_the_recent_group() {
        let some = ["src/amain.rs", "src/zmain.rs"].map(String::from).to_vec();
        assert_eq!(
            paths_in(&some, &[], "main"),
            ["src/amain.rs", "src/zmain.rs"]
        );
        let recent = ["src/zmain.rs".to_owned()];
        let rows = file_rows(&some, &recent, "main");
        assert_eq!(rows[0].path, "src/zmain.rs");
        assert_eq!(rows[0].group, FileGroup::Recent);
        assert_eq!(rows[1].group, FileGroup::Results);
    }

    #[test]
    fn an_exact_name_comes_first() {
        let some = ["src/main_loop.rs", "src/xmain.rs", "src/Main"]
            .map(String::from)
            .to_vec();
        assert_eq!(paths_in(&some, &[], "main")[0], "src/Main");
        // Also above a recent file that only contains the name.
        let recent = ["src/xmain.rs".to_owned()];
        assert_eq!(paths_in(&some, &recent, "main")[0], "src/Main");
    }

    #[test]
    #[allow(clippy::single_range_in_vec_init)]
    fn the_matched_chars_are_ranges_of_the_name_and_of_the_folder() {
        let rows = file_rows(&files(), &[], "files/pick");
        assert_eq!(rows[0].path, "src/files/file_picker.rs");
        assert_eq!(rows[0].name_ranges, [5..9]);
        assert_eq!(rows[0].folder_ranges, [4..9]);
        let rows = file_rows(&files(), &[], "main");
        assert_eq!(rows[0].name_ranges, [0..4]);
        assert!(rows[0].folder_ranges.is_empty());
    }

    #[test]
    fn a_line_and_a_column_can_follow_the_name() {
        assert_eq!(
            parse_query("main.rs:120:5"),
            ("main.rs", Some((120, Some(5))))
        );
        assert_eq!(parse_query(" main.rs:7 "), ("main.rs", Some((7, None))));
        assert_eq!(parse_query("main.rs:"), ("main.rs", None));
        assert_eq!(parse_query("main.rs:x"), ("main.rs:x", None));
        let rows = file_rows(&files(), &[], "main:12");
        assert_eq!(rows[0].path, "src/main.rs");
        assert_eq!(rows[0].line, Some((12, None)));
    }

    #[test]
    fn no_name_lists_the_recent_files_in_their_order() {
        let recent = ["src/main.rs", "docs/editor/notes.md"]
            .map(String::from)
            .to_vec();
        let rows = file_rows(&files(), &recent, "  ");
        let found: Vec<&str> = rows.iter().map(|row| row.path.as_str()).collect();
        assert_eq!(found, ["src/main.rs", "docs/editor/notes.md"]);
        assert!(rows.iter().all(|row| row.group == FileGroup::Recent));
        assert!(file_rows(&files(), &[], "").is_empty());
    }

    #[test]
    fn shows_at_most_fifty_rows() {
        let many: Vec<String> = (0..80).map(|n| format!("src/a{n}.rs")).collect();
        assert_eq!(file_rows(&many, &[], "a").len(), MAX_ROWS);
    }
}
