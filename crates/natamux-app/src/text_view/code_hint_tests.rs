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
    assert!(hover.retarget(Some(&range(4, 8)), true));
    assert!(!hover.retarget(Some(&range(4, 8)), true));
    assert!(hover.retarget(Some(&range(10, 14)), true));
}

#[test]
fn no_link_drops_the_word_and_starts_nothing() {
    let mut hover = Hover::default();
    hover.retarget(Some(&range(4, 8)), true);
    assert!(!hover.retarget(None, true));
    // The same word after Mod was released and held again is a new rest.
    assert!(hover.retarget(Some(&range(4, 8)), true));
}

#[test]
fn the_lookup_is_asked_once_per_word() {
    let mut hover = Hover::default();
    hover.retarget(Some(&range(4, 8)), true);
    assert!(hover.rested(&range(4, 8)));
    assert!(!hover.rested(&range(4, 8)));
}

#[test]
fn a_timer_of_an_old_word_asks_nothing() {
    let mut hover = Hover::default();
    hover.retarget(Some(&range(4, 8)), true);
    hover.retarget(Some(&range(10, 14)), true);
    assert!(!hover.rested(&range(4, 8)));
    assert!(hover.rested(&range(10, 14)));
}

#[test]
fn an_answer_shows_until_the_word_changes_or_the_hint_is_dropped() {
    let mut hover = Hover::default();
    hover.retarget(Some(&range(4, 8)), true);
    hover.rested(&range(4, 8));
    hover.show(&range(4, 8), Some("fn load()".into()), Some(anchor()));
    assert!(hover.is_shown());
    hover.retarget(Some(&range(10, 14)), true);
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

#[test]
fn a_word_answered_in_this_hold_is_not_asked_again() {
    let mut hover = Hover::default();
    hover.retarget(Some(&range(4, 8)), true);
    assert!(hover.rested(&range(4, 8)));
    hover.show(&range(4, 8), Some("fn load()".into()), Some(anchor()));
    // Leave the word, Mod still held, and come back.
    assert!(!hover.retarget(None, true));
    assert!(!hover.is_shown());
    assert!(!hover.retarget(Some(&range(4, 8)), true), "no new timer");
    assert!(hover.is_shown(), "the kept answer shows again");
    assert!(!hover.rested(&range(4, 8)), "no new lookup");
    // Another word still asks.
    assert!(hover.retarget(Some(&range(10, 14)), true));
}

#[test]
fn releasing_mod_or_an_edit_drops_the_kept_answers() {
    let mut hover = Hover::default();
    hover.retarget(Some(&range(4, 8)), true);
    hover.show(&range(4, 8), Some("fn load()".into()), Some(anchor()));
    hover.retarget(None, false);
    assert!(hover.retarget(Some(&range(4, 8)), true));
    assert!(!hover.is_shown());
    hover.show(&range(4, 8), Some("fn load()".into()), Some(anchor()));
    hover.retarget(None, true);
    hover.drop_hint();
    assert!(hover.retarget(Some(&range(4, 8)), true));
    assert!(!hover.is_shown());
}
