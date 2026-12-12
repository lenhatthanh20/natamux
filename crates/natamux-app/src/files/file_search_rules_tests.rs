#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use natamux_proto::workspaces::search::{FileMatches, ReplacedFile};

use super::*;

fn line(number: u32, text: &str, ranges: &[(u32, u32)], starts: &[u64]) -> LineMatch {
    LineMatch {
        line: number,
        column: ranges.first().map_or(1, |(from, _)| from + 1),
        start: starts.first().copied().unwrap_or(0),
        end: 0,
        line_start: 0,
        line_text: text.to_owned(),
        ranges: ranges.to_vec(),
        starts: starts.to_vec(),
    }
}

/// `a.rs` with lines 1 and 3, `b/c.rs` with line 2.
fn answer() -> SearchAnswer {
    SearchAnswer {
        files: vec![
            FileMatches {
                path: "a.rs".into(),
                version: "va".into(),
                matches: vec![
                    line(1, "let foo = foo;", &[(4, 7), (10, 13)], &[4, 10]),
                    line(3, "  foo()", &[(2, 5)], &[30]),
                ],
                match_count: 3,
            },
            FileMatches {
                path: "b/c.rs".into(),
                version: "vc".into(),
                matches: vec![line(2, "Foo", &[(0, 3)], &[8])],
                match_count: 1,
            },
        ],
        match_count: 4,
        file_count: 2,
        truncated: None,
    }
}

fn header(file: usize) -> SearchRow {
    SearchRow::Header { file }
}

fn row(file: usize, line: usize) -> SearchRow {
    SearchRow::Match { file, line }
}

#[test]
fn the_query_cleans_the_folder_and_drops_it_off_directory_scope() {
    let mut form = SearchForm {
        term: "foo".into(),
        folder: " /crates\\git/ ".into(),
        mask: " *.rs ".into(),
        ..SearchForm::default()
    };
    assert_eq!(form.query().folder, "");
    assert_eq!(form.query().mask, "*.rs");
    form.in_folder = true;
    assert_eq!(form.query().folder, "crates/git");
    form.preserve_case = true;
    assert!(form.keeps_case());
    form.options.regex = true;
    assert!(!form.keeps_case());
}

#[test]
fn history_keeps_twenty_distinct_terms_newest_first() {
    let mut history = Vec::new();
    for index in 0..25 {
        push_history(&mut history, &format!("t{index}"));
    }
    push_history(&mut history, "t10");
    push_history(&mut history, "");
    assert_eq!(history.len(), HISTORY_KEPT);
    assert_eq!(history[0], "t10");
    assert_eq!(history[1], "t24");
    assert_eq!(history.iter().filter(|term| *term == "t10").count(), 1);
}

#[test]
fn rows_group_by_file_and_fold() {
    let answer = answer();
    let none = BTreeSet::new();
    let all = rows_of(&answer, &none, &BTreeSet::new(), false);
    assert_eq!(all, [header(0), row(0, 0), row(0, 1), header(1), row(1, 0)]);
    let folded = BTreeSet::from(["a.rs".to_owned()]);
    let rows = rows_of(&answer, &folded, &BTreeSet::new(), false);
    assert_eq!(rows, [header(0), header(1), row(1, 0)]);
    assert_eq!(header_of(&all, 2), Some(0));
    assert_eq!(header_of(&all, 4), Some(3));
}

#[test]
fn find_mode_hides_dismissed_rows_and_empty_files() {
    let answer = answer();
    let mut dismissed = BTreeSet::new();
    toggle_dismissed(&answer, row(0, 1), &mut dismissed);
    toggle_dismissed(&answer, header(1), &mut dismissed);
    let none = BTreeSet::new();
    let rows = rows_of(&answer, &none, &dismissed, true);
    assert_eq!(rows, [header(0), row(0, 0)]);
    // Replace mode shows them, struck through.
    assert_eq!(rows_of(&answer, &none, &dismissed, false).len(), 5);
    assert!(is_dismissed(&answer, header(1), &dismissed));
    assert!(!is_dismissed(&answer, header(0), &dismissed));
    // The same key brings them back.
    toggle_dismissed(&answer, header(1), &mut dismissed);
    toggle_dismissed(&answer, row(0, 1), &mut dismissed);
    assert!(dismissed.is_empty());
}

