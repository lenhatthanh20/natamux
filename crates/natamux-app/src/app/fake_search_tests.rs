use natamux_client::ClientError;

use super::*;

const TASK: &str = "T-0143";

fn query(term: &str) -> SearchQuery {
    SearchQuery {
        term: term.to_owned(),
        ..SearchQuery::default()
    }
}

fn replace_all(term: &str, with: &str, found: &SearchAnswer) -> ReplaceRequest {
    ReplaceRequest {
        query: query(term),
        with: with.to_owned(),
        preserve_case: false,
        files: found
            .files
            .iter()
            .map(|file| ReplaceFile {
                path: file.path.clone(),
                version: file.version.clone(),
                starts: None,
            })
            .collect(),
    }
}

#[test]
fn the_shot_term_matches_on_several_lines_of_four_files() {
    let found = FakeDaemon::default()
        .search_files(TASK, query("MAX_FILE_BYTES"))
        .unwrap();
    assert!(found.file_count >= 4);
    assert!(found.files.iter().all(|file| !file.matches.is_empty()));
    assert!(found.files.iter().filter(|f| f.match_count >= 2).count() >= 3);
    assert_eq!(found.truncated, None);
}

#[test]
fn a_row_has_the_line_the_column_and_the_char_ranges() {
    let fake = FakeDaemon::default();
    let found = fake.search_files(TASK, query("MAX_FILE_BYTES")).unwrap();
    let cart = found
        .files
        .iter()
        .find(|f| f.path == "src/cart.ts")
        .unwrap();
    let text = fake
        .read_workspace_file(TASK, "src/cart.ts")
        .unwrap()
        .text
        .unwrap();
    for row in &cart.matches {
        let line = text.lines().nth(row.line as usize - 1).unwrap();
        assert_eq!(row.line_text, line);
        let (from, to) = row.ranges[0];
        let chars: Vec<char> = line.chars().collect();
        let hit: String = chars[from as usize..to as usize].iter().collect();
        assert_eq!(hit, "MAX_FILE_BYTES");
        assert_eq!(row.column, from + 1);
        assert_eq!(
            &text[row.start as usize..row.end as usize],
            "MAX_FILE_BYTES"
        );
    }
}

#[test]
fn two_matches_on_a_line_make_one_row() {
    let fake = FakeDaemon::default();
    let read = fake.read_workspace_file(TASK, "README.md").unwrap();
    fake.write_workspace_file(TASK, "README.md", "ab ab\nab\n".into(), read.version)
        .unwrap();
    let found = fake.search_files(TASK, query("ab")).unwrap();
    let file = found.files.iter().find(|f| f.path == "README.md").unwrap();
    assert_eq!(file.match_count, 3);
    assert_eq!(file.matches.len(), 2);
    assert_eq!(file.matches[0].ranges, [(0, 2), (3, 5)]);
    assert_eq!(file.matches[0].starts, [0, 3]);
    assert_eq!(file.matches[1].line, 2);
}

#[test]
fn the_mask_and_the_folder_narrow_the_files() {
    let fake = FakeDaemon::default();
    let mut only_ts = query("MAX_FILE_BYTES");
    only_ts.mask = "*.ts".to_owned();
    let found = fake.search_files(TASK, only_ts).unwrap();
    let paths: Vec<_> = found.files.into_iter().map(|f| f.path).collect();
    assert_eq!(paths, ["src/cart.ts", "src/format.ts"]);
    let mut in_github = query("MAX_FILE_BYTES");
    in_github.folder = ".github".to_owned();
    let found = fake.search_files(TASK, in_github).unwrap();
    assert_eq!(found.files.len(), 1);
    assert_eq!(found.files[0].path, ".github/workflows/ci.yml");
}

#[test]
fn a_bad_regex_is_a_400_and_a_folder_outside_is_a_409() {
    let fake = FakeDaemon::default();
    let mut bad = query("(");
    bad.regex = true;
    match fake.search_files(TASK, bad).unwrap_err() {
        ClientError::Status { status, .. } => assert_eq!(status, 400),
        other => panic!("not a status error: {other}"),
    }
    let mut outside = query("a");
    outside.folder = "../x".to_owned();
    assert!(fake.search_files(TASK, outside).is_err());
}

