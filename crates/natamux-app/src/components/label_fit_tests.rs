use super::*;

fn more(_: usize) -> f32 {
    24.0
}

#[test]
fn all_tags_show_when_they_fit() {
    let three = [40.0, 50.0, 30.0];
    assert_eq!(chips_that_fit(&three, more, 130.0, 5.0), (3, 0));
    assert_eq!(chips_that_fit(&[], more, 0.0, 5.0), (0, 0));
}

#[test]
fn the_rest_goes_into_more_in_stored_order() {
    let three = [40.0, 50.0, 30.0];
    // 40 + 5 + 50 + 5 + 24 = 124 fits; a third tag does not.
    assert_eq!(chips_that_fit(&three, more, 129.0, 5.0), (2, 1));
    // 40 + 5 + 24 = 69.
    assert_eq!(chips_that_fit(&three, more, 80.0, 5.0), (1, 2));
}

#[test]
fn only_more_shows_when_one_tag_and_more_do_not_fit() {
    assert_eq!(chips_that_fit(&[100.0, 20.0], more, 110.0, 5.0), (0, 2));
    assert_eq!(chips_that_fit(&[100.0], more, 10.0, 5.0), (0, 1));
}

#[test]
fn more_is_measured_for_the_count_it_hides() {
    let widths = [10.0; 14];
    // `+N` is narrow only for 9 or fewer hidden.
    let more = |hidden: usize| if hidden <= 9 { 20.0 } else { 100.0 };
    assert_eq!(chips_that_fit(&widths, more, 95.0, 5.0), (5, 9));
}

#[test]
fn a_tag_is_its_frame_and_text_up_to_the_max() {
    // Pads 5 + 6, icon 12, gap 4, border 2 (T-0475).
    assert_eq!(tag_width(20.0, 1.0, false), 49.0);
    assert_eq!(tag_width(200.0, 1.0, false), TAG_MAX_WIDTH);
    // The text width is measured in window px already; only the frame scales, not the border.
    assert_eq!(tag_width(20.0, 2.0, false), 76.0);
    assert_eq!(tag_width(200.0, 2.0, false), TAG_MAX_WIDTH * 2.0);
    // Blurred: the 18 px square, its border inside it.
    assert_eq!(tag_width(500.0, 1.0, true), 18.0);
    assert_eq!(tag_width(500.0, 2.0, true), 36.0);
    assert_eq!(more_width_of(10.0, 1.0), 24.0);
}
