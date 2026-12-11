use std::ops::Range;
use std::rc::Rc;

use gpui::{Hsla, SharedString, TestAppContext, TextRun, Window, font, px};

use super::super::WRAPS;
use super::*;

fn key(version: u64) -> LayoutKey {
    LayoutKey {
        version,
        width: None,
        font: font("Mono"),
        font_size: px(14.),
        line_height: px(20.),
        color: Hsla::default(),
        masked: false,
        marked: None,
        placeholder: None,
        inset: px(0.),
        colors: 0,
        gutter: px(0.),
        gutter_pad: px(0.),
        view: px(400.),
        lines: None,
        heads: Vec::new(),
        marks: Vec::new(),
        blocks: None,
    }
}

fn run(len: usize, hue: f32) -> TextRun {
    TextRun {
        len,
        font: font("Mono"),
        color: Hsla {
            h: hue,
            s: 0.,
            l: 0.,
            a: 1.,
        },
        background_color: None,
        underline: None,
        strikethrough: None,
    }
}

/// The runs of `text` as a code view colours it: the lines in `colored` one colour each, all
/// else one base run between them.
fn runs_of(text: &str, colored: &Range<usize>) -> Vec<TextRun> {
    let mut runs = Vec::new();
    let mut base = 0;
    for (index, line) in text.split('\n').enumerate() {
        if colored.contains(&index) {
            if base > 0 {
                runs.push(run(base, 0.));
            }
            runs.push(run(line.len(), 0.1 * (index % 5 + 1) as f32));
            base = 1;
        } else {
            base += line.len() + 1;
        }
    }
    // The last line has no line break.
    base -= 1;
    if base > 0 {
        runs.push(run(base, 0.));
    }
    runs
}

fn shaped() -> usize {
    WRAPS.with(|wraps| wraps.get())
}

fn reset() {
    WRAPS.with(|wraps| wraps.set(0));
}

/// `lines` laid out after `previous`, with the lines in `colored` coloured.
fn lay(
    lines: &[String],
    colored: &Range<usize>,
    previous: Option<&Layout>,
    window: &Window,
) -> Layout {
    let text = SharedString::from(lines.join("\n"));
    let runs = runs_of(&text, colored);
    Layout::build(key(1), &text, &runs, previous, window)
}

/// The same as a layout of the whole text with no previous one.
fn assert_as_whole(laid: &Layout, lines: &[String], colored: &Range<usize>, window: &Window) {
    let text = SharedString::from(lines.join("\n"));
    let runs = runs_of(&text, colored);
    let whole = Layout::build_all(key(1), &text, &runs, None, window);
    assert_eq!(
        (laid.rows, laid.width),
        (whole.rows, whole.width),
        "{lines:?}"
    );
    assert_eq!(laid.lines.len(), whole.lines.len(), "{lines:?}");
    for (index, (a, b)) in laid.lines.iter().zip(&whole.lines).enumerate() {
        let place = |line: &Line| (line.start, line.len, line.first_row, line.most);
        assert_eq!(place(a), place(b), "line {index} of {lines:?}");
        assert_eq!(a.row_starts, b.row_starts, "line {index}");
        assert_eq!(a.rows.text, b.rows.text, "line {index}");
        assert!(a.rows.runs == b.rows.runs, "line {index}");
        assert_eq!(a.tabs.len(), b.tabs.len(), "line {index}");
    }
}

#[test]
fn shared_bytes_are_found_across_chunks() {
    let a = vec![b'x'; 1000];
    let mut b = a.clone();
    b[300] = b'y';
    assert_eq!(prefix_len(&a, &b), 300);
    assert_eq!(suffix_len(&a, &b, 1000 - 300), 699);
    assert_eq!(prefix_len(&a, &a), 1000);
    assert_eq!(suffix_len(&a, &a, 1000), 1000);
    let longer = [a.as_slice(), b"z".as_slice()].concat();
    assert_eq!(suffix_len(&a, &longer, 1000), 0);
    assert_eq!(prefix_len(&a, &longer), 1000);
}

#[test]
fn runs_of_one_style_share_the_shorter_part() {
    let (a, b) = ([run(3, 0.1), run(10, 0.)], [run(3, 0.1), run(12, 0.)]);
    assert_eq!(runs_shared(a.iter(), b.iter()), 13);
    // From the end: the two base runs share their last 10 bytes.
    assert_eq!(runs_shared_end(&a, 13, &b, 15), 10);
    let other = [run(3, 0.2), run(10, 0.)];
    assert_eq!(runs_shared(a.iter(), other.iter()), 0);
    assert_eq!(runs_shared_end(&a, 13, &other, 13), 10);
    // Runs that do not cover the text: their ends do not line up.
    assert_eq!(runs_shared_end(&a, 14, &b, 15), 0);
}

