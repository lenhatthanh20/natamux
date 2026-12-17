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

mod flow {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use gpui::{Entity, TestAppContext, VisualTestContext};

    use super::*;
    use crate::app::test_views;

    const TASK: &str = "T-0143";

    fn open_picker(
        cx: &mut TestAppContext,
    ) -> (
        Entity<FilePicker>,
        Entity<Dashboard>,
        &mut VisualTestContext,
    ) {
        let (_, dashboard, cx) = test_views::init_opener(cx);
        cx.update(|window, cx| open_file_picker(&dashboard, TASK, window, cx));
        cx.run_until_parked();
        let view = cx.update(|_, cx| DialogLayer::top_view(cx)).expect("open");
        let picker = view.downcast::<FilePicker>().expect("picker");
        (picker, dashboard, cx)
    }

    fn editor_file(dashboard: &Entity<Dashboard>, cx: &mut VisualTestContext) -> Option<String> {
        dashboard.read_with(cx, |dashboard, _| {
            dashboard.files.editor_file(TASK).map(str::to_owned)
        })
    }

    /// T-0469 B15: Enter while a ranking runs is kept; the first row of its rows opens.
    #[gpui::test]
    fn enter_during_a_ranking_opens_the_first_row_of_the_new_ranking(cx: &mut TestAppContext) {
        let (picker, dashboard, cx) = open_picker(cx);
        // A ranking that has started and not shown its rows yet.
        let ranking = picker.update(cx, |picker, _| picker.newest.start());
        picker.update_in(cx, |picker, window, cx| picker.submit_active(window, cx));
        cx.run_until_parked();
        assert_eq!(editor_file(&dashboard, cx), None);
        picker.update(cx, |picker, cx| {
            picker.show(ranking, vec![row(FileGroup::Results)], cx)
        });
        cx.run_until_parked();
        assert_eq!(editor_file(&dashboard, cx).as_deref(), Some("a.rs"));
    }

    /// T-0469 C6: the picker shares the kept list, and a deleted task loses it.
    #[gpui::test]
    fn the_picker_shares_the_kept_list_and_forget_drops_it(cx: &mut TestAppContext) {
        let (picker, dashboard, cx) = open_picker(cx);
        let kept = dashboard
            .read_with(cx, |dashboard, _| dashboard.files.file_list(TASK))
            .expect("kept");
        let held = picker.read_with(cx, |picker, _| match &picker.files {
            Listed::Ready(files) => Some(Arc::clone(files)),
            _ => None,
        });
        assert!(Arc::ptr_eq(&kept, &held.expect("ready")));
        dashboard.update(cx, |dashboard, cx| dashboard.forget(TASK, cx));
        let after = dashboard.read_with(cx, |dashboard, _| dashboard.files.file_list(TASK));
        assert!(after.is_none());
    }
}
