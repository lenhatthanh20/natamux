//! The popup's keys and its type to select, on the fake daemon's window: it only acts through
//! keystrokes, as a person does.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::cell::RefCell;

use gpui::{Entity, TestAppContext, VisualTestContext};

use super::*;
use crate::app::test_driver::{press, type_text};
use crate::app::test_views;

type Picks = Rc<RefCell<Vec<Place>>>;

fn usage(path: &str, row: u32, text: &str, current: bool) -> UsageRow {
    UsageRow {
        place: Place {
            path: path.into(),
            row,
            column: 4,
        },
        line_text: text.into(),
        range: (0, 4),
        current,
    }
}

fn rows(count: u32) -> Vec<UsageRow> {
    (0..count)
        .map(|row| usage(&format!("src/f{row}.php"), row, "save()", false))
        .collect()
}

fn page(rows: Vec<UsageRow>, next: Option<&str>) -> Page {
    Page {
        rows,
        next: next.map(str::to_owned),
        timed_out: false,
    }
}

fn open<'a>(
    cx: &'a mut TestAppContext,
    rows: Vec<UsageRow>,
    next: Option<&str>,
    fetch: Option<Fetch>,
) -> (Entity<UsagesPopup>, Picks, &'a mut VisualTestContext) {
    let (_, _, cx) = test_views::init_opener(cx);
    let picks = Picks::default();
    let kept = picks.clone();
    let shown = Shown {
        head: Head {
            bold: "Method save".into(),
            muted: "\u{2026}/Model".into(),
        },
        rows,
        next: next.map(str::to_owned),
        timed_out: false,
        loading: false,
    };
    let hooks = Hooks {
        on_pick: Rc::new(move |place, _, _| kept.borrow_mut().push(place)),
        on_error: Rc::new(|_, _| {}),
        fetch,
    };
    let popup = cx.update(|window, cx| open_usages(shown, hooks, None, window, cx));
    cx.run_until_parked();
    (popup, picks, cx)
}

fn selected(popup: &Entity<UsagesPopup>, cx: &mut VisualTestContext) -> usize {
    popup.read_with(cx, |popup, _| popup.selected)
}

fn is_open(cx: &mut VisualTestContext) -> bool {
    cx.update(|_, cx| PopupLayer::is_open(cx))
}

#[gpui::test]
fn the_arrow_keys_move_without_wrapping(cx: &mut TestAppContext) {
    let (popup, _, cx) = open(cx, rows(30), None, None);
    press(cx, "up");
    assert_eq!(selected(&popup, cx), 0);
    press(cx, "down down");
    assert_eq!(selected(&popup, cx), 2);
    press(cx, "pagedown");
    assert_eq!(selected(&popup, cx), 12);
    press(cx, "pageup");
    assert_eq!(selected(&popup, cx), 2);
    press(cx, "end");
    assert_eq!(selected(&popup, cx), 29);
    press(cx, "down");
    assert_eq!(selected(&popup, cx), 29);
    press(cx, "home");
    assert_eq!(selected(&popup, cx), 0);
}

#[gpui::test]
fn the_row_after_a_current_first_row_is_selected_at_the_start(cx: &mut TestAppContext) {
    let mut list = rows(3);
    list[0].current = true;
    let (popup, _, cx) = open(cx, list, None, None);
    assert_eq!(selected(&popup, cx), 1);
}

#[gpui::test]
fn enter_picks_the_selected_row_and_closes_the_popup(cx: &mut TestAppContext) {
    let (_, picks, cx) = open(cx, rows(3), None, None);
    press(cx, "down enter");
    cx.run_until_parked();
    let picked: Vec<_> = picks.borrow().iter().map(|p| p.path.clone()).collect();
    assert_eq!(picked, ["src/f1.php"]);
    assert!(!is_open(cx));
}

#[gpui::test]
fn escape_closes_the_popup_also_with_typed_text(cx: &mut TestAppContext) {
    let (popup, picks, cx) = open(cx, rows(3), None, None);
    type_text(cx, "f2");
    assert_eq!(popup.read_with(cx, |popup, _| popup.typed.clone()), "f2");
    press(cx, "escape");
    cx.run_until_parked();
    assert!(!is_open(cx));
    assert!(picks.borrow().is_empty());
}

#[gpui::test]
fn typing_selects_the_next_match_from_the_selected_row_and_hides_no_row(cx: &mut TestAppContext) {
    let mut list = rows(4);
    list[2].line_text = "return ctrl();".into();
    list[3].line_text = "Ctrl::run()".into();
    let (popup, _, cx) = open(cx, list, None, None);
    type_text(cx, "ctrl");
    assert_eq!(selected(&popup, cx), 2);
    assert_eq!(popup.read_with(cx, |popup, _| popup.items.len()), 4);
    press(cx, "down");
    type_text(cx, "x");
    // No match for "ctrlx": the selection stays.
    assert_eq!(selected(&popup, cx), 3);
    press(cx, "backspace");
    assert_eq!(popup.read_with(cx, |popup, _| popup.typed.clone()), "ctrl");
}

#[gpui::test]
fn enter_on_more_usages_adds_the_next_page_and_selects_its_first_row(cx: &mut TestAppContext) {
    let fetch: Fetch = Rc::new(|after| {
        assert_eq!(after, "src/f1.php");
        let more = vec![
            usage("src/g0.php", 0, "x()", false),
            usage("src/g1.php", 1, "y()", false),
        ];
        Box::pin(async move { Ok(page(more, None)) })
    });
    let (popup, _, cx) = open(cx, rows(2), Some("src/f1.php"), Some(fetch));
    press(cx, "end enter");
    cx.run_until_parked();
    assert_eq!(popup.read_with(cx, |popup, _| popup.items.len()), 4);
    assert_eq!(selected(&popup, cx), 2);
    assert!(popup.read_with(cx, |popup, _| popup.more.is_none() && !popup.loading));
    assert!(is_open(cx));
}

#[gpui::test]
fn the_more_row_and_the_time_out_row_follow_the_results(cx: &mut TestAppContext) {
    let (popup, _, cx) = open(cx, rows(2), Some("x"), None);
    let kinds = popup.read_with(cx, |popup, _| {
        popup
            .lines()
            .iter()
            .map(|line| match line {
                Line::Item(_) => "item",
                Line::More => "more",
                Line::Note(_) => "note",
            })
            .collect::<Vec<_>>()
    });
    assert_eq!(kinds, ["item", "item", "more"]);
    popup.update(cx, |popup, cx| {
        popup.fill(
            Page {
                rows: rows(1),
                next: None,
                timed_out: true,
            },
            cx,
        )
    });
    let notes = popup.read_with(cx, |popup, _| popup.lines().len());
    assert_eq!(notes, 2);
}

#[gpui::test]
fn a_slow_search_shows_one_searching_row_until_the_answer_fills_it(cx: &mut TestAppContext) {
    let (popup, _, cx) = open(cx, Vec::new(), None, None);
    popup.update(cx, |popup, _| popup.loading = true);
    let first = popup.read_with(cx, |popup, _| match popup.lines().first() {
        Some(Line::Note(text)) => *text,
        _ => "",
    });
    assert_eq!(first, SEARCHING);
    popup.update(cx, |popup, cx| popup.fill(page(rows(2), None), cx));
    let state = popup.read_with(cx, |popup, _| (popup.loading, popup.items.len()));
    assert_eq!(state, (false, 2));
}
