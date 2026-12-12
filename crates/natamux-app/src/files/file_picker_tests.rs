use super::*;

fn row(group: FileGroup) -> FileRow {
    FileRow {
        path: "a.rs".to_owned(),
        line: None,
        name_ranges: Vec::new(),
        folder_ranges: Vec::new(),
        group,
    }
}

#[test]
fn a_label_stands_where_the_group_changes() {
    let rows = [
        row(FileGroup::Recent),
        row(FileGroup::Recent),
        row(FileGroup::Results),
    ];
    assert_eq!(
        list_items(&rows, true),
        [
            Item::Label(FileGroup::Recent),
            Item::Row(0),
            Item::Row(1),
            Item::Label(FileGroup::Results),
            Item::Row(2),
            Item::Truncated,
        ]
    );
    assert!(list_items(&[], false).is_empty());
}

#[test]
fn twelve_rows_show_before_the_list_scrolls() {
    let rows: Vec<FileRow> = (0..20).map(|_| row(FileGroup::Results)).collect();
    let height = shown_height(&list_items(&rows, true));
    assert_eq!(height, LABEL_H + 12. * ROW_H);
}

/// T-0442: a head after the first one has a gap above it; the first head has none.
#[test]
fn a_second_head_adds_its_gap() {
    let rows = [
        row(FileGroup::Recent),
        row(FileGroup::Results),
        row(FileGroup::Results),
    ];
    let height = shown_height(&list_items(&rows, false));
    assert_eq!(height, 2. * LABEL_H + LABEL_GAP + 3. * ROW_H);
}

/// T-0438 B-E8: rows of an older ranking that end late are not shown.
#[test]
fn a_late_ranking_never_replaces_a_newer_one() {
    let mut newest = Newest::default();
    let first = newest.start();
    let second = newest.start();
    assert!(!newest.is_newest(first));
    assert!(newest.is_newest(second));
}

/// T-0438 B-E8: the prefilter leaves the ranking as it was, on a list long enough to rank off
/// the UI thread.
#[test]
fn a_long_list_ranks_as_before() {
    let files: Vec<String> = (0..3 * RANK_AT_ONCE)
        .map(|n| format!("src/part{}/file_{n}.rs", n % 7))
        .collect();
    let rows = file_rows(&files, &[], "part3/file_1");
    assert!(rows.iter().all(|row| row.path.starts_with("src/part3/")));
    assert_eq!(rows.len(), super::super::file_picker_rules::MAX_ROWS);
    assert!(file_rows(&files, &[], "zzz").is_empty());
}
