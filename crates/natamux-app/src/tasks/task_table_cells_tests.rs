//! The chips behind the title must not push it out of its cell. The title gives room first, down
//! to its first characters, then "part of ...", then "waits for ...".

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use gpui::{Bounds, TestAppContext};

use super::*;
use crate::app::test_views;

const LONG_TITLE: &str = "Refactor the way the daemon keeps the screens of closed terminals";
const CANCELLED: &str = "T-0018 (was cancelled)";
/// The padding at each side of a cell.
const PAD: f32 = 12.;

#[derive(Clone, Copy)]
struct Case {
    title: &'static str,
    labels: &'static [&'static str],
    waits: &'static str,
    parent: Option<&'static str>,
}

/// Part C of the parent T-0017, which waits for a cancelled task.
const PART_C: Case = Case {
    title: "Part C",
    labels: &[],
    waits: CANCELLED,
    parent: Some("T-0017"),
};

/// The Task cell of one row, in the box of `TaskTable::render_rows`.
struct Host {
    width: f32,
    row: RowData,
}

impl Render for Host {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(px(self.width))
            .h(px(28.))
            .px(rems_from_px(PAD))
            .flex()
            .items_center()
            .overflow_hidden()
            .child(cell(ColumnKey::Task, &self.row, true, window, cx))
    }
}

struct Drawn {
    title: Bounds<Pixels>,
    waits: Option<Bounds<Pixels>>,
    parent: Option<Bounds<Pixels>>,
}

impl Drawn {
    fn title_width(&self) -> f32 {
        f32::from(self.title.size.width)
    }

    fn waits(&self) -> Bounds<Pixels> {
        self.waits.expect("the waits chip was not drawn")
    }

    fn waits_width(&self) -> f32 {
        f32::from(self.waits().size.width)
    }

    fn parent(&self) -> Bounds<Pixels> {
        self.parent.expect("the parent chip was not drawn")
    }

    fn parent_width(&self) -> f32 {
        f32::from(self.parent().size.width)
    }
}

fn draw(width: f32, case: Case, cx: &mut TestAppContext) -> Drawn {
    let task = Task {
        id: "T-0020".into(),
        title: case.title.into(),
        labels: case.labels.iter().map(|name| (*name).into()).collect(),
        parent_id: case.parent.map(str::to_owned),
        ..Task::default()
    };
    let row = RowData {
        task: Arc::new(task),
        quiet: false,
        stat: None,
        usage: None,
        note: None,
        waits: case.waits.into(),
        show_repo: false,
        now: 0,
    };
    let (_host, cx) = cx.add_window_view(|_, _| Host { width, row });
    cx.run_until_parked();
    Drawn {
        title: cx.debug_bounds("task-title").expect("no title"),
        waits: cx.debug_bounds("task-waits"),
        parent: cx.debug_bounds("task-parent"),
    }
}

/// The width of a cell that ends right behind `last`, a box of a wide cell.
fn cell_width(last: Bounds<Pixels>) -> f32 {
    f32::from(last.right()) + PAD
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1.
}

fn assert_inside(last: Bounds<Pixels>, width: f32) {
    assert!(
        f32::from(last.right()) <= width - PAD + 0.5,
        "a chip runs out of the cell"
    );
}

#[gpui::test]
fn the_parent_gives_room_before_a_short_title_and_the_waits_chip(cx: &mut TestAppContext) {
    test_views::init(cx);
    let wide = draw(3000., PART_C, cx);
    let width = cell_width(wide.parent()) - wide.parent_width() / 2.;
    let drawn = draw(width, PART_C, cx);
    assert!(
        close(drawn.title_width(), wide.title_width()),
        "title was cut"
    );
    assert!(
        close(drawn.waits_width(), wide.waits_width()),
        "the waits chip was cut while the parent had room"
    );
    assert!(drawn.parent_width() < wide.parent_width() - 1.);
    assert_inside(drawn.parent(), width);
}

#[gpui::test]
fn the_waits_chip_gives_room_last_and_stays_inside(cx: &mut TestAppContext) {
    test_views::init(cx);
    for parent in [PART_C.parent, None] {
        let case = Case { parent, ..PART_C };
        let wide = draw(3000., case, cx);
        let width = cell_width(wide.waits()) - wide.waits_width() / 2.;
        let drawn = draw(width, case, cx);
        assert!(
            close(drawn.title_width(), wide.title_width()),
            "title was cut"
        );
        assert!(drawn.waits_width() < wide.waits_width() - 1.);
        assert_inside(drawn.waits(), width);
        if let Some(parent) = drawn.parent {
            assert_inside(parent, width);
        }
    }
}

#[gpui::test]
fn a_long_title_gives_room_before_the_parent(cx: &mut TestAppContext) {
    test_views::init(cx);
    let case = Case {
        title: LONG_TITLE,
        waits: "",
        ..PART_C
    };
    let wide = draw(3000., case, cx);
    let width = cell_width(wide.parent()) - 20.;
    let drawn = draw(width, case, cx);
    assert!(drawn.waits.is_none());
    assert!(drawn.title_width() < wide.title_width() - 1.);
    assert!(
        close(drawn.parent_width(), wide.parent_width()),
        "the parent was cut while the title had room"
    );
    assert_inside(drawn.parent(), width);
}

#[gpui::test]
fn a_long_title_keeps_its_first_characters(cx: &mut TestAppContext) {
    test_views::init(cx);
    let start = Case {
        title: "Refactor",
        ..PART_C
    };
    let start = draw(3000., start, cx);
    let long = Case {
        title: LONG_TITLE,
        ..PART_C
    };
    let drawn = draw(240., long, cx);
    assert!(
        close(drawn.title_width(), start.title_width()),
        "the title is {} px wide, its start {} px",
        drawn.title_width(),
        start.title_width()
    );
    assert_inside(drawn.parent(), 240.);
}

#[gpui::test]
fn two_long_labels_give_room_before_a_short_title(cx: &mut TestAppContext) {
    test_views::init(cx);
    let case = Case {
        labels: &["a-long-label-of-a-task", "another-long-label"],
        ..PART_C
    };
    let wide = draw(3000., case, cx);
    let drawn = draw(400., case, cx);
    assert!(
        close(drawn.title_width(), wide.title_width()),
        "title was cut"
    );
    assert_inside(drawn.parent(), 400.);
}

/// T-0519 K3: eight Japanese characters are as wide as sixteen Latin ones, so the waits chip was
/// cut and the parent was gone.
#[gpui::test]
fn a_long_japanese_title_gives_room_before_the_waits_chip(cx: &mut TestAppContext) {
    test_views::init(cx);
    let start = Case {
        title: "一覧画面",
        ..PART_C
    };
    let long = Case {
        title: "一覧画面で長いタイトルを短くして表示する",
        ..PART_C
    };
    let wide = draw(3000., start, cx);
    let width = cell_width(wide.parent()) - wide.parent_width() / 2.;
    let drawn = draw(width, long, cx);
    assert!(
        close(drawn.title_width(), wide.title_width()),
        "the title is {} px wide, its start {} px",
        drawn.title_width(),
        wide.title_width()
    );
    assert!(
        close(drawn.waits_width(), wide.waits_width()),
        "the waits chip was cut"
    );
    assert!(drawn.parent_width() > 1., "the parent is gone");
    assert_inside(drawn.parent(), width);
}
