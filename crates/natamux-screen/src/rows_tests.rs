//! `Screen::last_rows`: the last rows as runs of one style, for a client that draws them itself
//! (the phone page, T-0485).

use crate::{Run, RunColor, RunStyle, Screen};

fn run(text: &str, style: RunStyle) -> Run {
    Run {
        text: text.into(),
        style,
    }
}

fn plain(text: &str) -> Run {
    run(text, RunStyle::default())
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
fn a_wrapped_row_is_one_line_with_the_next() {
    let mut screen = Screen::new(10, 5);
    screen.write(b"\x1b[32mabcdefghijklmno\x1b[0m\r\nnext");
    assert_eq!(screen.last_lines(10), "abcdefghij\nklmno\nnext");
    assert_eq!(
        screen.last_rows(10),
        vec![vec![run("abcdefghijklmno", fg(2))], vec![plain("next")]]
    );
    // The limit counts screen rows: the first row of the long line is cut off.
    assert_eq!(
        screen.last_rows(2),
        vec![vec![run("klmno", fg(2))], vec![plain("next")]]
    );
}

#[test]
fn wide_characters_take_one_place_in_the_text() {
    let mut screen = Screen::new(10, 5);
    screen.write("中文 người\r\n".as_bytes());
    assert_eq!(screen.last_rows(5), vec![vec![plain("中文 người")]]);
    // A wide character that does not fit at the end of a row moves to the next one.
    let mut narrow = Screen::new(5, 5);
    narrow.write("abcd中x".as_bytes());
    assert_eq!(narrow.last_rows(5), vec![vec![plain("abcd中x")]]);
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
