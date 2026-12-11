//! The rounded outline of a selection or find highlight.

use gpui::{Path, PathBuilder, Pixels, Point, point, px};

/// The outline of rows of spans (left, right) from `top`, each `line_height` high, with every
/// corner rounded by up to `radius` (at most half of each edge). The own text input paints its
/// selection with it too.
pub fn rounded_path(
    spans: &[(Pixels, Pixels)],
    top: Pixels,
    line_height: Pixels,
    radius: Pixels,
) -> Option<Path<Pixels>> {
    let y = |row: usize| top + line_height * row as f32;
    let last = spans.len().checked_sub(1)?;
    // Down the right side, then up the left side.
    let mut corners = vec![point(spans[0].0, y(0)), point(spans[0].1, y(0))];
    for row in 0..last {
        corners.push(point(spans[row].1, y(row + 1)));
        corners.push(point(spans[row + 1].1, y(row + 1)));
    }
    corners.push(point(spans[last].1, y(last + 1)));
    corners.push(point(spans[last].0, y(last + 1)));
    for row in (1..=last).rev() {
        corners.push(point(spans[row].0, y(row)));
        corners.push(point(spans[row - 1].0, y(row)));
    }
    let corners = without_straight_points(corners);
    if corners.len() < 3 {
        return None;
    }
    let count = corners.len();
    let toward = |from: Point<Pixels>, to: Point<Pixels>, by: Pixels| {
        let length = edge_length(from, to);
        if length <= px(0.) {
            return from;
        }
        let part = by / length;
        point(
            from.x + (to.x - from.x) * part,
            from.y + (to.y - from.y) * part,
        )
    };
    let corner_points = |index: usize| {
        let here = corners[index];
        let before = corners[(index + count - 1) % count];
        let after = corners[(index + 1) % count];
        let into = radius.min(edge_length(before, here) / 2.);
        let out = radius.min(edge_length(here, after) / 2.);
        (toward(here, before, into), here, toward(here, after, out))
    };
    // Tessellated, not a raw gpui path: a raw path fills a fan from its start, which is wrong
    // for an outline with a corner turned in (a selection from the middle of a line).
    let (_, _, start) = corner_points(0);
    let mut path = PathBuilder::fill();
    path.move_to(start);
    for index in 1..=count {
        let (enter, corner, leave) = corner_points(index % count);
        path.line_to(enter);
        path.curve_to(leave, corner);
    }
    path.close();
    path.build().ok()
}

fn edge_length(from: Point<Pixels>, to: Point<Pixels>) -> Pixels {
    let (dx, dy) = (f32::from(to.x - from.x), f32::from(to.y - from.y));
    px((dx * dx + dy * dy).sqrt())
}

/// The corners of an outline, without repeated points and points in the middle of a straight
/// edge.
fn without_straight_points(points: Vec<Point<Pixels>>) -> Vec<Point<Pixels>> {
    let mut kept: Vec<Point<Pixels>> = Vec::new();
    for point in points {
        if kept.last() == Some(&point) {
            continue;
        }
        kept.push(point);
    }
    while kept.len() > 1 && kept.first() == kept.last() {
        kept.pop();
    }
    let mut changed = true;
    while changed && kept.len() >= 3 {
        changed = false;
        let count = kept.len();
        for index in 0..count {
            let before = kept[(index + count - 1) % count];
            let here = kept[index];
            let after = kept[(index + 1) % count];
            let straight = (before.x == here.x && here.x == after.x)
                || (before.y == here.y && here.y == after.y);
            if straight {
                kept.remove(index);
                changed = true;
                break;
            }
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_outline_keeps_only_its_corners() {
        let at = |x: f32, y: f32| point(px(x), px(y));
        // Two rows of one width: a plain rect.
        let kept = without_straight_points(vec![
            at(0., 0.),
            at(10., 0.),
            at(10., 5.),
            at(10., 5.),
            at(10., 10.),
            at(0., 10.),
            at(0., 5.),
            at(0., 5.),
        ]);
        assert_eq!(kept, [at(0., 0.), at(10., 0.), at(10., 10.), at(0., 10.)]);
    }
}
