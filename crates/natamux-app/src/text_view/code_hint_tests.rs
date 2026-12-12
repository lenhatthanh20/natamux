use super::*;

fn range(start: usize, end: usize) -> Range<usize> {
    start..end
}

fn anchor() -> NameAnchor {
    NameAnchor {
        below: point(px(10.), px(40.)),
        above: point(px(10.), px(20.)),
    }
}

#[test]
fn the_hint_sits_above_the_name_unless_the_line_is_near_the_top() {
    assert_eq!(placement(px(200.)), Placement::Above);
    assert_eq!(placement(px(32.)), Placement::Above);
    assert_eq!(placement(px(31.)), Placement::Below);
    assert_eq!(placement(px(0.)), Placement::Below);
}

#[test]
fn a_new_word_starts_the_timer_and_the_same_word_does_not() {
    let mut hover = Hover::default();
    assert!(hover.retarget(Some(&range(4, 8))));
    assert!(!hover.retarget(Some(&range(4, 8))));
    assert!(hover.retarget(Some(&range(10, 14))));
}

#[test]
fn no_link_drops_the_word_and_starts_nothing() {
    let mut hover = Hover::default();
    hover.retarget(Some(&range(4, 8)));
    assert!(!hover.retarget(None));
    // The same word after Mod was released and held again is a new rest.
    assert!(hover.retarget(Some(&range(4, 8))));
}

#[test]
fn the_lookup_is_asked_once_per_word() {
    let mut hover = Hover::default();
    hover.retarget(Some(&range(4, 8)));
    assert!(hover.rested(&range(4, 8)));
    assert!(!hover.rested(&range(4, 8)));
}

#[test]
fn a_timer_of_an_old_word_asks_nothing() {
    let mut hover = Hover::default();
    hover.retarget(Some(&range(4, 8)));
    hover.retarget(Some(&range(10, 14)));
    assert!(!hover.rested(&range(4, 8)));
    assert!(hover.rested(&range(10, 14)));
}

#[test]
fn an_answer_shows_until_the_word_changes_or_the_hint_is_dropped() {
    let mut hover = Hover::default();
    hover.retarget(Some(&range(4, 8)));
    hover.rested(&range(4, 8));
    hover.show(&range(4, 8), Some("fn load()".into()), Some(anchor()));
    assert!(hover.is_shown());
    hover.retarget(Some(&range(10, 14)));
    assert!(!hover.is_shown());
    hover.show(&range(10, 14), Some("fn save()".into()), Some(anchor()));
    hover.drop_hint();
    assert!(!hover.is_shown());
    assert!(!hover.rested(&range(10, 14)));
}

#[test]
fn no_text_or_no_anchor_shows_nothing() {
    let mut hover = Hover::default();
    hover.show(&range(4, 8), None, Some(anchor()));
    assert!(!hover.is_shown());
    hover.show(&range(4, 8), Some("fn load()".into()), None);
    assert!(!hover.is_shown());
}
