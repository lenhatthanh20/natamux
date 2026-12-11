//! The Progress layout of All tasks (`ProgressBoard.tsx`, ui-spec 4.31): every open task against
//! the stages of its pipeline, one box per project. The Task and Next columns stay in place while
//! the stage columns scroll sideways, so the box is three parts that share one row height. The
//! board is a `list` (`progress_board_list.rs`). The rules are `progress_board_rules.rs`; the
//! settings are read by `app/settings_reads.rs`.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    Entity, FocusHandle, Focusable, FontWeight, Hsla, ListAlignment, ListState, ScrollHandle,
    Subscription, list,
};
use natamux_proto::stages::schema::Step;
use natamux_proto::tasks::task::Task;
use ui::prelude::*;

use self::cells::head_label;
use super::progress_board_rules::{BoardItem, BoardMemo, BoardSection, Section, board_items};
use crate::app::clock::now_ms;
use crate::app::dashboard::Dashboard;
use crate::app::settings_reads::SettingsReads;
use crate::app::view_rules::WorkspaceTab;
use crate::components::button_style::quiet_button;
use crate::components::skeleton::SkeletonList;
use crate::sidebar::workspace_groups::RepoRef;

const TASK_WIDTH: f32 = 240.;
const NEXT_WIDTH: f32 = 120.;
const STAGE_WIDTH: f32 = 72.;
const ROW_HEIGHT: f32 = 52.;
const HEAD_HEIGHT: f32 = 56.;
/// Pixels the list builds past the window: two rows, as every row has the same height.
const OVERDRAW: f32 = ROW_HEIGHT * 2.;

