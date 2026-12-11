use crate::Screen;

/// A snapshot replayed into a fresh screen of the same size gives the same snapshot.
fn round_trip(cols: u16, rows: u16, output: &[u8]) -> (Vec<u8>, Screen) {
    let mut screen = Screen::new(cols, rows);
    screen.write(output);
    let first = screen.snapshot();
    let mut copy = Screen::new(cols, rows);
    copy.write(&first);
    let second = copy.snapshot();
    assert_eq!(
        String::from_utf8_lossy(&second),
        String::from_utf8_lossy(&first)
    );
    (first, copy)
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn keeps_colours_attributes_and_wide_text() {
    let output = "\x1b[1;31mred\x1b[0m \x1b[38;5;1mindex\x1b[0m \x1b[48;2;1;2;3mrgb\x1b[0m\r\n\
        \x1b[3;4;9mstyle\x1b[0m người 中文 😀\r\n\x1b[7;2mdim\x1b[0m";
    let (snapshot, copy) = round_trip(40, 5, output.as_bytes());
    let snapshot = text(&snapshot);
    assert!(snapshot.contains("\x1b[0;1;31mred"), "{snapshot:?}");
    assert!(snapshot.contains("\x1b[0;38;5;1mindex"), "{snapshot:?}");
    assert!(snapshot.contains("\x1b[0;48;2;1;2;3mrgb"), "{snapshot:?}");
    assert!(copy.last_lines(5).contains("người 中文 😀"));
}

#[test]
fn writes_bright_colours_and_the_underline_colour() {
    let (snapshot, _) = round_trip(20, 4, b"\x1b[92;4;58;5;3mlink\x1b[0m");
    let snapshot = text(&snapshot);
    assert!(snapshot.contains("\x1b[0;4;92;58;5;3mlink"), "{snapshot:?}");
}

#[test]
fn joins_wrapped_lines_and_keeps_the_history() {
    let mut output = String::new();
    for line in 0..30 {
        output.push_str(&format!("line {line}\r\n"));
    }
    output.push_str(&"x".repeat(25));
    let (snapshot, copy) = round_trip(10, 4, output.as_bytes());
    assert!(text(&snapshot).contains("xxxxxxxxxxxxxxxxxxxxxxxxx"));
    assert!(copy.last_lines(40).starts_with("line 0\nline 1\n"));
    assert!(copy.last_lines(1).ends_with("xxxxx"));
}

#[test]
fn a_wrapped_line_whose_rest_is_empty_still_wraps() {
    let (_, copy) = round_trip(5, 3, b"abcde");
    assert_eq!(copy.last_lines(3), "abcde");
}

#[test]
fn keeps_the_alternate_screen_above_the_normal_one() {
    let (snapshot, mut copy) = round_trip(20, 4, b"shell$ \x1b[?1049h\x1b[Hvim screen");
    assert!(text(&snapshot).contains("shell$"));
    assert!(text(&snapshot).contains("\x1b[?1049h\x1b[H"));
    assert_eq!(copy.last_lines(4), "vim screen");
    copy.write(b"\x1b[?1049l");
    assert_eq!(copy.last_lines(4), "shell$");
}

#[test]
fn writes_the_cursor_and_the_modes() {
    let output = b"ab\x1b[2;5H\x1b[?1h\x1b=\x1b[?2004h\x1b[?1002h\x1b[?1006h\x1b[?1004h\x1b[?25l";
    // Not a round trip: alacritty does not read `?66h`, the keypad mode as xterm.js writes it.
    let mut screen = Screen::new(20, 4);
    screen.write(output);
    let snapshot = text(&screen.snapshot());
    for part in [
        "\x1b[2;5H",
        "\x1b[?1h",
        "\x1b[?66h",
        "\x1b[?2004h",
        "\x1b[?1002h",
        "\x1b[?1006h",
        "\x1b[?1004h",
        "\x1b[?25l",
    ] {
        assert!(snapshot.contains(part), "{part:?} in {snapshot:?}");
    }
    let (plain, _) = round_trip(20, 4, b"ab");
    assert!(!text(&plain).contains("?25l"));
}

#[test]
fn an_empty_screen_is_an_empty_snapshot_and_rows_end_at_the_cursor() {
    assert!(Screen::new(20, 4).snapshot().is_empty());
    let (snapshot, _) = round_trip(20, 4, b"ab\r\n\r\n");
    assert_eq!(text(&snapshot), "ab\r\n\r\n");
    let (snapshot, _) = round_trip(20, 4, b"ab\x1b[1;2H");
    assert_eq!(text(&snapshot), "ab\x1b[1;2H");
}

#[test]
fn restores_the_pen_a_program_set_last() {
    let (snapshot, _) = round_trip(20, 4, b"\x1b[32mgreen");
    assert!(text(&snapshot).ends_with("\x1b[0;32m"));
}

fn numbered(count: usize) -> String {
    (0..count).map(|line| format!("line {line}\r\n")).collect()
}

#[test]
fn a_cap_keeps_the_last_history_rows_and_the_screen() {
    let mut screen = Screen::new(10, 4);
    screen.write(numbered(30).as_bytes());
    // 27 history rows (0..=26), then 27, 28, 29 and the cursor row on the screen.
    let tail = text(&screen.snapshot_tail(5));
    assert!(tail.starts_with("line 22\r\nline 23\r\n"), "{tail:?}");
    assert!(!tail.contains("line 21"), "{tail:?}");
    let mut copy = Screen::new(10, 4);
    copy.write(tail.as_bytes());
    let shown = copy.last_lines(usize::MAX);
    assert_eq!(shown.lines().count(), 8, "{shown:?}");
    assert!(shown.ends_with("line 29"), "{shown:?}");
}

#[test]
fn a_cap_larger_than_the_history_or_no_cap_gives_the_same_snapshot() {
    let mut screen = Screen::new(10, 4);
    screen.write(numbered(30).as_bytes());
    let full = screen.snapshot();
    assert_eq!(screen.snapshot_tail(27), full);
    assert_eq!(screen.snapshot_tail(usize::MAX), full);
}

#[test]
fn a_cut_inside_a_wrapped_line_starts_at_its_tail() {
    let mut screen = Screen::new(10, 4);
    let output = format!("{}\r\n{}", "y".repeat(25), numbered(5));
    screen.write(output.as_bytes());
    // History: the 3 rows of the wrapped line, line 0, line 1. The cap starts at its 2nd row.
    let tail = text(&screen.snapshot_tail(4));
    assert!(
        tail.starts_with("yyyyyyyyyyyyyyy\r\nline 0\r\nline 1\r\n"),
        "{tail:?}"
    );
}

#[test]
fn a_cap_keeps_the_alternate_screen_and_the_modes() {
    let mut screen = Screen::new(20, 4);
    screen.write(numbered(12).as_bytes());
    screen.write(b"\x1b[?1049h\x1b[Hvim screen\x1b[?2004h");
    let tail = text(&screen.snapshot_tail(2));
    assert!(tail.contains("\x1b[?1049h\x1b[H"), "{tail:?}");
    assert!(tail.contains("vim screen"), "{tail:?}");
    assert!(tail.contains("\x1b[?2004h"), "{tail:?}");
    assert!(!tail.contains("line 0\r\n"), "{tail:?}");
    assert!(tail.contains("line 11"), "{tail:?}");
}
