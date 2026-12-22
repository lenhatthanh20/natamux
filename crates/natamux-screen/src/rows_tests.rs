//! `Screen::last_rows`: the last rows as runs of one style, for a client that draws them itself
//! (the phone page, T-0485).

use crate::{Run, RunColor, RunStyle, Screen};

fn run(text: &str, style: RunStyle) -> Run {
    Run {
        text: text.into(),
        style,
        cols: text.chars().count(),
    }
}

fn plain(text: &str) -> Run {
    run(text, RunStyle::default())
}

fn wide(text: &str, cols: usize) -> Run {
    Run {
        cols,
        ..plain(text)
    }
}

fn fg(index: u8) -> RunStyle {
    RunStyle {
        fg: RunColor::Indexed(index),
        ..RunStyle::default()
    }
}

#[test]
fn a_row_is_split_where_the_style_changes() {
    let mut screen = Screen::new(40, 5);
    screen.write(b"\x1b[31merror\x1b[0m: no\r\n");
    screen.write(b"\x1b[1;2;3;4;7;9mx\x1b[0m\x1b[38;5;208;48;2;1;2;3my\x1b[0m\x1b[8mhid\x1b[0m!");
    let every = RunStyle {
        bold: true,
        dim: true,
        italic: true,
        underline: true,
        strike: true,
        inverse: true,
        ..RunStyle::default()
    };
    let colours = RunStyle {
        fg: RunColor::Indexed(208),
        bg: RunColor::Rgb(1, 2, 3),
        ..RunStyle::default()
    };
    assert_eq!(
        screen.last_rows(10),
        vec![
            vec![run("error", fg(1)), plain(": no")],
            // A hidden cell is a space.
            vec![run("x", every), run("y", colours), plain("   !")],
        ]
    );
}

#[test]
fn a_bright_colour_and_a_table_colour_under_16_are_the_same_run() {
    let mut screen = Screen::new(40, 5);
    screen.write(b"\x1b[91ma\x1b[38;5;9mb\x1b[0m");
    assert_eq!(screen.last_rows(1), vec![vec![run("ab", fg(9))]]);
}

#[test]
fn a_wrapped_line_is_one_row_per_grid_row() {
    let mut screen = Screen::new(10, 5);
    screen.write(b"\x1b[32mabcdefghijklmno\x1b[0m\r\nnext");
    assert_eq!(screen.last_lines(10), "abcdefghij\nklmno\nnext");
    assert_eq!(
        screen.last_rows(10),
        vec![
            vec![run("abcdefghij", fg(2))],
            vec![run("klmno", fg(2))],
            vec![plain("next")],
        ]
    );
    // The limit counts screen rows: the first row of the long line is cut off.
    assert_eq!(
        screen.last_rows(2),
        vec![vec![run("klmno", fg(2))], vec![plain("next")]]
    );
}

#[test]
fn wide_characters_take_one_place_in_the_text_and_two_columns() {
    let mut screen = Screen::new(10, 5);
    screen.write("中文 người\r\n".as_bytes());
    let alone = vec![wide("中", 2), wide("文", 2), plain(" người")];
    assert_eq!(screen.last_rows(5), vec![alone]);
    // A wide character that does not fit at the end of a row moves to the next one.
    let mut narrow = Screen::new(5, 5);
    narrow.write("abcd中x".as_bytes());
    assert_eq!(
        narrow.last_rows(5),
        vec![vec![plain("abcd")], vec![wide("中", 2), plain("x")]]
    );
}

/// Regression (M307): wide cells in one run drew at the font's width and moved the rest of the row.
#[test]
fn a_wide_cell_is_never_joined_with_its_neighbours() {
    let mut screen = Screen::new(10, 5);
    screen.write("│界界│".as_bytes());
    assert_eq!(
        screen.last_rows(5),
        vec![vec![plain("│"), wide("界", 2), wide("界", 2), plain("│")]]
    );
}

#[test]
fn a_zero_width_mark_takes_no_column() {
    let mut screen = Screen::new(10, 5);
    // A Vietnamese letter as e plus a combining accent, and an emoji with VS16.
    screen.write("e\u{301}\r\n\u{1f600}\u{fe0f}\r\nệ".as_bytes());
    assert_eq!(
        screen.last_rows(5),
        vec![
            vec![wide("e\u{301}", 1)],
            vec![wide("\u{1f600}\u{fe0f}", 2)],
            vec![plain("ệ")],
        ]
    );
}

#[test]
fn a_row_with_only_a_background_is_kept() {
    let mut screen = Screen::new(4, 5);
    screen.write(b"one\r\n\x1b[44m\x1b[K\r\n\x1b[K\x1b[0m");
    let blue = RunStyle {
        bg: RunColor::Indexed(4),
        ..RunStyle::default()
    };
    let (lines, cursor) = screen.last_rows_cursor(5);
    assert_eq!(
        lines,
        vec![
            vec![plain("one")],
            vec![run("    ", blue)],
            vec![run("    ", blue)],
        ]
    );
    assert_eq!(cursor, Some(2));
    // `last_lines` counts text only, as before.
    assert_eq!(screen.last_lines(5), "one");
}

