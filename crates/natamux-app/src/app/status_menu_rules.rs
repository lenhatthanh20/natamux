//! What the macOS menu bar item shows (T-0484): the rows of its menu, grouped Needs you / Running / Unseen results. Pure, so it is tested on every system;
//! `status_menu.rs` draws it with AppKit.

use std::collections::HashSet;
use std::sync::Arc;

use natamux_proto::stages::capabilities::stage_name_of_id;
use natamux_proto::tasks::task::{Task, TaskState};

use super::notify_rules::unread_tasks;
use crate::tasks::pull_request_need::attention_state;
use crate::tasks::task_attention::{Attention, needs_me_refs};

/// Rows per section; the rest folds into one "N more…" row.
pub const SECTION_CAP: usize = 8;
/// A longer task title is cut, so the menu keeps a sane width.
pub const TITLE_CHARS: usize = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    NeedsYou,
    Running,
    Unseen,
}

impl Section {
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn title(self) -> &'static str {
        match self {
            Section::NeedsYou => "Needs you",
            Section::Running => "Running",
            Section::Unseen => "Unseen results",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuRow {
    pub id: String,
    /// Cut to `TITLE_CHARS`.
    pub title: String,
    pub stage: String,
    pub state: TaskState,
    /// The state's colour as 0xRRGGBB, from the theme.
    pub color: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuSection {
    pub section: Section,
    pub rows: Vec<MenuRow>,
    /// Tasks past the cap.
    pub more: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MenuModel {
    pub needs_you: usize,
    pub running: usize,
    /// Only sections with rows.
    pub sections: Vec<MenuSection>,
}

impl MenuModel {
    /// The disabled first row.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn header_text(&self) -> String {
        let mut parts = vec!["Natamux".to_owned()];
        if self.needs_you > 0 {
            let verb = if self.needs_you == 1 { "needs" } else { "need" };
            parts.push(format!("{} {verb} you", self.needs_you));
        }
        if self.running > 0 {
            parts.push(format!("{} running", self.running));
        }
        if parts.len() == 1 {
            parts.push("All quiet".to_owned());
        }
        parts.join(" \u{b7} ")
    }
}

/// The space between a row's left part (title) and its right part (stage or shortcut key).
pub const RIGHT_GAP: f64 = 24.;

/// Where the right-aligned tab stop goes, from each row's (left, right) width: far enough that
/// no row's left part reaches its right part, so all right parts end at one x.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn right_tab(widths: &[(f64, f64)]) -> f64 {
    widths
        .iter()
        .map(|(left, right)| left + RIGHT_GAP + right)
        .fold(0., f64::max)
}

/// The text of the row past the cap.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn more_text(more: usize) -> String {
    format!("{more} more\u{2026}")
}

/// Cuts at a character border and ends with "…" when the title is longer than `TITLE_CHARS`.
pub fn cut_title(title: &str) -> String {
    if title.chars().count() <= TITLE_CHARS {
        return title.to_owned();
    }
    let kept: String = title.chars().take(TITLE_CHARS - 1).collect();
    format!("{}\u{2026}", kept.trim_end())
}

/// The menu of the tasks the sidebar lists (those with a workspace). Each task shows once, in
/// the first section it fits. `color` gives a state's colour.
pub fn menu_model(
    tasks: &[Arc<Task>],
    at: Attention,
    seen: &[(String, TaskState)],
    results: &[(String, String)],
    color: impl Fn(TaskState) -> u32,
) -> MenuModel {
    let listed: Vec<&Task> = tasks
        .iter()
        .map(|task| task.as_ref())
        .filter(|task| task.workspace.is_some())
        .collect();
    // Oldest wait first.
    let needs_you = needs_me_refs(&listed, at);
    let mut taken: HashSet<&str> = needs_you.iter().map(|task| task.id.as_str()).collect();
    let mut running: Vec<&Task> = listed
        .iter()
        .copied()
        .filter(|task| task.state == TaskState::Running && !taken.contains(task.id.as_str()))
        .collect();
    newest_first(&mut running);
    taken.extend(running.iter().map(|task| task.id.as_str()));
    let mut unseen: Vec<&Task> = unread_tasks(&listed, seen, results)
        .into_iter()
        .filter(|task| !taken.contains(task.id.as_str()))
        .collect();
    newest_first(&mut unseen);
    let sections = [
        (Section::NeedsYou, &needs_you),
        (Section::Running, &running),
        (Section::Unseen, &unseen),
    ]
    .into_iter()
    .filter(|(_, list)| !list.is_empty())
    .map(|(section, list)| MenuSection {
        section,
        rows: list
            .iter()
            .take(SECTION_CAP)
            .map(|task| row_of(task, &color))
            .collect(),
        more: list.len().saturating_sub(SECTION_CAP),
    })
    .collect();
    MenuModel {
        needs_you: needs_you.len(),
        running: running.len(),
        sections,
    }
}

fn newest_first(list: &mut [&Task]) {
    list.sort_by(|a, b| {
        b.updated_at
            .cmp(&a.updated_at)
            .then_with(|| a.id.cmp(&b.id))
    });
}

fn row_of(task: &Task, color: &impl Fn(TaskState) -> u32) -> MenuRow {
    MenuRow {
        id: task.id.clone(),
        title: cut_title(&task.title),
        stage: if task.stage.is_empty() {
            String::new()
        } else {
            stage_name_of_id(&task.stage)
        },
        state: task.state,
        color: color(attention_state(task).unwrap_or(task.state)),
    }
}

#[cfg(test)]
#[path = "status_menu_rules_tests.rs"]
mod tests;
