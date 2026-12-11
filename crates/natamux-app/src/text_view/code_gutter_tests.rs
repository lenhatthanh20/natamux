//! The gutter widths, the lines of the selection and the sticky rows (plan 6.4, S4.3c).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::*;
use crate::app::shots_text::sticky_file;
use crate::git::languages::lang_for;

#[test]
fn the_gutter_has_room_for_four_digits_and_grows_past_them() {
    let (ch, advance) = (px(8.), px(8.));
    // 4 digits, 2 ch left and 4 ch right.
    assert_eq!(gutter_widths(1, ch, advance), (px(80.), px(32.)));
    assert_eq!(gutter_widths(9999, ch, advance), (px(80.), px(32.)));
    assert_eq!(gutter_widths(10000, ch, advance), (px(88.), px(32.)));
    assert_eq!(gutter_widths(0, ch, advance), (px(80.), px(32.)));
}

#[test]
fn the_selected_lines_take_both_ends() {
    let text = "ab\ncd\nef\n";
    assert_eq!(selected_lines(text, 0..0), 0..1);
    assert_eq!(selected_lines(text, 1..4), 0..2);
    // A selection that ends at a line start still takes that line, as Zed's active rows do.
    assert_eq!(selected_lines(text, 0..3), 0..2);
    assert_eq!(selected_lines(text, 9..9), 3..4);
}

fn selected_lines(text: &str, range: Range<usize>) -> Range<usize> {
    let lines = LineIndex::new(text, 0);
    lines.row_of(range.start)..lines.row_of(range.end) + 1
}

fn line_bytes(text: &str, lines: &Range<usize>) -> Range<usize> {
    LineIndex::new(text, 0).line_bytes(text, lines)
}

fn item(range: Range<usize>, head: usize) -> OutlineItem {
    OutlineItem {
        depth: 0,
        text: String::new(),
        range,
        selection: head..head + 1,
        source: head..head + 1,
        body: None,
        names: Vec::new(),
    }
}

/// The line index of an offset: no wrap, so a row is a line.
fn line_of(text: &str) -> impl Fn(usize) -> usize + '_ {
    move |at| text[..at].matches('\n').count()
}

#[test]
fn a_sticky_row_is_pushed_up_as_its_item_ends() {
    let text: String = (0..10).map(|n| format!("line {n}\n")).collect();
    let start = |line: usize| line * 7;
    // An outer item over lines 0 to 8 and an inner one over lines 2 to 5.
    let items = vec![
        item(start(0)..start(8), 0),
        item(start(2)..start(5), start(2)),
    ];
    let rows = |top: f32| sticky_rows(&items, &text, top, line_of(&text));
    assert!(rows(0.).is_empty(), "the head is still in its place");
    let at_3 = rows(3.);
    assert_eq!(
        at_3,
        vec![
            Sticky {
                row: 0,
                line: 0,
                offset: 0.
            },
            Sticky {
                row: 2,
                line: 2,
                offset: 1.
            },
        ]
    );
    assert_eq!(rows(3.5)[1].offset, 0.5, "half a row up");
    assert_eq!(rows(5.).len(), 1, "the inner item ended");
    assert!(rows(8.).is_empty(), "the outer item ended");
}

#[test]
fn a_one_line_item_and_a_second_item_on_the_same_row_pin_nothing() {
    let text = "a b\nc\nd\ne\n";
    let items = vec![item(0..8, 0), item(0..6, 2), item(4..5, 4)];
    let rows = sticky_rows(&items, text, 1.5, line_of(text));
    assert_eq!(rows.len(), 1, "{rows:?}");
}

/// The `editor-sticky-end` state (S4.3a): the sticky file at top row 125.5. The function ends on
/// row 128, so its head is pushed up half a row under the class and the method.
#[test]
fn the_sticky_end_shot_pushes_the_function_up_half_a_row() {
    let text = sticky_file();
    let lang = lang_for("src/catalog_view.ts").expect("TypeScript");
    let mut parser = tree_sitter::Parser::new();
    parser.set_language(&(lang.grammar)()).unwrap();
    let tree = parser.parse(&text, None).unwrap();
    let items = outline(lang, &tree, &text);
    let rows_at = |top: f32| {
        let top_line = top as usize;
        let near = line_bytes(&text, &(top_line..top_line + STICKY_LINES));
        sticky_rows(&containing(&items, near), &text, top, line_of(&text))
    };
    let end = rows_at(125.5);
    let offsets: Vec<f32> = end.iter().map(|row| row.offset).collect();
    assert_eq!(offsets, vec![0., 1., 1.5], "{end:?}");
    let function = text.lines().nth(end[2].row).unwrap();
    assert!(function.contains("function line"), "{function}");
    let before: Vec<f32> = rows_at(100.).iter().map(|row| row.offset).collect();
    assert_eq!(before, vec![0., 1., 2.]);
}

