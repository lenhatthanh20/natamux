//! The order of the open rows in each project of the sidebar, picked by the user (T-0482). Saved
//! in `view.json` as `sidebarSort`. Finished rows, pins and subtasks keep their own order.

use std::cmp::Ordering;

use natamux_proto::tasks::task::{Task, TaskState};

use crate::tasks::task_sort::{labels_order, state_rank};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SidebarSort {
    #[default]
    Newest,
    Oldest,
    Label,
    Title,
    State,
}

impl SidebarSort {
    /// In menu order.
    pub const ALL: [SidebarSort; 5] = [
        SidebarSort::Newest,
        SidebarSort::Oldest,
        SidebarSort::Label,
        SidebarSort::Title,
        SidebarSort::State,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            SidebarSort::Newest => "newest",
            SidebarSort::Oldest => "oldest",
            SidebarSort::Label => "label",
            SidebarSort::Title => "title",
            SidebarSort::State => "state",
        }
    }

    /// Unknown or missing text is the default, so an old or hand-edited file still loads.
    pub fn parse(text: Option<&str>) -> SidebarSort {
        Self::ALL
            .into_iter()
            .find(|sort| Some(sort.as_str()) == text)
            .unwrap_or_default()
    }

    pub fn label(self) -> &'static str {
        match self {
            SidebarSort::Newest => "Newest first",
            SidebarSort::Oldest => "Oldest first",
            SidebarSort::Label => "Label",
            SidebarSort::Title => "Title",
            SidebarSort::State => "State",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            SidebarSort::Newest => "arrow-down",
            SidebarSort::Oldest => "arrow-up",
            SidebarSort::Label => "tag",
            SidebarSort::Title => "case-sensitive",
            SidebarSort::State => "circle-dot",
        }
    }
}

/// The sidebar's default order: created last first, then the higher id.
pub fn newest_first(a: &Task, b: &Task) -> Ordering {
    b.created_at
        .cmp(&a.created_at)
        .then_with(|| b.id.cmp(&a.id))
}

/// Two open rows under `sort`. Ties go newest first, so equal rows never swap.
/// `state_of`: the state a row sorts by under State; the held task keeps its last open one.
pub fn compare(
    a: &Task,
    b: &Task,
    sort: SidebarSort,
    state_of: impl Fn(&Task) -> TaskState,
) -> Ordering {
    let order = match sort {
        SidebarSort::Newest => Ordering::Equal,
        SidebarSort::Oldest => return newest_first(b, a),
        // Tasks without labels go last.
        SidebarSort::Label => match (labels_order(&a.labels), labels_order(&b.labels)) {
            (Some(a), Some(b)) => a.cmp(&b),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        },
        SidebarSort::Title => a.title.to_lowercase().cmp(&b.title.to_lowercase()),
        SidebarSort::State => state_rank(state_of(a)).cmp(&state_rank(state_of(b))),
    };
    order.then_with(|| newest_first(a, b))
}

/// The task's value under `sort` did not change, so its row keeps its place (`tree_patch.rs`).
pub fn same_key(was: &Task, now: &Task, sort: SidebarSort) -> bool {
    match sort {
        SidebarSort::Newest | SidebarSort::Oldest => true,
        SidebarSort::Label => labels_order(&was.labels) == labels_order(&now.labels),
        SidebarSort::Title => was.title.to_lowercase() == now.title.to_lowercase(),
        SidebarSort::State => was.state == now.state,
    }
}

#[cfg(test)]
#[path = "sidebar_sort_tests.rs"]
mod tests;