#[test]
fn more_than_a_thousand_lines_are_cut_and_marked() {
    let fake = FakeDaemon::default();
    let read = fake.read_workspace_file(TASK, "README.md").unwrap();
    fake.write_workspace_file(TASK, "README.md", "x\n".repeat(1200), read.version)
        .unwrap();
    let mut x = query("x");
    x.match_case = true;
    x.whole_word = true;
    x.mask = "README.md".to_owned();
    let found = fake.search_files(TASK, x).unwrap();
    assert_eq!(found.truncated, Some(Truncated::Matches));
    assert_eq!(found.files[0].matches.len(), 1000);
    assert_eq!(found.files[0].match_count, 1200);
}

#[test]
fn a_replace_changes_the_text_and_moves_the_version() {
    let fake = FakeDaemon::default();
    let found = fake.search_files(TASK, query("MAX_FILE_BYTES")).unwrap();
    let done = fake
        .replace_in_files(TASK, replace_all("MAX_FILE_BYTES", "LIMIT", &found))
        .unwrap();
    assert_eq!(done.files.len(), found.files.len());
    assert!(
        done.files
            .iter()
            .all(|f| f.skipped.is_none() && f.replaced > 0)
    );
    let after = fake.search_files(TASK, query("MAX_FILE_BYTES")).unwrap();
    assert_eq!(after.file_count, 0);
    let cart = fake.read_workspace_file(TASK, "src/cart.ts").unwrap();
    assert!(cart.text.unwrap().contains("const LIMIT = 1_000_000"));
    assert_eq!(cart.version, "v2-src/cart.ts");
}

#[test]
fn a_replace_can_take_single_matches_by_their_start() {
    let fake = FakeDaemon::default();
    let found = fake.search_files(TASK, query("MAX_FILE_BYTES")).unwrap();
    let cart = found
        .files
        .iter()
        .find(|f| f.path == "src/cart.ts")
        .unwrap();
    let mut request = replace_all("MAX_FILE_BYTES", "LIMIT", &found);
    request.files.retain(|f| f.path == "src/cart.ts");
    request.files[0].starts = Some(vec![cart.matches[0].start]);
    let done = fake.replace_in_files(TASK, request).unwrap();
    assert_eq!(done.files[0].replaced, 1);
    let left = fake.search_files(TASK, query("MAX_FILE_BYTES")).unwrap();
    let left_cart = left.files.iter().find(|f| f.path == "src/cart.ts").unwrap();
    assert_eq!(left_cart.match_count, cart.match_count - 1);
}

#[test]
fn a_changed_file_is_skipped_and_left_as_it_was() {
    let fake = FakeDaemon::default();
    let found = fake.search_files(TASK, query("MAX_FILE_BYTES")).unwrap();
    let read = fake.read_workspace_file(TASK, "src/cart.ts").unwrap();
    let text = format!("{}// edited\n", read.text.clone().unwrap());
    fake.write_workspace_file(TASK, "src/cart.ts", text.clone(), read.version)
        .unwrap();
    let done = fake
        .replace_in_files(TASK, replace_all("MAX_FILE_BYTES", "LIMIT", &found))
        .unwrap();
    let cart = done.files.iter().find(|f| f.path == "src/cart.ts").unwrap();
    assert_eq!((cart.replaced, cart.skipped), (0, Some(Skipped::Changed)));
    let now = fake.read_workspace_file(TASK, "src/cart.ts").unwrap();
    assert_eq!(now.text.unwrap(), text);
}

#[test]
fn a_binary_or_missing_file_is_unreadable() {
    let fake = FakeDaemon::default();
    let mut request = replace_all("a", "b", &SearchAnswer::default());
    for path in ["public/logo.png", "nope.txt", "../etc/passwd"] {
        request.files.push(ReplaceFile {
            path: path.to_owned(),
            version: "v1".to_owned(),
            starts: None,
        });
    }
    let done = fake.replace_in_files(TASK, request).unwrap();
    assert!(
        done.files
            .iter()
            .all(|f| f.skipped == Some(Skipped::Unreadable))
    );
}
