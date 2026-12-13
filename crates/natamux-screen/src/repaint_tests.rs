//! The rows a repaint after a width change repeats are removed, and nothing else is (T-0446).

use crate::Screen;

const ROWS: u16 = 6;
const ALL: usize = usize::MAX;

/// Line `index` of a transcript: 26 characters, so two rows at 20 columns and one at 30.
fn entry(index: usize) -> String {
    format!("entry {index:03} abcdefghijklmnop")
}

/// The rows a program that wraps by itself prints for the lines `from..to` at `cols` columns.
fn rows_of(from: usize, to: usize, cols: usize) -> Vec<String> {
    (from..to)
        .flat_map(|index| {
            let line = entry(index);
            line.as_bytes()
                .chunks(cols)
                .map(|row| String::from_utf8_lossy(row).into_owned())
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The first print of the lines `from..to`, each row ended by a line end.
pub(crate) fn printed(from: usize, to: usize, cols: usize) -> String {
    rows_of(from, to, cols)
        .iter()
        .map(|row| format!("{row}\r\n"))
        .collect()
}

/// What Claude Code's classic renderer writes after a width change: cursor home, every screen
/// row erased, cursor home, then the newest rows of its transcript.
fn painted(rows: &[String]) -> String {
    let erase = "\x1b[2K\x1b[1B".repeat(usize::from(ROWS));
    format!("\x1b[H{erase}\x1b[H{}", rows.join("\r\r\n"))
}

/// The repaint of the lines `from..to` at `cols` columns.
pub(crate) fn repaint(from: usize, to: usize, cols: usize) -> String {
    painted(&rows_of(from, to, cols))
}

/// 40 lines printed at 20 columns: 75 rows in the history, the last 5 on the screen.
fn narrow_screen() -> Screen {
    let mut screen = Screen::new(20, ROWS);
    screen.write(printed(0, 40, 20).as_bytes());
    screen
}

fn duplicates(screen: &Screen, row: &str) -> usize {
    screen
        .last_lines(ALL)
        .split('\n')
        .filter(|line| *line == row)
        .count()
}

#[test]
fn a_repaint_after_a_width_change_leaves_every_row_once() {
    let mut screen = narrow_screen();
    let before = screen.last_lines(ALL);
    // The first time the last row of the history is the first row of line 37.
    for repeated in [7, 6] {
        // Wider: as many rows as the screen has. The rows of lines 34 to 36 are in the history.
        screen.resize(30, ROWS);
        screen.write(repaint(34, 40, 30).as_bytes());
        assert_eq!(screen.take_removed(), repeated);
        assert_eq!(screen.take_removed(), 0);
        let wide = format!("{}{}", printed(0, 34, 20), printed(34, 40, 30));
        assert_eq!(
            screen.last_lines(ALL),
            wide.trim_end().replace("\r\n", "\n")
        );
        // Narrower: the resize wraps the wide rows into the history, and the repaint has more
        // rows than the screen.
        screen.resize(20, ROWS);
        screen.write(repaint(34, 40, 20).as_bytes());
        assert_eq!(screen.take_removed(), 6);
        assert_eq!(screen.last_lines(ALL), before);
    }
}

#[test]
fn a_repaint_cut_between_writes_is_found() {
    let whole = {
        let mut screen = narrow_screen();
        screen.resize(30, ROWS);
        screen.write(repaint(34, 40, 30).as_bytes());
        screen.last_lines(ALL)
    };
    let mut screen = narrow_screen();
    screen.resize(30, ROWS);
    for byte in repaint(34, 40, 30).as_bytes() {
        screen.write(&[*byte]);
    }
    assert_eq!(screen.take_removed(), 7);
    assert_eq!(screen.last_lines(ALL), whole);
}

#[test]
fn output_with_no_cursor_home_removes_nothing() {
    let mut screen = narrow_screen();
    screen.resize(30, ROWS);
    // The same rows as a repaint, drawn from the top of the screen with a cursor move up.
    screen.write(format!("\x1b[5A\r\x1b[J{}", rows_of(34, 40, 30).join("\r\r\n")).as_bytes());
    assert_eq!(screen.take_removed(), 0);
    assert_eq!(duplicates(&screen, "entry 035 abcdefghij"), 1);
    assert_eq!(duplicates(&screen, &entry(35)), 1);
    // A shell that prints lines.
    let mut screen = narrow_screen();
    screen.resize(30, ROWS);
    screen.write(printed(34, 40, 30).as_bytes());
    assert_eq!(screen.take_removed(), 0);
}

#[test]
fn a_change_of_rows_only_removes_nothing() {
    let mut screen = narrow_screen();
    screen.resize(20, ROWS + 2);
    screen.write(repaint(36, 40, 20).as_bytes());
    assert_eq!(screen.take_removed(), 0);
    // A width change that armed the rule, then rows only: the count of rows is off.
    let mut screen = narrow_screen();
    screen.resize(30, ROWS);
    screen.resize(30, ROWS - 1);
    screen.write(repaint(34, 40, 30).as_bytes());
    assert_eq!(screen.take_removed(), 0);
}

#[test]
fn the_alternate_screen_removes_nothing() {
    let mut screen = narrow_screen();
    screen.write(b"\x1b[?1049h");
    screen.resize(30, ROWS);
    screen.write(repaint(34, 40, 30).as_bytes());
    assert_eq!(screen.take_removed(), 0);
    // A switch after the width change ends the wait for a repaint.
    let mut screen = narrow_screen();
    screen.resize(30, ROWS);
    screen.write(b"\x1b[?1049h");
    screen.write(b"\x1b[?1049l");
    screen.write(repaint(34, 40, 30).as_bytes());
    assert_eq!(screen.take_removed(), 0);
    assert_eq!(duplicates(&screen, "entry 035 abcdefghij"), 1);
}

#[test]
fn a_repaint_that_starts_inside_a_row_cuts_that_row() {
    let mut screen = narrow_screen();
    let before = screen.last_lines(ALL);
    screen.resize(30, ROWS);
    // The wide layout starts its first row inside line 34, as wrapped prose does.
    let mut rows = vec!["abcdefghijklmnop".to_string()];
    rows.extend(rows_of(35, 40, 30));
    screen.write(painted(&rows).as_bytes());
    // The second row of line 34, the rows of lines 35 and 36, the first of 37, and the cut row.
    assert_eq!(screen.take_removed(), 7);
    let lines = format!(
        "{}entry 034\nabcdefghijklmnop\n{}",
        printed(0, 34, 20),
        printed(35, 40, 30)
    );
    assert_eq!(
        screen.last_lines(ALL),
        lines.trim_end().replace("\r\n", "\n")
    );
    // Back: the narrow layout starts at the first row of line 34 again.
    screen.resize(20, ROWS);
    screen.write(repaint(34, 40, 20).as_bytes());
    assert_eq!(screen.take_removed(), 6);
    assert_eq!(screen.last_lines(ALL), before);
}

#[test]
fn a_short_repeat_leaves_when_the_old_screen_follows_it() {
    let mut screen = Screen::new(20, ROWS);
    let lines: String = (0..40).map(|index| format!("short {index}\r\n")).collect();
    screen.write(lines.as_bytes());
    screen.resize(30, ROWS);
    // The last row of the history is "short 34": 7 characters. Left in, the next repaint would
    // find the history's end different from its own start, and remove nothing.
    let rows: Vec<String> = (34..40).map(|index| format!("short {index}")).collect();
    screen.write(painted(&rows).as_bytes());
    assert_eq!(screen.take_removed(), 1);
    assert_eq!(duplicates(&screen, "short 34"), 1);
}

#[test]
fn a_cursor_home_without_the_old_screen_removes_nothing() {
    let mut screen = narrow_screen();
    screen.resize(30, ROWS);
    // The end of the history again, but not the text the screen held: no repaint.
    screen.write(format!("\x1b[H\x1b[J{}", rows_of(34, 38, 20).join("\r\r\n")).as_bytes());
    assert_eq!(screen.take_removed(), 0);
    assert_eq!(duplicates(&screen, "entry 035 abcdefghij"), 2);
}

#[test]
fn a_screen_with_fewer_than_16_characters_removes_nothing() {
    let mut screen = narrow_screen();
    screen.write(b"\x1b[H\x1b[J$ ");
    screen.resize(30, ROWS);
    // The last row of the history, then the screen's own text: too little to know it again.
    screen.write(b"\x1b[H\x1b[2Kentry 037 abcdefghij\r\r\n$ ");
    assert_eq!(screen.take_removed(), 0);
    assert_eq!(duplicates(&screen, "entry 037 abcdefghij"), 2);
}

#[test]
fn a_repaint_after_256_kib_of_other_output_removes_nothing() {
    let mut screen = narrow_screen();
    screen.resize(30, ROWS);
    // Output that scrolls nothing, so the history still ends with the rows of the repaint.
    screen.write("\rx".repeat(140 * 1024).as_bytes());
    screen.write(repaint(34, 40, 30).as_bytes());
    assert_eq!(screen.take_removed(), 0);
    assert_eq!(duplicates(&screen, "entry 035 abcdefghij"), 1);
}

#[test]
fn a_cleared_history_removes_nothing() {
    let mut screen = narrow_screen();
    screen.resize(30, ROWS);
    // The same rows again after the clear: as many rows as the resize counted.
    screen.write(format!("\x1b[3J\x1b[H\x1b[J{}", printed(0, 40, 20)).as_bytes());
    screen.write(repaint(34, 40, 30).as_bytes());
    assert_eq!(screen.take_removed(), 0);
    assert_eq!(duplicates(&screen, "entry 035 abcdefghij"), 1);
}

// Long sessions are at the limit: the oldest rows fall out while the repaint comes in.
#[test]
fn a_history_at_its_limit_still_loses_the_repeat() {
    let mut screen = Screen::new(20, ROWS);
    let shell: String = (0..10_100).map(|line| format!("step {line}\r\n")).collect();
    screen.write(shell.as_bytes());
    screen.write(printed(0, 40, 20).as_bytes());
    let before = screen.last_lines(100);
    screen.resize(30, ROWS);
    screen.write(repaint(34, 40, 30).as_bytes());
    assert_eq!(screen.take_removed(), 7);
    assert_eq!(duplicates(&screen, "entry 035 abcdefghij"), 0);
    screen.resize(20, ROWS);
    screen.write(repaint(34, 40, 20).as_bytes());
    assert_eq!(screen.take_removed(), 6);
    assert_eq!(screen.last_lines(100), before);
}

#[test]
fn a_snapshot_after_a_removal_replays_to_the_same_rows() {
    let mut screen = narrow_screen();
    screen.resize(30, ROWS);
    screen.write(repaint(34, 40, 30).as_bytes());
    screen.resize(20, ROWS);
    screen.write(repaint(34, 40, 20).as_bytes());
    assert_eq!(screen.take_removed(), 13);
    let mut copy = Screen::new(20, ROWS);
    copy.write(&screen.snapshot());
    // Row by row: no line is joined to the next one where the rows were taken out.
    assert_eq!(copy.last_lines(ALL), screen.last_lines(ALL));
    assert_eq!(copy.snapshot(), screen.snapshot());
    // Output after it goes on as on a screen that never had the rows.
    for screen in [&mut screen, &mut copy] {
        screen.write(format!("\r\n{}", printed(40, 60, 20)).as_bytes());
    }
    assert_eq!(copy.snapshot(), screen.snapshot());
    assert_eq!(duplicates(&screen, "entry 035 abcdefghij"), 1);
}
