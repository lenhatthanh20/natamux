#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::*;

fn place(path: &str, row: u32) -> Place {
    Place {
        path: path.into(),
        row,
        column: 0,
    }
}

fn usage(path: &str, row: u32, text: &str, current: bool) -> Item {
    Item::Usage(UsageRow {
        place: place(path, row),
        line_text: text.into(),
        range: (0, 1),
        current,
    })
}

#[test]
fn a_short_path_keeps_the_first_folder_and_the_file() {
    assert_eq!(short_path("Order.php"), "Order.php");
    assert_eq!(short_path("src/Order.php"), "src/Order.php");
    assert_eq!(short_path("src/Model/Order.php"), "src/\u{2026}/Order.php");
    assert_eq!(short_path("a/b/c/d/Order.php"), "a/\u{2026}/Order.php");
}

#[test]
fn the_folder_text_is_the_last_folder_or_nothing() {
    assert_eq!(folder_text("src/Model/Order.php"), "\u{2026}/Model");
    assert_eq!(folder_text("src/Order.php"), "\u{2026}/src");
    assert_eq!(folder_text("Order.php"), "");
}

#[test]
fn the_status_counts_usages_and_adds_a_plus_while_more_may_come() {
    assert_eq!(status_text(1, false), "1 usage");
    assert_eq!(status_text(12, false), "12 usages");
    assert_eq!(status_text(112, true), "112+ usages");
    assert_eq!(status_text(0, false), "0 usages");
}

#[test]
fn the_kind_label_names_the_kind_and_a_parameter() {
    let kinds = [
        "class", "function", "method", "const", "property", "variable", "x",
    ];
    let labels: Vec<_> = kinds.iter().map(|kind| kind_label(kind, false)).collect();
    assert_eq!(
        labels,
        [
            "Class", "Function", "Method", "Constant", "Property", "Variable", "Symbol"
        ]
    );
    assert_eq!(kind_label("variable", true), "Parameter");
}

#[test]
fn the_header_name_has_the_class_before_a_member() {
    assert_eq!(
        header_name("method", "save", Some("App\\Order")),
        "\\App\\Order.save"
    );
    assert_eq!(
        header_name("class", "Order", Some("App\\Order")),
        "\\App\\Order"
    );
    assert_eq!(header_name("method", "save", None), "save");
    assert_eq!(header_name("variable", "$total", None), "$total");
    assert_eq!(header_name("method", "load", Some("Loader")), "Loader.load");
}

#[test]
fn the_first_row_is_selected_or_the_one_after_a_current_first_row() {
    let plain = [usage("a", 1, "x", false), usage("b", 2, "x", true)];
    assert_eq!(first_selected(&plain), 0);
    let current_first = [usage("a", 1, "x", true), usage("b", 2, "x", false)];
    assert_eq!(first_selected(&current_first), 1);
    // A popup with only the Current row keeps it.
    assert_eq!(first_selected(&current_first[..1]), 0);
    assert_eq!(first_selected(&[]), 0);
}

#[test]
fn typed_text_is_marked_in_any_case() {
    assert_eq!(marks("Ctrl and CTRL", "ctrl"), [0..4, 9..13]);
    assert_eq!(marks("abc", ""), Vec::<Range<usize>>::new());
    assert_eq!(marks("abc", "x"), Vec::<Range<usize>>::new());
    // Byte ranges, also after a wide char.
    assert_eq!(marks("\u{e9}a\u{e9}", "\u{c9}"), [0..2, 3..5]);
}

#[test]
fn type_to_select_takes_the_next_match_from_the_selected_row_then_wraps() {
    let items = [
        usage("a.php", 1, "ctrl one", false),
        usage("b.php", 2, "plain", false),
        usage("c.php", 3, "other", false),
        usage("d.php", 4, "Ctrl four", false),
    ];
    let fields: Vec<_> = items.iter().map(Item::fields).collect();
    let hit = |row: usize| text_matches(&fields[row], "ctrl");
    assert_eq!(select_by_text(4, 1, hit), Some(3));
    assert_eq!(select_by_text(4, 3, hit), Some(3));
    // From a row after the last match, the search starts again at the top.
    let late = |row: usize| row == 0;
    assert_eq!(select_by_text(4, 2, late), Some(0));
    assert_eq!(select_by_text(4, 0, |_| false), None);
}

