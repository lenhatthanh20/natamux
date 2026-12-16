#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::*;
use crate::app::layout_mode::SIDEBAR_WIDTH;
use crate::app::view_state::SIDEBAR_MIN;
use crate::components::label_fit::{LINE_GAP, chips_that_fit, more_width_of, tag_width};

/// A plain 6 px per letter, near the 11 px tag font.
fn text(name: &str) -> f32 {
    name.chars().count() as f32 * 6.0
}

fn widths(names: &[&str]) -> Vec<f32> {
    names
        .iter()
        .map(|name| tag_width(text(name), 1.0, false))
        .collect()
}

fn more(hidden: usize) -> f32 {
    more_width_of(text(&format!("+{hidden}")), 1.0)
}

fn source_of<'a>(source: &'a str, name: &str) -> &'a str {
    let start = source
        .find(name)
        .unwrap_or_else(|| panic!("missing {name}"));
    source[start..]
        .split_once("\n    }\n")
        .map_or_else(|| panic!("missing end of {name}"), |(body, _)| body)
}

#[test]
fn only_a_task_with_labels_gets_line_3() {
    let mut task = Task::default();
    assert!(!has_label_line(&task));
    task.labels = vec!["bug".into()];
    assert!(has_label_line(&task));
}

#[test]
fn the_room_is_the_list_less_the_card_and_its_parents() {
    // 300 - (19 + 21) - 2.
    assert_eq!(label_space(300.0, 999.0, 0.0, 1.0), 258.0);
    assert_eq!(label_space(300.0, 999.0, GUIDE, 1.0), 246.0);
    assert_eq!(label_space(300.0, 999.0, 0.0, 2.0), 218.0);
    // A subtask card sits inside its open parent's card.
    assert_eq!(label_space(300.0, 999.0, CARD_SIDES, 1.0), 239.0);
}

#[test]
fn before_the_first_layout_the_sidebar_width_stands_in() {
    assert_eq!(label_space(0.0, 320.0, 0.0, 1.0), 258.0);
    assert_eq!(label_space(0.0, 10.0, 0.0, 1.0), 0.0);
}

#[test]
fn five_labels_show_one_line_with_more_at_320_and_at_the_narrowest_sidebar() {
    let five = widths(&["implement", "review", "performance", "ui", "docs"]);
    for sidebar in [SIDEBAR_WIDTH, SIDEBAR_MIN] {
        for outer in [0.0, GUIDE] {
            let room = label_space(0.0, sidebar, outer, 1.0);
            let (shown, hidden) = chips_that_fit(&five, more, room, LINE_GAP);
            assert!(shown >= 1, "{sidebar} px: no tag shows");
            assert!(hidden >= 1, "{sidebar} px: no +N");
            assert_eq!(shown + hidden, 5);
        }
    }
}

#[test]
fn the_closed_card_adds_line_3_after_the_meta_line() {
    let card = source_of(include_str!("task_card.rs"), "pub(super) fn closed_card(");
    assert!(card.contains("self.label_line(task, blurred, outer, cx)"));
    let meta = card.find(".child(meta)").unwrap();
    let labels = card.find(".children(labels)").unwrap();
    assert!(meta < labels);
}

#[test]
fn finished_rows_show_no_labels() {
    let row = source_of(include_str!("task_card.rs"), "fn finished_task_row(");
    assert!(!row.contains("label_line"));
    assert!(!row.contains("label_tag"));
    assert!(!row.contains("labels"));
}

#[test]
fn the_open_card_puts_every_label_in_the_wrapping_chip_row() {
    let chips = source_of(include_str!("task_card_open.rs"), "fn meta_chips(");
    assert!(chips.contains("label_tag(name, blurred, cx)"));
    assert!(!chips.contains("more_tag"));
    assert!(chips.contains(".flex_wrap()"));
}