#[test]
fn line_bytes_take_whole_lines_and_stop_at_the_end() {
    let text = "a\nbc\nd";
    assert_eq!(line_bytes(text, &(1..2)), 2..5);
    assert_eq!(line_bytes(text, &(0..0)), 0..0);
    assert_eq!(line_bytes(text, &(1..10)), 2..6);
    assert_eq!(line_bytes(text, &(5..6)), 6..6);
}

/// The editor tab's code view, 400 x 200 px.
struct Host {
    view: super::super::code_view::CodeView,
}

impl gpui::Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
        use gpui::{ParentElement as _, Styled as _};
        gpui::div()
            .w(px(400.))
            .h(px(200.))
            .child(self.view.text_box())
    }
}

/// The gutter of a scrolled view numbers the same lines a look at every line finds.
#[gpui::test]
fn the_gutter_numbers_only_the_lines_in_the_box(cx: &mut gpui::TestAppContext) {
    use gpui::AppContext as _;
    let text: String = (0..200).map(|n| format!("line {n}\n")).collect();
    let (host, _, cx) = crate::app::test_views::init_app(cx, move |_, window, cx| {
        let view = super::super::code_view::CodeView::editor("x.rs", &text, window, cx);
        cx.new(|_| Host { view })
    });
    cx.run_until_parked();
    let input = host.read_with(cx, |host, _| host.view.input().clone());
    input.update_in(cx, |input, _, cx| {
        input.scroll.y = px(1000.);
        cx.notify();
    });
    cx.run_until_parked();
    let (numbers, want) = input.update_in(cx, |input, window, cx| {
        let bounds = input.last_bounds.expect("the view was drawn");
        let laid = input.layout(window, cx);
        let origin = bounds.origin + point(laid.inset, px(0.)) - input.scroll;
        let mut paint = CodePaint::default();
        input.gutter_paint(&laid, bounds, origin, &mut paint);
        let gutter = paint.gutter.expect("the editor tab has a gutter");
        let numbers: Vec<usize> = gutter.numbers.iter().map(|(_, at, _)| *at).collect();
        let line_height = laid.line_height;
        let shown = |line: &Line| {
            let top = origin.y + line_height * line.first_row as f32;
            top + line_height >= bounds.top() && top <= bounds.bottom()
        };
        let want: Vec<usize> = (0..laid.lines.len())
            .filter(|index| shown(&laid.lines[*index]))
            .map(|index| index + 1)
            .collect();
        (numbers, want)
    });
    assert!(
        numbers.first().is_some_and(|first| *first > 40),
        "{numbers:?}"
    );
    assert_eq!(numbers, want);
}

/// B-E9: the gutter takes its line count from the kept line index, and still grows when an edit
/// adds the line with the fifth digit.
#[gpui::test]
fn the_gutter_counts_the_lines_from_the_kept_index(cx: &mut gpui::TestAppContext) {
    use gpui::AppContext as _;
    let text = vec!["x"; 9_999].join("\n");
    let (host, _, cx) = crate::app::test_views::init_app(cx, move |_, window, cx| {
        let view = super::super::code_view::CodeView::editor("x.rs", &text, window, cx);
        cx.new(|_| Host { view })
    });
    cx.run_until_parked();
    let input = host.read_with(cx, |host, _| host.view.input().clone());
    let four = input.update_in(cx, |input, window, cx| {
        assert_eq!(input.with_lines(|lines, _| lines.rows()), 9_999);
        input.layout(window, cx).key.gutter
    });
    input.update_in(cx, |input, _, cx| input.insert_at_caret("\n", cx));
    cx.run_until_parked();
    let five = input.update_in(cx, |input, window, cx| {
        let count = input.model.text().split('\n').count();
        assert_eq!(input.with_lines(|lines, _| lines.rows()), count);
        input.layout(window, cx).key.gutter
    });
    assert!(five > four, "{five:?} > {four:?}");
}
