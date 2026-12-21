//! A screen with cold rows against the same output fed to a screen that keeps all of its history
//! as cells. Scroll, find and re-attach all read the snapshot, so it must give the same text and
//! colours (T-0438 C-T1).

use crate::Screen;
use crate::repaint_tests::{printed, repaint};

/// Few hot rows, so a short output has cold rows.
const HOT: usize = 20;

struct Pair {
    cold: Screen,
    all: Screen,
    size: (u16, u16),
}

impl Pair {
    fn new(cols: u16, rows: u16) -> Pair {
        Pair {
            cold: Screen::with_hot_rows(cols, rows, HOT),
            all: Screen::with_hot_rows(cols, rows, usize::MAX),
            size: (cols, rows),
        }
    }

    /// The cold screen gets the output in writes of `chunk` bytes, cut anywhere.
    fn write(&mut self, output: &[u8], chunk: usize) {
        for piece in output.chunks(chunk) {
            self.cold.write(piece);
        }
        self.all.write(output);
    }

    fn resize(&mut self, cols: u16, rows: u16) {
        self.cold.resize(cols, rows);
        self.all.resize(cols, rows);
        self.size = (cols, rows);
    }

    fn same_bytes(&mut self) {
        assert_eq!(text(&self.cold.snapshot()), text(&self.all.snapshot()));
    }

