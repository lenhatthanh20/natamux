//! Which lines the tree measures again, what a dashboard change asks of it, and the tab stop
//! after a task opens.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::*;
use crate::app::dashboard_data::Generations;

#[test]
fn the_selection_and_the_widths_ask_nothing_of_the_tree() {
    let mut gens = Generations::default();
    let mut seen = Seen::default();
    seen.take(&gens);
    let mut asked = |gens: &Generations, switch: bool| {
        let news = tree_news(&seen.take(gens), switch);
        (news.build, news.draw, news.measure)
    };
    for part in [Part::Selection, Part::Widths, Part::Usage] {
        gens.bump(part);
        assert_eq!(asked(&gens, false), (false, false, false));
    }
    // The blur is view state: it changes the height of the cards.
    gens.bump(Part::View);
    assert_eq!(asked(&gens, false), (true, true, true));
    // A switch of the open task is the one View change that keeps the heights.
    gens.bump(Part::View);
    assert_eq!(asked(&gens, true), (true, true, false));
    gens.bump(Part::DiffStats);
    assert_eq!(asked(&gens, false), (false, true, false));
    gens.bump(Part::Events);
    assert_eq!(asked(&gens, false), (false, true, true));
}

#[test]
fn only_the_changed_lines_are_measured_again() {
    let header = |group| Line::GroupHeader { group };
    let lines = [header(0), header(1), header(2), header(3)];
    assert_eq!(changed_lines(&lines, &lines), LinesChange::Same);
    let moved = [header(0), header(5), header(6), header(3)];
    assert_eq!(changed_lines(&lines, &moved), LinesChange::Range(1..3));
    assert_eq!(changed_lines(&lines, &lines[..3]), LinesChange::Count);
    assert_eq!(changed_lines(&[], &lines), LinesChange::Count);
}

#[test]
fn an_opened_task_takes_the_tab_stop_unless_one_of_its_rows_has_it() {
    assert_eq!(stop_after_open(None, "T-0002"), "task:T-0002");
    let old = Some("task:T-0001".to_owned());
    assert_eq!(stop_after_open(old, "T-0002"), "task:T-0002");
    let row = Some("agent:T-0002:shell:1".to_owned());
    assert_eq!(stop_after_open(row, "T-0002"), "agent:T-0002:shell:1");
    let other_row = Some("agent:T-00021:shell:1".to_owned());
    assert_eq!(stop_after_open(other_row, "T-0002"), "task:T-0002");
}