/// C6/B7: each edit gives the layout a whole new layout gives, and a key shapes only its line;
/// the lines around it keep their rows.
#[gpui::test]
fn an_edit_lays_out_as_the_whole_text_does(cx: &mut TestAppContext) {
    let cx = cx.add_empty_window();
    cx.update(|window, _| {
        let window: &Window = window;
        let window_lines = 0..10;
        let mut lines: Vec<String> = (0..40).map(|n| format!("line {n}")).collect();
        let mut old = lay(&lines, &window_lines, None, window);

        // A key at the start of the first, coloured line, as in `editor_type_50000`.
        lines[0].insert(0, 'a');
        reset();
        let new = lay(&lines, &window_lines, Some(&old), window);
        assert_eq!(shaped(), 1, "a key shapes its line only");
        assert!((1..40).all(|at| Rc::ptr_eq(&old.lines[at].rows, &new.lines[at].rows)));
        assert_as_whole(&new, &lines, &window_lines, window);
        old = new;

        // A key in a line below the coloured ones.
        lines[20].push('x');
        reset();
        let new = lay(&lines, &window_lines, Some(&old), window);
        assert_eq!(shaped(), 1, "a key shapes its line only");
        assert_as_whole(&new, &lines, &window_lines, window);
        old = new;

        // Nothing changed: nothing is shaped.
        reset();
        let new = lay(&lines, &window_lines, Some(&old), window);
        assert_eq!(shaped(), 0);
        assert_as_whole(&new, &lines, &window_lines, window);
        old = new;

        for step in 0..9 {
            let colored = match step {
                4..=6 => 5..15,
                _ => 0..10,
            };
            edit(step, &mut lines);
            let new = lay(&lines, &colored, Some(&old), window);
            assert_as_whole(&new, &lines, &colored, window);
            old = new;
        }
    });
}

/// Edit `step` of the list in the test above, made on `lines`.
fn edit(step: usize, lines: &mut Vec<String>) {
    match step {
        0 => lines.insert(10, "new".into()),
        1 => drop(lines.remove(5)),
        2 => {
            let next = lines.remove(4);
            lines[3].push_str(&next);
        }
        3 => lines.insert(2, "li".into()),
        // Only the coloured lines move, as after a scroll.
        4 => {}
        5 => lines[7] = "\tx\ty".into(),
        6 => {
            if let Some(last) = lines.last_mut() {
                last.push_str("end");
            }
        }
        7 => *lines = vec![String::new()],
        _ => *lines = vec!["one".into(), "two".into()],
    }
}

/// A layout that gains or loses spacers (a diff side) is laid out line by line as before.
#[gpui::test]
fn a_layout_with_new_spacers_is_not_edited(cx: &mut TestAppContext) {
    let cx = cx.add_empty_window();
    cx.update(|window, _| {
        let spaced = LayoutKey {
            blocks: Some(Rc::from([0, 2, 0])),
            ..key(1)
        };
        let old = Layout::build_all(key(1), &"a\nb".into(), &[run(3, 0.)], None, window);
        assert!(old.takes_edit(&key(2)));
        assert!(!old.takes_edit(&spaced));
        let wider = LayoutKey {
            width: Some(px(100.)),
            ..key(2)
        };
        assert!(!old.takes_edit(&wider));
    });
}

/// C-D2: a diff side whose coloured window moved keeps its lines below the window, and every
/// line keeps its spacers; a change of its line count is laid out whole.
#[gpui::test]
fn a_moved_window_keeps_the_spacers(cx: &mut TestAppContext) {
    let cx = cx.add_empty_window();
    cx.update(|window, _| {
        let window: &Window = window;
        let mut lines: Vec<String> = (0..40).map(|n| format!("line {n}")).collect();
        let text = SharedString::from(lines.join("\n"));
        let mut above = vec![0_usize; 41];
        above[3] = 2;
        above[12] = 1;
        above[30] = 3;
        above[40] = 4;
        let blocks: Rc<[usize]> = Rc::from(above);
        let spaced = || LayoutKey {
            blocks: Some(blocks.clone()),
            ..key(1)
        };
        let old = Layout::build_all(spaced(), &text, &runs_of(&text, &(0..10)), None, window);
        let runs = runs_of(&text, &(5..15));
        assert!(old.takes_edit(&spaced()));
        assert!(old.edit_of(&spaced(), &text, &runs, window).is_some());
        let new = Layout::build(spaced(), &text, &runs, Some(&old), window);
        let whole = Layout::build_all(spaced(), &text, &runs, None, window);
        assert_eq!((new.rows, new.width), (whole.rows, whole.width));
        assert_eq!(new.lines.len(), whole.lines.len());
        for (index, (a, b)) in new.lines.iter().zip(&whole.lines).enumerate() {
            let place = |line: &Line| (line.start, line.len, line.first_row, line.most);
            assert_eq!(place(a), place(b), "line {index}");
            assert!(a.rows.runs == b.rows.runs, "line {index}");
        }
        assert!((20..40).all(|at| Rc::ptr_eq(&old.lines[at].rows, &new.lines[at].rows)));

        lines.remove(20);
        let fewer = SharedString::from(lines.join("\n"));
        let runs = runs_of(&fewer, &(0..10));
        assert!(old.edit_of(&spaced(), &fewer, &runs, window).is_none());
    });
}
