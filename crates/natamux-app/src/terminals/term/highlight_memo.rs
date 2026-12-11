//! The find match and selection paths of a frame. Building them is the dominant cost of a drag
//! over a full pane, and most frames change none of what they are made from (a blink, a fade of
//! the scrollbar, a mouse move inside the same cell), so the last paths are used again.

use std::rc::Rc;

use alacritty_terminal::index::Point as GridPoint;
use alacritty_terminal::term::search::Match;
use gpui::{Hsla, Path, Pixels};

use super::Shown;

pub(super) type Highlights = Rc<Vec<(Path<Pixels>, Hsla)>>;

/// What the paths are made from: the shown rows, the shown matches, the selection (start, end,
/// block) and the two colours.
#[derive(Clone, PartialEq)]
struct Key {
    shown: Shown,
    matches: Vec<Match>,
    selection: Option<(GridPoint, GridPoint, bool)>,
    match_colour: Hsla,
    selection_colour: Hsla,
}

pub struct HighlightMemo {
    key: Key,
    paths: Highlights,
}

/// The paths of the shown `matches` and of the `selection`, those of the last frame when they
/// were made from the same.
pub(super) fn highlights(
    memo: &mut Option<HighlightMemo>,
    shown: &Shown,
    matches: &[Match],
    selection: Option<(GridPoint, GridPoint, bool)>,
    colours: (Hsla, Hsla),
) -> Highlights {
    let key = Key {
        shown: shown.clone(),
        matches: matches.to_vec(),
        selection,
        match_colour: colours.0,
        selection_colour: colours.1,
    };
    if let Some(kept) = memo.as_ref().filter(|kept| kept.key == key) {
        return kept.paths.clone();
    }
    let mut paths = Vec::new();
    for found in matches {
        for path in shown.highlight(found, false) {
            paths.push((path, colours.0));
        }
    }
    if let Some((start, end, block)) = selection {
        for path in shown.highlight(&(start..=end), block) {
            paths.push((path, colours.1));
        }
    }
    let paths = Rc::new(paths);
    *memo = Some(HighlightMemo {
        key,
        paths: paths.clone(),
    });
    paths
}

#[cfg(test)]
mod tests {
    use alacritty_terminal::index::{Column, Line};
    use gpui::{black, point, px};

    use super::*;

    fn shown() -> Shown {
        Shown {
            origin: point(px(0.), px(0.)),
            cell_width: px(8.),
            line_height: px(16.),
            columns: 20,
            lines: 5,
            offset: 0,
        }
    }

    fn cell(line: i32, column: usize) -> GridPoint {
        GridPoint::new(Line(line), Column(column))
    }

    #[test]
    fn the_same_selection_gives_the_same_paths_and_another_one_new_paths() {
        let mut memo = None;
        let colours = (black(), black());
        let select = |end| Some((cell(0, 1), cell(end, 3), false));
        let first = highlights(&mut memo, &shown(), &[], select(1), colours);
        assert!(!first.is_empty());
        let again = highlights(&mut memo, &shown(), &[], select(1), colours);
        assert!(Rc::ptr_eq(&first, &again));
        let longer = highlights(&mut memo, &shown(), &[], select(2), colours);
        assert!(!Rc::ptr_eq(&first, &longer));
    }
}