#[test]
fn a_header_dismisses_all_its_lines_then_brings_them_back() {
    let answer = answer();
    let mut dismissed = BTreeSet::new();
    toggle_dismissed(&answer, row(0, 0), &mut dismissed);
    toggle_dismissed(&answer, header(0), &mut dismissed);
    assert_eq!(dismissed.len(), 2);
    toggle_dismissed(&answer, header(0), &mut dismissed);
    assert!(dismissed.is_empty());
}

#[test]
fn the_selection_stays_on_the_same_path_and_line() {
    let answer = answer();
    let none = BTreeSet::new();
    let rows = rows_of(&answer, &none, &BTreeSet::new(), false);
    let key = row_key(&answer, row(1, 0));
    assert_eq!(key, Some(("b/c.rs".to_owned(), Some(2))));
    assert_eq!(keep_selection(&answer, &rows, key.as_ref()), 4);
    let gone = ("b/c.rs".to_owned(), Some(9));
    assert_eq!(keep_selection(&answer, &rows, Some(&gone)), 0);
    assert_eq!(keep_selection(&answer, &rows, None), 0);
}

#[test]
fn steps_wrap_and_pages_stop_at_the_ends() {
    assert_eq!(step_row(5, 4, true, None), 0);
    assert_eq!(step_row(5, 0, false, None), 4);
    assert_eq!(step_row(5, 3, true, Some(10)), 4);
    assert_eq!(step_row(5, 3, false, Some(10)), 0);
    assert_eq!(step_row(0, 0, true, None), 0);
}

#[test]
fn the_count_label_says_how_many_or_why_not() {
    let mut answer = answer();
    assert_eq!(count_label("", false, false, false, Some(&answer)), "");
    assert_eq!(count_label("(", true, false, false, None), "Invalid regex");
    assert_eq!(
        count_label("foo", false, true, false, None),
        "Searching\u{2026}"
    );
    assert_eq!(
        count_label("foo", false, false, true, None),
        "Search failed"
    );
    assert_eq!(
        count_label("foo", false, false, false, Some(&answer)),
        "4 matches in 2 files"
    );
    answer.truncated = Some(Truncated::Matches);
    assert_eq!(
        count_label("foo", false, false, false, Some(&answer)),
        "4+ matches in 2+ files"
    );
    assert_eq!(
        truncated_note(&answer),
        Some("1000+ matches. Narrow the search.")
    );
    let empty = SearchAnswer::default();
    assert_eq!(
        count_label("foo", false, false, false, Some(&empty)),
        "No results"
    );
    assert_eq!(truncated_note(&empty), None);
}

#[test]
fn a_folder_with_no_file_under_it_does_not_exist() {
    let files = vec!["crates/git/a.rs".to_owned(), "b.rs".to_owned()];
    assert!(!no_such_folder(&files, "crates/git/"));
    assert!(!no_such_folder(&files, ""));
    assert!(no_such_folder(&files, "crates/gi"));
}

#[test]
fn a_row_drops_leading_space_and_marks_each_match() {
    let answer = answer();
    let pieces = line_pieces(&answer.files[0].matches[1], None);
    let texts: Vec<(&str, PieceKind)> = pieces.iter().map(|p| (p.text.as_str(), p.kind)).collect();
    assert_eq!(texts, [("foo", PieceKind::Found), ("()", PieceKind::Plain)]);
    let pieces = line_pieces(&answer.files[0].matches[0], None);
    assert_eq!(pieces.len(), 5);
    assert_eq!(pieces[3].text, "foo");
    assert_eq!(pieces[3].kind, PieceKind::Found);
}

#[test]
fn a_replace_row_shows_the_old_and_the_new_text() {
    let form = SearchForm {
        term: "foo".into(),
        with: "bar".into(),
        preserve_case: true,
        ..SearchForm::default()
    };
    let answer = answer();
    let pieces = line_pieces(&answer.files[1].matches[0], Some(&form));
    let texts: Vec<(&str, PieceKind)> = pieces.iter().map(|p| (p.text.as_str(), p.kind)).collect();
    assert_eq!(texts, [("Foo", PieceKind::Old), ("Bar", PieceKind::New)]);
    let regex = SearchForm {
        term: r"(\w+)_id".into(),
        with: "${1}Id".into(),
        options: FindOptions {
            regex: true,
            ..FindOptions::default()
        },
        ..SearchForm::default()
    };
    let user = line(1, "user_id", &[(0, 7)], &[0]);
    let pieces = line_pieces(&user, Some(&regex));
    assert_eq!(pieces[1].text, "userId");
    assert_eq!(pieces[1].kind, PieceKind::New);
}