#[test]
fn type_to_select_looks_at_the_path_the_line_number_and_the_line() {
    let row = usage("src/Model/Order.php", 11, "return $total;", false);
    let fields = row.fields();
    assert!(text_matches(&fields, "ORDER"));
    assert!(text_matches(&fields, "12"));
    assert!(text_matches(&fields, "TOTAL"));
    assert!(!text_matches(&fields, "nothing"));
}

#[test]
fn a_declaration_is_found_by_text_container_and_path() {
    let row = Item::Declaration(DeclRow {
        place: place("src/legacy/cart.ts", 3),
        name: "total".into(),
        kind: "function".into(),
        text: "function total".into(),
        container: Some("LegacyCart".into()),
    });
    let fields = row.fields();
    assert!(text_matches(&fields, "total"));
    assert!(text_matches(&fields, "legacycart"));
    assert!(text_matches(&fields, "legacy/"));
}

#[test]
fn the_name_is_cut_by_chars() {
    assert_eq!(byte_range("a\u{e9}bc", (1, 3)), 1..4);
    assert_eq!(byte_range("abc", (1, 99)), 1..3);
    assert_eq!(byte_range("abc", (2, 1)), 2..2);
}

#[test]
fn a_long_path_is_cut_in_the_middle() {
    assert_eq!(middle_cut("short", 10), "short");
    let cut = middle_cut("abcdefghij", 5);
    assert_eq!(cut, "ab\u{2026}ij");
    assert_eq!(cut.chars().count(), 5);
}

#[test]
fn the_path_column_and_the_popup_have_limits() {
    assert_eq!(path_column_px(10), 70.);
    assert_eq!(path_column_px(500), 280.);
    assert_eq!(popup_width(0, 0.), 420.);
    assert_eq!(popup_width(10_000, 280.), 1100.);
    let mid = popup_width(60, 150.);
    assert!(mid > 420. && mid < 1100., "{mid}");
}

#[test]
fn a_line_is_cut_where_the_name_or_a_mark_starts_and_ends() {
    let text = "return Order::save();";
    let name = byte_range(text, (14, 18));
    let marked = marks(text, "der");
    let cut = pieces(text, Some(name), &marked);
    let flags: Vec<_> = cut
        .iter()
        .map(|piece| (&text[piece.range.clone()], piece.bold, piece.marked))
        .collect();
    assert_eq!(
        flags,
        [
            ("return Or", false, false),
            ("der", false, true),
            ("::", false, false),
            ("save", true, false),
            ("();", false, false),
        ]
    );
}

#[test]
fn a_mark_inside_the_name_is_bold_and_marked() {
    let cut = pieces("save", Some(0..4), std::slice::from_ref(&(1..3)));
    let flags: Vec<_> = cut
        .iter()
        .map(|piece| (piece.range.clone(), piece.bold, piece.marked))
        .collect();
    assert_eq!(
        flags,
        [(0..1, true, false), (1..3, true, true), (3..4, true, false)]
    );
}

#[test]
fn a_page_flags_the_current_row_and_reads_the_time_out() {
    use natamux_proto::workspaces::symbols::Usage;
    let usage = |path: &str, row: u32| Usage {
        path: path.into(),
        row,
        column: 4,
        line_text: "save()".into(),
        range: (0, 4),
    };
    let list = UsageList {
        usages: vec![usage("a.php", 1), usage("b.php", 2)],
        next: Some("b.php".into()),
        truncated: Some("time".into()),
    };
    let here = Place {
        path: "b.php".into(),
        row: 2,
        column: 4,
    };
    let page = page_of(list, Some(&here));
    let current: Vec<_> = page.rows.iter().map(|row| row.current).collect();
    assert_eq!(current, [false, true]);
    assert_eq!(page.next.as_deref(), Some("b.php"));
    assert!(page.timed_out);
    let plain = page_of(UsageList::default(), None);
    assert!(plain.rows.is_empty() && !plain.timed_out && plain.next.is_none());
}

#[test]
fn a_hit_becomes_a_declaration_row_with_its_place() {
    let hit = SymbolHit {
        path: "src/cart.ts".into(),
        row: 2,
        column: 13,
        text: "export const total".into(),
        kind: "const".into(),
        container: Some("Cart".into()),
        exact: false,
        line: None,
    };
    let row = decl_row("total", hit);
    let at = Place {
        path: "src/cart.ts".into(),
        row: 2,
        column: 13,
    };
    assert_eq!(row.place, at);
    assert_eq!(row.name, "total");
    assert_eq!(row.kind, "const");
    assert_eq!(row.container.as_deref(), Some("Cart"));
}
