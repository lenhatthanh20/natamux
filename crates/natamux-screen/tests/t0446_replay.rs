//! Recorded sessions of Claude Code 2.1.346 (classic renderer) replayed through `Screen`
//! (T-0446). Each file of a recording is the pty output of one step; a step that follows a
//! resize names the new size. After every width change and its repaint the history must hold
//! every block of text once. The recordings are scrubbed: private names are replaced by text of
//! the same width.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashSet;
use std::path::PathBuf;

use natamux_screen::Screen;

const COLS: u16 = 47;
const ROWS: u16 = 47;
/// A shorter text may be there twice by chance.
const MIN_CHARS: usize = 16;

/// A file of a recording, and the size the shell got right before it was recorded.
type Step = (&'static str, Option<(u16, u16)>);

const fn wide(cols: u16) -> Option<(u16, u16)> {
    Some((cols, ROWS))
}

/// Lines and prose; maximise and restore, twice.
const PROBE: &[Step] = &[
    ("0-start.bin", None),
    ("1-answer.bin", None),
    ("2-resize-101.bin", wide(101)),
    ("3-resize-47.bin", wide(47)),
    ("4-resize-101.bin", wide(101)),
    ("5-resize-47.bin", wide(47)),
    ("6-exit.bin", None),
];
/// With Ctrl+L between the resizes: it paints the screen again and repeats nothing.
const PROBE2: &[Step] = &[
    ("0-start.bin", None),
    ("1-answer.bin", None),
    ("2-resize-101.bin", wide(101)),
    ("3-resize-47.bin", wide(47)),
    ("4-ctrl-l-47.bin", None),
    ("5-resize-101b.bin", wide(101)),
    ("6-ctrl-l-101.bin", None),
    ("7-exit.bin", None),
];
/// A long transcript: 300 lines, then four paragraphs.
const A: &[Step] = &[
    ("0-start.bin", None),
    ("1-answer.bin", None),
    ("2-resize1-101.bin", wide(101)),
    ("3-resize2-47.bin", wide(47)),
    ("4-resize3-101.bin", wide(101)),
    ("5-resize4-47.bin", wide(47)),
    ("6-exit.bin", None),
];
/// Narrower, with prose on the screen: the repaint starts inside a row of the old layout.
const C1: &[Step] = &[
    ("0-start.bin", None),
    ("1-answer.bin", None),
    ("2-resize-30.bin", wide(30)),
    ("3-exit.bin", None),
];
/// Wider and fewer rows, with prose on the screen: the repaint starts inside a row again.
const E: &[Step] = &[
    ("0-start.bin", None),
    ("1-answer.bin", None),
    ("2-resize-101x30.bin", Some((101, 30))),
    ("3-exit.bin", None),
];
/// Back to 47 columns the repaint repeats one row of 15 characters; then 20 columns, where it
/// has 351 rows.
const X: &[Step] = &[
    ("0-start.bin", None),
    ("1-answer.bin", None),
    ("2-resize1-30.bin", wide(30)),
    ("3-resize2-47.bin", wide(47)),
    ("4-resize3-20.bin", wide(20)),
    ("5-resize4-101.bin", wide(101)),
    ("6-exit.bin", None),
];
/// Four trips to a narrower screen and back. At 20 columns the repaint has 351 rows.
const Y: &[Step] = &[
    ("0-start.bin", None),
    ("1-answer.bin", None),
    ("2-resize1-20.bin", wide(20)),
    ("3-resize2-47.bin", wide(47)),
    ("4-resize3-40.bin", wide(40)),
    ("5-resize4-47.bin", wide(47)),
    ("6-resize5-30.bin", wide(30)),
    ("7-resize6-47.bin", wide(47)),
    ("8-resize7-25.bin", wide(25)),
    ("9-resize8-47.bin", wide(47)),
    ("10-exit.bin", None),
];

fn fixture(recording: &str, file: &str) -> Vec<u8> {
    let path: PathBuf = [
        env!("CARGO_MANIFEST_DIR"),
        "tests",
        "fixtures",
        "t0446",
        recording,
        file,
    ]
    .iter()
    .collect();
    std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// The history and the screen as plain rows.
fn rows(screen: &Screen) -> Vec<String> {
    let all = screen.last_lines(usize::MAX);
    if all.is_empty() {
        return Vec::new();
    }
    all.split('\n').map(String::from).collect()
}

/// The rows after each step. `before`: output of the shell before the recording starts.
/// `chunk`: the size of the writes, cut anywhere.
fn replay(recording: &str, steps: &[Step], before: &[u8], chunk: usize) -> Vec<Vec<String>> {
    let mut screen = Screen::new(COLS, ROWS);
    screen.write(before);
    steps
        .iter()
        .map(|(file, size)| {
            if let Some((cols, rows)) = size {
                screen.resize(*cols, *rows);
            }
            for piece in fixture(recording, file).chunks(chunk) {
                screen.write(piece);
            }
            rows(&screen)
        })
        .collect()
}

fn text(row: &str) -> String {
    row.chars().filter(|c| !c.is_whitespace()).collect()
}

fn text_of(rows: &[String]) -> String {
    rows.iter().map(|row| text(row)).collect()
}

/// A rule of the input box, or of the transcript: as long as the screen is wide.
fn is_rule(row: &str) -> bool {
    !row.is_empty() && row.chars().all(|c| c == '─')
}

/// The blocks of rows whose text, whitespace removed, is there once more further down, maybe
/// wrapped at another width. Each block is as long as it can be, and has MIN_CHARS characters
/// or more. Rules do not count.
fn repeats(rows: &[String]) -> Vec<String> {
    let texts: Vec<String> = rows
        .iter()
        .filter(|row| !is_rule(row))
        .map(|row| text(row))
        .collect();
    let mut offsets = Vec::with_capacity(texts.len() + 1);
    let mut all = String::new();
    for row in &texts {
        offsets.push(all.len());
        all.push_str(row);
    }
    offsets.push(all.len());
    let bytes = all.as_bytes();
    let again = |start: usize, end: usize| {
        memchr::memmem::find(&bytes[start + 1..], &bytes[start..end]).is_some()
    };
    let mut found = Vec::new();
    let mut at = 0;
    while at < texts.len() {
        let start = offsets[at];
        let mut end = at;
        while !texts[at].is_empty() && end < texts.len() && again(start, offsets[end + 1]) {
            end += 1;
        }
        while end > at && texts[end - 1].is_empty() {
            end -= 1;
        }
        let block = &all[start..offsets[end]];
        if block.chars().count() >= MIN_CHARS {
            found.push(block.to_string());
            at = end;
        } else {
            at += 1;
        }
    }
    found
}

/// The rows above the input box: under it the footer changes with the width and the time.
fn body(rows: &[String]) -> &[String] {
    let rules: Vec<usize> = (0..rows.len()).filter(|at| is_rule(&rows[*at])).collect();
    match rules.len() {
        0 | 1 => rows,
        count => &rows[..rules[count - 2]],
    }
}

enum Back {
    /// Back at 47 columns the rows equal the rows from before the first resize.
    SameRows,
    /// The same text. Rows that Claude Code wrapped for a narrower screen stay narrow: it
    /// repaints only the newest part when the screen gets wider.
    SameText,
}

/// Acceptance criteria 1 to 3: no step after the first resize leaves a block twice, and back
/// at the first width the transcript is the one from before.
fn check(recording: &str, steps: &[Step], before: &[u8], back: &Back) {
    let after = replay(recording, steps, before, usize::MAX);
    let first = steps
        .iter()
        .position(|(_, size)| size.is_some())
        .expect("a recording with a resize");
    let start = &after[first - 1];
    let known: HashSet<String> = repeats(start).into_iter().collect();
    for (at, (file, size)) in steps.iter().enumerate().skip(first) {
        let new: Vec<String> = repeats(&after[at])
            .into_iter()
            .filter(|block| !known.contains(block))
            .collect();
        assert!(new.is_empty(), "{recording} {file}: repeated {new:#?}");
        if *size == Some((COLS, ROWS)) {
            match back {
                Back::SameRows => {
                    assert_eq!(body(&after[at]), body(start), "{recording} {file}");
                }
                Back::SameText => assert_eq!(
                    text_of(body(&after[at])),
                    text_of(body(start)),
                    "{recording} {file}"
                ),
            }
        }
    }
}

#[test]
fn maximise_and_restore_leaves_the_transcript_as_it_was() {
    check("probe", PROBE, b"", &Back::SameRows);
    check("probe2", PROBE2, b"", &Back::SameRows);
    check("a", A, b"", &Back::SameRows);
}

#[test]
fn a_repaint_that_starts_inside_a_row_leaves_no_block_twice() {
    check("c1", C1, b"", &Back::SameText);
    check("e", E, b"", &Back::SameText);
}

#[test]
fn narrower_screens_and_back_leave_no_block_twice() {
    check("x", X, b"", &Back::SameRows);
    check("y", Y, b"", &Back::SameText);
}

/// With 900 rows of a shell before Claude Code starts, the daemon's screen keeps its oldest
/// rows cold, and more rows go cold while the 351 rows of the repaint come in.
#[test]
fn a_long_history_before_the_repaint_changes_nothing() {
    let shell: String = (0..900)
        .map(|line| format!("build step {line}\r\n"))
        .collect();
    check("y", Y, shell.as_bytes(), &Back::SameText);
    check("probe", PROBE, shell.as_bytes(), &Back::SameRows);
}

/// Acceptance criterion 5: the pty gives the output in pieces cut anywhere.
#[test]
fn output_cut_anywhere_gives_the_same_rows() {
    let recordings: [(&str, &[Step]); 7] = [
        ("probe", PROBE),
        ("probe2", PROBE2),
        ("a", A),
        ("c1", C1),
        ("e", E),
        ("x", X),
        ("y", Y),
    ];
    for (recording, steps) in recordings {
        let whole = replay(recording, steps, b"", usize::MAX);
        for chunk in [1, 7] {
            let cut = replay(recording, steps, b"", chunk);
            for (at, (file, _)) in steps.iter().enumerate() {
                assert_eq!(
                    cut[at], whole[at],
                    "{recording} {file} in writes of {chunk}"
                );
            }
        }
    }
}