#[test]
fn replace_all_sends_whole_files_and_the_starts_of_the_rest() {
    let answer = answer();
    let mut dismissed = BTreeSet::new();
    let plan = replace_plan(&answer, &ReplaceScope::All, &dismissed, &[]);
    assert_eq!(plan.files.len(), 2);
    assert_eq!(plan.files[0].starts, None);
    assert_eq!(plan.matches, 4);
    dismissed.insert(("a.rs".to_owned(), 3));
    let plan = replace_plan(
        &answer,
        &ReplaceScope::All,
        &dismissed,
        &["b/c.rs".to_owned()],
    );
    assert_eq!(plan.files.len(), 1);
    assert_eq!(plan.files[0].starts, Some(vec![4, 10]));
    assert_eq!(plan.files[0].version, "va");
    assert_eq!((plan.matches, plan.unsaved), (2, 1));
}

#[test]
fn replace_of_a_row_or_a_file_sends_only_that() {
    let answer = answer();
    let none = BTreeSet::new();
    let scope = ReplaceScope::Line(("a.rs".to_owned(), 3));
    let plan = replace_plan(&answer, &scope, &none, &[]);
    assert_eq!(plan.files.len(), 1);
    assert_eq!(plan.files[0].starts, Some(vec![30]));
    let plan = replace_plan(&answer, &ReplaceScope::File("b/c.rs".into()), &none, &[]);
    assert_eq!(plan.files[0].path, "b/c.rs");
    assert_eq!(plan.files[0].starts, None);
    // A dismissed row is never replaced.
    let dismissed = BTreeSet::from([("a.rs".to_owned(), 3)]);
    assert!(
        replace_plan(&answer, &scope, &dismissed, &[])
            .files
            .is_empty()
    );
}

#[test]
fn the_confirm_counts_and_warns() {
    let answer = answer();
    let none = BTreeSet::new();
    let plan = replace_plan(&answer, &ReplaceScope::All, &none, &["b/c.rs".to_owned()]);
    let (title, text) = confirm_text(&plan, Some(Truncated::Matches));
    assert_eq!(title, "Replace 3 matches in 1 file?");
    assert_eq!(
        text,
        "1 file with unsaved edits is skipped. The list is cut at 1000 lines; all matches in \
         the 1 files are replaced."
    );
    let plan = replace_plan(&answer, &ReplaceScope::All, &none, &[]);
    assert_eq!(confirm_text(&plan, None).1, "");
    // T-0441: a search cut by the file count or the time gave no warning.
    assert_eq!(
        confirm_text(&plan, Some(Truncated::Files)).1,
        "Only the first 200000 files were searched."
    );
    assert_eq!(
        confirm_text(&plan, Some(Truncated::Time)).1,
        "The search took too long and was cut."
    );
}

#[test]
fn the_toast_counts_what_was_replaced_and_skipped() {
    let file = |path: &str, replaced: u32, skipped: Option<Skipped>| ReplacedFile {
        path: path.into(),
        replaced,
        version: None,
        skipped,
    };
    let answer = ReplaceAnswer {
        files: vec![
            file("a", 3, None),
            file("b", 2, None),
            file("c", 0, Some(Skipped::Changed)),
            file("d", 0, Some(Skipped::TooLarge)),
            file("e", 0, Some(Skipped::WriteFailed)),
        ],
    };
    let (text, detail) = toast_text(&answer, 1);
    assert_eq!(text, "Replaced 5 matches in 2 files.");
    assert_eq!(
        detail.as_deref(),
        Some("1 file changed on disk. 1 file has unsaved edits. 2 files could not be written.")
    );
    let one = ReplaceAnswer {
        files: vec![file("a", 1, None)],
    };
    assert_eq!(
        toast_text(&one, 0),
        ("Replaced 1 match in 1 file.".into(), None)
    );
}
