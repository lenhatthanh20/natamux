//! The rows of Open a file by name (Mod+P, T-0402). The query is a file name, with an optional
//! line and column (`name:120:5`). Every char of the name must be in the path, in order; a match
//! in the file name ranks before a match that needs the folders. With no name the rows are the
//! task's open files, then the ones closed last.

use crate::components::go_to_line::parse_line_target;
use crate::git::change_rules::split_path;

/// More rows than this are never shown: a longer list is for typing to narrow.
pub const MAX_ROWS: usize = 50;
/// A match in the file name is worth more than any match in the folders.
const IN_NAME: i32 = 10_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileRow {
    pub path: String,
    /// The line and column (1-based) typed after the name.
    pub line: Option<(u32, Option<u32>)>,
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

fn is_separator(c: char) -> bool {
    matches!(c, '/' | '_' | '-' | '.' | ' ')
}

/// How well the chars of `query` (lower case) are in `text`, in order, case ignored: higher for
/// chars next to each other and at the start of a word. None when one is missing.
fn score(query: &[char], text: &str) -> Option<i32> {
    let mut score = 0;
    let mut at = 0;
    let mut after_match = false;
    let mut before: Option<char> = None;
    for c in text.chars() {
        let wanted = query.get(at).copied();
        let matched = wanted.is_some_and(|wanted| c.to_lowercase().eq(std::iter::once(wanted)));
        if matched {
            score += 1;
            if after_match {
                score += 3;
            }
            if before.is_none_or(is_separator) {
                score += 2;
            }
            at += 1;
        }
        after_match = matched;
        before = Some(c);
    }
    (at == query.len()).then_some(score)
}

/// The rank of `path` for the name `query` (lower case): higher is better.
fn rank(query: &[char], path: &str) -> Option<i32> {
    let name = split_path(path).1;
    let in_name = if query.contains(&'/') {
        None
    } else {
        score(query, name).map(|found| IN_NAME + found * 10 - name.chars().count() as i32)
    };
    in_name.or_else(|| score(query, path).map(|found| found * 10 - path.chars().count() as i32))
}

/// The rows for `query`: the best `MAX_ROWS` of `files`; with no name, `recent` in its order.
pub fn file_rows(files: &[String], recent: &[String], query: &str) -> Vec<FileRow> {
    let (name, line) = parse_query(query);
    let row = |path: &String| FileRow {
        path: path.clone(),
        line,
    };
    if name.is_empty() {
        return recent.iter().take(MAX_ROWS).map(row).collect();
    }
    let wanted: Vec<char> = name.to_lowercase().chars().collect();
    let mut found: Vec<(i32, &String)> = files
        .iter()
        .filter_map(|path| Some((rank(&wanted, path)?, path)))
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
    found
        .into_iter()
        .take(MAX_ROWS)
        .map(|(_, path)| row(path))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files() -> Vec<String> {
        [
            "docs/editor/notes.md",
            "src/files/file_editor.rs",
            "src/files/file_tree.rs",
            "src/git/editor_find.rs",
            "src/main.rs",
        ]
        .map(String::from)
        .to_vec()
    }

    fn paths(query: &str) -> Vec<String> {
        file_rows(&files(), &[], query)
            .into_iter()
            .map(|row| row.path)
            .collect()
    }

    #[test]
    fn finds_a_file_by_chars_of_its_name_in_order() {
        // The last one has the chars only across its folders.
        assert_eq!(
            paths("edtrs"),
            [
                "src/git/editor_find.rs",
                "src/files/file_editor.rs",
                "docs/editor/notes.md"
            ]
        );
        assert_eq!(paths("MAIN"), ["src/main.rs"]);
        assert!(paths("zzz").is_empty());
    }

    #[test]
    fn a_match_in_the_file_name_ranks_before_a_match_in_the_folders() {
        // `docs/editor/notes.md` has "editor" only in its folders.
        let found = paths("editor");
        assert_eq!(found.len(), 3);
        assert_eq!(
            found.last().map(String::as_str),
            Some("docs/editor/notes.md")
        );
        // A `/` asks for the path.
        assert_eq!(paths("git/find"), ["src/git/editor_find.rs"]);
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
        assert!(file_rows(&files(), &[], "").is_empty());
    }

    #[test]
    fn shows_at_most_fifty_rows() {
        let many: Vec<String> = (0..80).map(|n| format!("src/a{n}.rs")).collect();
        assert_eq!(file_rows(&many, &[], "a").len(), MAX_ROWS);
    }
}
