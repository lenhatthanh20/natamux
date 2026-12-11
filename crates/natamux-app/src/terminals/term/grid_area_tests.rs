//! The pixel grid maths of `GridArea`.

use alacritty_terminal::index::{Column, Side};
use gpui::{Bounds, point, px, size};

use crate::terminals::term::model::GridArea;

#[test]
fn rows_and_columns_round_a_float_step_up_and_keep_two_columns() {
    let at = |width: f32, height: f32| {
        GridArea::new(
            Bounds::new(point(px(0.), px(0.)), size(px(width), px(height))),
            px(8.),
            px(1.),
        )
    };
    // One float step under 4 rows counts as 4 rows.
    assert_eq!(at(80., 4.0_f32.next_down()).rows(), 4);
    assert_eq!(at(80., 3.9).rows(), 3);
    // Narrower than 2 cells gives 2 columns.
    assert_eq!(at(9., 4.).columns(), 2);
    assert_eq!(at(0., 4.).columns(), 2);
    assert_eq!(at(80., 4.).columns(), 10);
}

#[test]
fn a_point_past_the_grid_takes_the_whole_cell() {
    // 10 columns and 5 lines of 8 x 10 px.
    let grid = GridArea::new(
        Bounds::new(point(px(0.), px(0.)), size(px(80.), px(50.))),
        px(8.),
        px(10.),
    );
    let at = |x: f32, y: f32| grid.shown_cell(point(px(x), px(y)), 10, 5);
    assert_eq!(at(5., 1.), (0, Column(0), Side::Right));
    assert_eq!(at(3., 1.), (0, Column(0), Side::Left));
    // Right of the last column and below the last row: the right side.
    assert_eq!(at(81., 1.), (0, Column(9), Side::Right));
    assert_eq!(at(1., 55.), (4, Column(0), Side::Right));
    // Above the top: the line above, left side.
    assert_eq!(at(7., -12.), (-1, Column(0), Side::Left));
}