    /// What a terminal of the same size shows after it replays each snapshot. A width change
    /// wraps the cold rows apart from the hot ones, so the bytes may differ there.
    fn same_screen(&mut self, max_history: Option<usize>) {
        let (cols, rows) = self.size;
        let shown = |screen: &mut Screen| {
            let bytes = match max_history {
                Some(max) => screen.snapshot_tail(max),
                None => screen.snapshot(),
            };
            let mut copy = Screen::with_hot_rows(cols, rows, usize::MAX);
            copy.write(&bytes);
            text(&copy.snapshot())
        };
        assert_eq!(shown(&mut self.cold), shown(&mut self.all));
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn numbered(from: usize, count: usize) -> String {
    (from..from + count)
        .map(|line| format!("line {line}\r\n"))
        .collect()
}

/// Colours, wide characters and lines that wrap at 16 columns or less. A line that wraps has no
/// blank, as a terminal may drop blanks at a wrap when it wraps again.
fn mixed(from: usize, count: usize) -> String {
    (from..from + count)
        .map(|line| match line % 5 {
            0 => format!("line {line}\r\n"),
            1 => format!("\x1b[1;3{}mred\x1b[0m {line}\r\n", line % 8),
            2 => format!("{line}người中文😀\r\n"),
            3 => format!("\x1b[44;38;5;{}m{}\x1b[0m\r\n", line % 256, "w".repeat(37)),
            _ => format!("{line}{}\r\n", "中".repeat(13)),
        })
        .collect()
}

#[test]
fn long_output_gives_the_same_snapshot() {
    let mut pair = Pair::new(16, 6);
    pair.write(mixed(0, 600).as_bytes(), 4096);
    assert!(pair.cold.cold_rows() > 500, "{}", pair.cold.cold_rows());
    assert!(pair.cold.hot_history() <= HOT + 2 * 6 + 256);
    pair.same_bytes();
    for max in [0, 5, 19, 20, 21, 300, 5000] {
        pair.same_screen(Some(max));
    }
}

#[test]
fn writes_cut_anywhere_give_the_same_snapshot() {
    for chunk in [1, 3, 7, 64] {
        let mut pair = Pair::new(16, 6);
        pair.write(mixed(0, 200).as_bytes(), chunk);
        assert!(pair.cold.cold_rows() > 100);
        pair.same_bytes();
    }
}

#[test]
fn keeps_the_same_newest_rows_at_the_limit() {
    // 2083 rows above the screen at 200 columns.
    let mut pair = Pair::new(200, 5);
    pair.write(numbered(0, 3000).as_bytes(), 1000);
    pair.same_bytes();
    assert!(text(&pair.cold.snapshot()).starts_with("line 913\r\n"));
    // A cut inside a coloured line that wraps.
    let long: String = (0..1200)
        .map(|line| format!("\x1b[32m{}\x1b[0m {line}\r\n", "x".repeat(450)))
        .collect();
    pair.write(long.as_bytes(), 5000);
    pair.same_screen(None);
}

#[test]
fn scrolls_and_erases_push_no_row_out() {
    let mut pair = Pair::new(16, 6);
    let output: String = (0..300)
        .map(|line| format!("a{line}\r\n\x1b[3S\x1b[2Jb{line}\x1b[H\x1b[2M\x1b[6;1H\r\n"))
        .collect();
    // One write, so only the bound on each piece keeps the rows.
    pair.write(output.as_bytes(), usize::MAX);
    assert!(pair.cold.cold_rows() > 0);
    pair.same_bytes();
}

#[test]
fn the_last_lines_reach_the_cold_rows() {
    let mut pair = Pair::new(16, 6);
    pair.write(mixed(0, 300).as_bytes(), 50);
    assert!(pair.cold.cold_rows() > 0);
    for max in [3, 200, usize::MAX] {
        assert_eq!(pair.cold.last_lines(max), pair.all.last_lines(max));
    }
}

#[test]
fn a_long_repeat_pushes_no_row_out() {
    let mut pair = Pair::new(16, 6);
    pair.write(numbered(0, 300).as_bytes(), 50);
    // About 313 rows from one sequence, more than the room alacritty has for a piece.
    pair.write(
        format!("x\x1b[5000b\r\n{}", numbered(300, 30)).as_bytes(),
        usize::MAX,
    );
    pair.same_bytes();
}

#[test]
fn a_cleared_history_clears_the_cold_rows() {
    let mut pair = Pair::new(16, 6);
    pair.write(numbered(0, 300).as_bytes(), 50);
    pair.write(
        format!("\x1b[3J{}", numbered(300, 30)).as_bytes(),
        usize::MAX,
    );
    pair.same_bytes();
    assert_eq!(pair.cold.cold_rows(), 0);
    pair.write(numbered(330, 300).as_bytes(), 50);
    pair.write(
        format!("\x1bc{}", numbered(630, 300)).as_bytes(),
        usize::MAX,
    );
    pair.same_bytes();
}

#[test]
fn a_width_change_gives_the_same_screen() {
    let mut pair = Pair::new(16, 6);
    pair.write(mixed(0, 400).as_bytes(), 4096);
    // Narrower: the cold rows wrap again apart from the hot ones.
    pair.resize(11, 6);
    pair.same_screen(None);
    pair.write(mixed(400, 100).as_bytes(), 4096);
    pair.same_screen(None);
    // Wider, with fewer rows.
    pair.resize(23, 4);
    pair.same_screen(None);
    pair.write(mixed(500, 100).as_bytes(), 4096);
    pair.same_screen(None);
    pair.resize(16, 6);
    pair.same_screen(None);
    pair.same_screen(Some(50));
}

// T-0446: the rows a repaint repeats leave the hot rows, with cold rows above them.
#[test]
fn a_repaint_after_a_width_change_gives_the_same_screen() {
    for chunk in [7, 4096] {
        let mut pair = Pair::new(20, 6);
        let output = format!("{}{}", numbered(0, 300), printed(0, 40, 20));
        pair.write(output.as_bytes(), chunk);
        assert!(pair.cold.cold_rows() > 0);
        for cols in [30, 20, 30, 20] {
            pair.resize(cols, 6);
            pair.write(repaint(34, 40, usize::from(cols)).as_bytes(), chunk);
            let removed = pair.cold.take_removed();
            assert!(removed >= 6, "{removed}");
            assert_eq!(removed, pair.all.take_removed());
            pair.same_screen(None);
            assert_eq!(pair.cold.last_lines(200), pair.all.last_lines(200));
        }
    }
}

/// One line of about 400 rows at 16 columns: longer than the hot rows.
fn long_line() -> String {
    "0123456789abcdefghi".repeat(337)
}

#[test]
fn a_line_longer_than_the_hot_rows_wraps_again_as_one_line() {
    let mut pair = Pair::new(16, 6);
    pair.write(
        format!("{}{}", numbered(0, 300), long_line()).as_bytes(),
        4096,
    );
    assert!(pair.cold.cold_rows() > 0);
    // The line goes on on the screen: it stays hot whole.
    assert!(
        pair.cold.hot_history() >= 390,
        "{}",
        pair.cold.hot_history()
    );
    pair.same_bytes();
    pair.resize(11, 6);
    pair.same_screen(None);
    pair.resize(23, 6);
    pair.same_screen(None);
    // The line ended and enough rows came after it: it goes cold whole, and wraps again whole.
    pair.write(format!("\r\n{}", numbered(300, 300)).as_bytes(), 4096);
    assert!(
        pair.cold.hot_history() < HOT + 128,
        "{}",
        pair.cold.hot_history()
    );
    pair.resize(13, 6);
    pair.same_screen(None);
    pair.same_screen(Some(50));
}

#[test]
fn a_taller_screen_pulls_back_the_rows_of_a_long_line() {
    // The line goes on on the screen, and ends just above it.
    for after in ["", "\r\n$ "] {
        let mut pair = Pair::new(16, 6);
        let output = format!("{}{}{after}", numbered(0, 300), long_line());
        pair.write(output.as_bytes(), 4096);
        pair.resize(16, 30);
        pair.same_screen(None);
        pair.same_bytes();
    }
}

/// Lines that end in blank cells of each kind, at 16 columns: alacritty's reflow keeps some of
/// them (a colour, a background to the row end) and drops others (bold, an underline colour).
const BLANK_ENDS: [&str; 7] = [
    "ab\x1b[31m   \x1b[0m",
    "cd\x1b[1m     \x1b[0m",
    "\x1b[42mef\x1b[K\x1b[0m",
    "gh\x1b[58;5;2m   \x1b[0m",
    "a\tb\tc",
    // A wrap into a row that stays empty.
    "\x1b[44mvvvvvvvvvvvvvvvv\x1b[0m ",
    "xxxxxxxxxxxxxxx中",
];

#[test]
fn a_width_change_keeps_the_blank_cells_alacritty_keeps() {
    let output: String = (0..150)
        .map(|line| format!("n{line}\r\n{}\r\n", BLANK_ENDS[line % BLANK_ENDS.len()]))
        .collect();
    let mut pair = Pair::new(16, 6);
    pair.write(output.as_bytes(), 4096);
    assert!(pair.cold.cold_rows() > 100);
    pair.same_bytes();
    for (cols, rows) in [(4, 6), (9, 5), (16, 6)] {
        pair.resize(cols, rows);
        pair.same_screen(None);
    }
}

#[test]
fn a_width_change_behind_the_alternate_screen_keeps_the_history() {
    let mut pair = Pair::new(16, 6);
    pair.write(mixed(0, 300).as_bytes(), 4096);
    pair.write(b"\x1b[?1049h\x1b[Hvim\r\nscreen", 4096);
    pair.same_bytes();
    pair.resize(12, 5);
    pair.same_screen(None);
    pair.write(format!("\x1b[?1049l{}", mixed(300, 100)).as_bytes(), 4096);
    pair.same_screen(None);
    assert!(pair.cold.hot_history() <= HOT + 2 * 5 + 256);
}

#[test]
fn the_daemon_screen_keeps_its_hot_rows_as_cells() {
    let mut screen = Screen::new(80, 24);
    let mut all = Screen::with_hot_rows(80, 24, usize::MAX);
    let output = numbered(0, 6000);
    screen.write(output.as_bytes());
    all.write(output.as_bytes());
    assert!(screen.hot_history() < 1000 + 128);
    assert!(screen.cold_rows() > 4000);
    assert_eq!(screen.snapshot(), all.snapshot());
}

/// The phone reads 300 rows (T-0508). The daemon's hot rows hold them, so a read never rebuilds
/// the whole history from cold rows.
#[test]
fn a_300_row_read_stays_on_the_hot_rows() {
    let mut screen = Screen::new(80, 24);
    let mut all = Screen::with_hot_rows(80, 24, usize::MAX);
    let output = numbered(0, 6000);
    screen.write(output.as_bytes());
    all.write(output.as_bytes());
    assert!(screen.cold_rows() > 0);
    assert!(screen.hot_holds(300));
    assert_eq!(screen.last_rows(300), all.last_rows(300));
}
