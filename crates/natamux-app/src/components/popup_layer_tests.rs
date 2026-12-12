use super::*;

#[test]
fn the_popup_opens_under_the_line_when_there_is_room() {
    assert_eq!(side_for(100., 720.), Side::Below);
    // Exactly the room for the header and four rows.
    assert_eq!(side_for(720. - MIN_ROOM - GAP, 720.), Side::Below);
}

#[test]
fn the_popup_opens_above_the_line_near_the_bottom() {
    assert_eq!(side_for(700., 720.), Side::Above);
    assert_eq!(side_for(720. - MIN_ROOM - GAP + 1., 720.), Side::Above);
}
