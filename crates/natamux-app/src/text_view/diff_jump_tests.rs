use super::file_byte;

// "ab\ncd\nef": the file's lines.
const LINES: [std::ops::Range<usize>; 3] = [0..2, 3..5, 6..8];

#[test]
fn a_column_of_a_shown_line_maps_to_the_same_column_of_its_file_row() {
    // Shown text "x\nab\ncd": line 2 starts at 2 and is row 1 of the file ("cd").
    assert_eq!(file_byte(true, 2, 1, 3, &LINES), Some(4));
    assert_eq!(file_byte(true, 2, 1, 2, &LINES), Some(3));
}

#[test]
fn a_column_past_the_line_end_is_clamped() {
    assert_eq!(file_byte(true, 0, 0, 9, &LINES), Some(2));
}

#[test]
fn a_deleted_line_has_no_place() {
    assert_eq!(file_byte(false, 0, 0, 1, &LINES), None);
}

#[test]
fn a_row_the_file_lacks_or_a_byte_before_the_line_has_no_place() {
    assert_eq!(file_byte(true, 0, 9, 1, &LINES), None);
    assert_eq!(file_byte(true, 5, 0, 1, &LINES), None);
}
