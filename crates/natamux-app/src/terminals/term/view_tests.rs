use super::*;

#[test]
fn a_drag_far_outside_scrolls_at_most_three_lines() {
    assert_eq!(drag_lines(px(1.), px(16.9)), 1);
    assert_eq!(drag_lines(px(40.), px(16.9)), 3);
    assert_eq!(drag_lines(px(400.), px(16.9)), 3);
}

#[test]
fn a_path_is_quoted_as_the_shell_reads_it() {
    assert_eq!(quoted(Path::new("/tmp/a b.txt")), "'/tmp/a b.txt'");
    assert_eq!(quoted(Path::new("/tmp/it's.md")), "\"/tmp/it's.md\"");
    assert_eq!(quoted(Path::new("/tmp/plain")), "/tmp/plain");
}

#[test]
fn a_key_with_a_shown_caret_and_no_bell_asks_for_no_draw() {
    assert!(!key_needs_draw(false, false, false));
}

#[test]
fn a_key_in_the_blink_off_phase_draws() {
    assert!(key_needs_draw(true, false, false));
}

#[test]
fn a_key_with_a_bell_draws() {
    assert!(key_needs_draw(false, true, false));
}

#[test]
fn a_key_that_clears_a_selection_or_scrolls_draws() {
    assert!(key_needs_draw(false, false, true));
}