pub struct ProgressBoard {
    dashboard: Entity<Dashboard>,
    reads: Option<Entity<SettingsReads>>,
    /// In the order to show, filtered; the task view holds the order still.
    rows: Vec<Arc<Task>>,
    memo: BoardMemo,
    /// Sections whose done tasks are shown (not kept).
    expanded: BTreeSet<String>,
    hovered: Option<String>,
    /// What the list draws, set on each draw of the board.
    list: ListState,
    items: Vec<BoardItem>,
    /// Items the list built, to see that the ones out of view are not.
    pub built: std::cell::Cell<usize>,
    shown: Rc<Vec<BoardSection>>,
    failed: Option<String>,
    now: i64,
    /// The sideways scroll of each section, by key: its head and rows scroll together.
    scrolls: HashMap<String, ScrollHandle>,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

#[path = "progress_board_cells.rs"]
mod cells;
#[path = "progress_board_list.rs"]
mod list_items;
#[cfg(test)]
#[path = "progress_board_tests.rs"]
mod tests;

impl Focusable for ProgressBoard {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// What the settings reads say: the pipelines read, the first failure, and whether one is
/// still to come.
struct SettingsState {
    pipelines: BTreeMap<String, Vec<Step>>,
    failed: Option<String>,
    loading: bool,
}

impl ProgressBoard {
    pub fn new(dashboard: Entity<Dashboard>, cx: &mut Context<Self>) -> Self {
        let reads = SettingsReads::global(cx);
        // The rows come through `set_rows`; the task view draws it again when the projects or
        // the activity of the Next column change (`TaskView::follow`).
        let subscriptions: Vec<Subscription> = reads
            .iter()
            .map(|reads| cx.observe(reads, |_, _, cx| cx.notify()))
            .collect();
        ProgressBoard {
            dashboard,
            reads,
            rows: Vec::new(),
            memo: BoardMemo::default(),
            expanded: BTreeSet::new(),
            hovered: None,
            list: ListState::new(0, ListAlignment::Top, px(OVERDRAW)),
            items: Vec::new(),
            built: std::cell::Cell::new(0),
            shown: Rc::default(),
            failed: None,
            now: 0,
            scrolls: HashMap::new(),
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    /// False: the rows are the ones shown, so nothing draws.
    pub fn set_rows(&mut self, rows: Vec<Arc<Task>>, cx: &mut Context<Self>) -> bool {
        if self.rows == rows {
            return false;
        }
        self.rows = rows;
        cx.notify();
        true
    }

    /// Reads the settings of the projects not read yet. The task view calls it while the layout
    /// shows, so a project that comes later is read too.
    pub fn read_settings(&self, cx: &mut Context<Self>) {
        let Some(reads) = &self.reads else {
            return;
        };
        let ids: Vec<String> = self
            .dashboard
            .read(cx)
            .data
            .repos
            .iter()
            .map(|repo| repo.id.clone())
            .collect();
        reads.update(cx, |reads, cx| reads.ensure(&ids, cx));
    }

    /// `onOpenTask` of the dashboard: select the task, open its workspace on the Terminal tab and
    /// show its details panel on Progress.
    fn open_task(&mut self, id: &str, cx: &mut Context<Self>) {
        self.dashboard.update(cx, |dashboard, cx| {
            dashboard.select(Some(id.to_owned()), cx);
            dashboard.open(id, cx);
            dashboard.pick_tab(WorkspaceTab::Terminal, cx);
            dashboard.show_progress(id, cx);
        });
    }

    fn set_hover(&mut self, id: &str, hovered: bool, cx: &mut Context<Self>) {
        if hovered && self.hovered.as_deref() != Some(id) {
            self.hovered = Some(id.to_owned());
            cx.notify();
        } else if !hovered && self.hovered.as_deref() == Some(id) {
            self.hovered = None;
            cx.notify();
        }
    }

    fn toggle_done(&mut self, key: &str, cx: &mut Context<Self>) {
        if !self.expanded.remove(key) {
            self.expanded.insert(key.to_owned());
        }
        cx.notify();
    }

    fn settings_state(&self, repos: &[RepoRef], cx: &App) -> SettingsState {
        let mut state = SettingsState {
            pipelines: BTreeMap::new(),
            failed: None,
            loading: false,
        };
        let reads = self.reads.as_ref().map(|reads| reads.read(cx));
        for repo in repos {
            let Some(read) = reads.and_then(|reads| reads.read_of(&repo.id)) else {
                state.loading = true;
                continue;
            };
            if let Some(data) = &read.data {
                state
                    .pipelines
                    .insert(repo.id.clone(), data.settings.stages.clone());
            }
            if state.failed.is_none() {
                state.failed = read.error.clone();
            }
            state.loading |= read.pending();
        }
        state
    }

    fn retry(&mut self, cx: &mut Context<Self>) {
        if let Some(reads) = &self.reads {
            reads.update(cx, |reads, cx| reads.retry_failed(cx));
        }
    }

    fn alert(&self, message: &str, cx: &Context<Self>) -> impl IntoElement + use<> {
        h_flex()
            .flex_wrap()
            .gap_2()
            .child(
                Label::new(format!(
                    "Could not read the stage settings, so the stages shown are the ones each task carries. {message}"
                ))
                .size(LabelSize::Small)
                .color(Color::Error),
            )
            .child(
                quiet_button("progress-retry", "Retry")
                    .label_size(LabelSize::Small)
                    .on_click(cx.listener(|this, _, _, cx| this.retry(cx))),
            )
    }
}

impl ProgressBoard {
    /// Takes the sections of this draw. The list measures its items again only when they
    /// change, and keeps its scroll top.
    fn show(&mut self, sections: Rc<Vec<BoardSection>>, failed: Option<String>, now: i64) {
        let alert = failed.is_some();
        let items = board_items(
            sections.iter().map(|(section, _)| section),
            &self.expanded,
            alert,
        );
        if items != self.items {
            let top = self.list.logical_scroll_top();
            self.list.reset(items.len());
            self.list.scroll_to(top);
            self.items = items;
            self.scrolls
                .retain(|key, _| sections.iter().any(|(section, _)| section.key == *key));
        }
        self.shown = sections;
        self.failed = failed;
        self.now = now;
    }
}

/// The project's name and "N open, M done".
fn section_title(section: &Section) -> impl IntoElement {
    h_flex()
        .gap_2()
        .px_4()
        .pt_3()
        .pb_1()
        .items_baseline()
        .child(Label::new(section.title.clone()).weight(FontWeight::SEMIBOLD))
        .child(
            Label::new(format!(
                "{} open, {} done",
                section.open.len(),
                section.done.len()
            ))
            .size(LabelSize::XSmall)
            .color(Color::Muted),
        )
}

/// The head cell of the Task or the Next column, which stay put while the stages scroll.
fn fixed_head(label: &'static str, end: bool, border: Hsla) -> impl IntoElement {
    h_flex()
        .h(px(HEAD_HEIGHT))
        .px_4()
        .when(end, |head| head.justify_end())
        .border_b_1()
        .border_color(border)
        .child(head_label(label))
}

impl Render for ProgressBoard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = now_ms();
        let repos: Vec<RepoRef> = self
            .dashboard
            .read(cx)
            .data
            .repos
            .iter()
            .map(|repo| RepoRef {
                id: repo.id.clone(),
                name: repo.name.clone(),
            })
            .collect();
        let settings = self.settings_state(&repos, cx);
        let attention = self.dashboard.read(cx).attention(now);
        let sections = self
            .memo
            .sections(&self.rows, &repos, settings.pipelines, attention);
        let body = v_flex()
            .id("progress-board")
            .track_focus(&self.focus)
            .size_full()
            .min_h_0();
        if sections.is_empty() || settings.loading {
            let note = if sections.is_empty() {
                Label::new("No tasks to show.")
                    .color(Color::Muted)
                    .into_any_element()
            } else {
                SkeletonList::new(4, 48.).into_any_element()
            };
            return body
                .overflow_y_scroll()
                .gap_4()
                .p_4()
                .child(note)
                .into_any_element();
        }
        self.show(sections, settings.failed, now);
        let items = cx.processor(|this, at: usize, window, cx| this.item(at, window, cx));
        body.child(list(self.list.clone(), items).size_full())
            .into_any_element()
    }
}