#[test]
fn the_rows_reach_the_cold_history() {
    let output: String = (0..300)
        .map(|line| format!("\x1b[3{}mline\x1b[0m {line}\r\n", line % 8))
        .collect();
    let mut cold = Screen::with_hot_rows(16, 6, 20);
    for piece in output.as_bytes().chunks(50) {
        cold.write(piece);
    }
    let mut all = Screen::with_hot_rows(16, 6, usize::MAX);
    all.write(output.as_bytes());
    assert!(cold.cold_rows() > 0);
    for max in [3, 200] {
        let rows = cold.last_rows(max);
        assert_eq!(rows, all.last_rows(max));
        assert_eq!(rows.len(), max);
    }
    assert_eq!(
        cold.last_rows(1),
        vec![vec![run("line", fg(3)), plain(" 299")]]
    );
}

#[test]
fn an_empty_screen_has_no_rows() {
    assert!(Screen::new(10, 5).last_rows(3).is_empty());
    let mut screen = Screen::new(10, 5);
    screen.write(b"one\r\n\r\n\r\n");
    // The empty rows under the last output are left out, as in `last_lines`.
    assert_eq!(screen.last_rows(5), vec![vec![plain("one")]]);
}

fn texts(lines: &[Vec<Run>]) -> Vec<String> {
    lines
        .iter()
        .map(|line| line.iter().map(|run| run.text.as_str()).collect::<String>())
        .map(|text| text.trim_end().to_string())
        .collect()
}

#[test]
fn the_cursor_line_is_an_index_into_the_lines() {
    let mut screen = Screen::new(40, 5);
    screen.write(b"one\r\ntwo\r\n> ");
    let (lines, cursor) = screen.last_rows_cursor(10);
    assert_eq!(texts(&lines), ["one", "two", ">"]);
    assert_eq!(cursor, Some(2));
    assert!(screen.cursor_shown());
}

#[test]
fn the_cursor_index_is_the_grid_row() {
    let mut screen = Screen::new(10, 5);
    screen.write(b"abcdefghijklmno\r\nnext");
    assert_eq!(screen.last_rows_cursor(10).1, Some(2));
    screen.write(b"\x1b[2;3H");
    assert_eq!(screen.last_rows_cursor(10).1, Some(1));
}

#[test]
fn a_cursor_outside_the_rows_read_has_no_line() {
    let mut under = Screen::new(10, 5);
    under.write(b"one\r\n\r\n\r\n");
    assert_eq!(under.last_rows_cursor(10).1, None);
    let mut above = Screen::new(10, 5);
    let output: String = (0..30).map(|line| format!("line {line}\r\n")).collect();
    above.write(output.as_bytes());
    above.write(b"\x1b[1;1H");
    assert_eq!(above.last_rows_cursor(2).1, None);
    assert!(above.last_rows_cursor(10).1.is_some());
}

#[test]
fn a_hidden_cursor_is_not_shown() {
    let mut screen = Screen::new(10, 5);
    screen.write(b"\x1b[?25l");
    assert!(!screen.cursor_shown());
    screen.write(b"\x1b[?25h");
    assert!(screen.cursor_shown());
}

#[test]
fn the_cursor_line_of_the_cold_history_is_the_hot_one() {
    let output: String = (0..300)
        .map(|line| format!("\x1b[3{}mline\x1b[0m {line}\r\n", line % 8))
        .collect();
    let mut cold = Screen::with_hot_rows(16, 6, 20);
    for piece in output.as_bytes().chunks(50) {
        cold.write(piece);
    }
    let mut all = Screen::with_hot_rows(16, 6, usize::MAX);
    all.write(output.as_bytes());
    // The cursor goes up to the last row with text.
    cold.write(b"\x1b[A");
    all.write(b"\x1b[A");
    assert!(cold.cold_rows() > 0);
    for max in [3, 200] {
        let read = cold.last_rows_cursor(max);
        assert_eq!(read, all.last_rows_cursor(max));
        assert_eq!(read.1, Some(max - 1));
    }
    cold.write(b"\x1b[?25l");
    assert!(!cold.cursor_shown());
}

#[test]
fn the_alternate_screen_gives_its_bottom_rows() {
    let mut screen = Screen::new(20, 5);
    assert!(!screen.alt_screen());
    screen.write(b"shell\r\n\x1b[?1049h\x1b[Hone\r\ntwo\x1b[5;1Hfooter\x1b[2;1H");
    assert!(screen.alt_screen());
    // All screen rows, the empty ones too, so the footer stays last.
    let (lines, cursor) = screen.last_rows_cursor(10);
    assert_eq!(texts(&lines), ["one", "two", "", "", "footer"]);
    assert_eq!(cursor, Some(1));
    let (lines, cursor) = screen.last_rows_cursor(3);
    assert_eq!(texts(&lines), ["", "", "footer"]);
    assert_eq!(cursor, None);
    screen.write(b"\x1b[?1049l");
    assert!(!screen.alt_screen());
    assert_eq!(texts(&screen.last_rows(10)), ["shell"]);
}
