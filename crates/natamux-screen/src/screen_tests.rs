use super::*;

#[test]
fn the_history_budget_covers_a_cell() {
    let cell = std::mem::size_of::<alacritty_terminal::term::cell::Cell>();
    assert!(
        cell <= natamux_proto::terminals::history::BYTES_PER_CELL,
        "{cell}"
    );
}

#[test]
fn follows_synchronized_frames_across_reads() {
    let mut screen = Screen::new(20, 4);
    screen.write(b"a\x1b[?20");
    assert!(!screen.in_sync_frame());
    screen.write(b"26hdraw");
    assert!(screen.in_sync_frame());
    screen.write(b"\x1b[?2026lb");
    assert!(!screen.in_sync_frame());
    // Output in a frame is on the screen at once, as in xterm.js.
    screen.write(b"\x1b[?2026hc");
    assert!(screen.last_lines(5).ends_with("drawbc"));
}

#[test]
fn a_soft_reset_shows_the_cursor_again() {
    let mut screen = Screen::new(20, 4);
    screen.write(b"\x1b[?25l\x1b[4h$ ");
    assert!(String::from_utf8_lossy(&screen.snapshot()).contains("?25l"));
    screen.write(b"\x1b[!p$ ");
    let snapshot = String::from_utf8_lossy(&screen.snapshot()).into_owned();
    assert!(
        !snapshot.contains("?25l") && !snapshot.contains("\x1b[4h"),
        "{snapshot:?}"
    );
    screen.write(b"\x1b[!p\x1b[?25l");
    assert!(String::from_utf8_lossy(&screen.snapshot()).contains("?25l"));
}

#[test]
fn gives_the_last_lines_without_the_empty_rows_under_them() {
    let mut screen = Screen::new(10, 5);
    screen.write("1\r\n2\r\n3 người  \r\n".as_bytes());
    assert_eq!(screen.last_lines(10), "1\n2\n3 người");
    assert_eq!(screen.last_lines(2), "2\n3 người");
    for line in 0..20 {
        screen.write(format!("L{line}\r\n").as_bytes());
    }
    assert_eq!(screen.last_lines(2), "L18\nL19");
    assert_eq!(Screen::new(10, 5).last_lines(3), "");
}

#[test]
fn a_resize_changes_the_size_and_keeps_the_text() {
    let mut screen = Screen::new(10, 5);
    screen.write(b"hello");
    screen.resize(30, 8);
    assert_eq!(screen.size(), (30, 8));
    assert_eq!(screen.last_lines(1), "hello");
}
