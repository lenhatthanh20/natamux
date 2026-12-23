//! `--shot STATE`: opens the window in one screen-1 to 6 state of the fake daemon, for the CI
//! screenshots (docs/rust-phase3.md). The clock stops at the fake's time and the view state is
//! fixed and never saved, so a shot is the same on every run.

use std::sync::Arc;
use std::time::Duration;

use gpui::{App, AsyncApp, Entity, Focusable, Window, WindowHandle, point, px};
use natamux_proto::tasks::task::{Task, TaskState};
use natamux_proto::workspaces::changes::ChangeScope;
use natamux_proto::workspaces::workspace::PreparingStep;

use super::clock;
use super::command_types::MenuName;
use super::dashboard::Dashboard;
use super::fake_daemon::{self, FakeLink, NOW, PINNED};
use super::menu_bar::{force_menu_row, open_under};
use super::options::{CodeLang, Shot};
use super::shortcuts::{FindInTerminal, OpenRowMenu};
use super::shots_files;
use super::shots_labels;
use super::shots_questions;
use super::shots_search;
use super::shots_settings;
use super::shots_stages;
use super::shots_start_task;
use super::shots_terminal;
use super::shots_text;
use super::title_bar::open_add_menu;
use super::view_rules::DetailsView;
use super::view_state::{Layout, ViewState};
use super::window::Root;
use crate::projects::rename_project_dialog;
use crate::sidebar::blur_bar;
use crate::sidebar::row_menu::open_sort_menu;
use crate::tasks::task_time::parse_iso_ms;
use crate::tasks::{add_subtask_dialog, add_task_dialog, fan_out_dialog, label_picker};
use crate::terminals::terminal_cache::{TerminalCache, terminal_key};
use crate::workspaces::{new_workspace_dialog, remove_finished, remove_workspace_dialog};

/// The feed and the first frames come well within this.
pub(super) const SETTLE: Duration = Duration::from_millis(800);
/// Zed's terminal anchors its text to the bottom by the screen it read at its last draw, so a
/// screen that comes in after the last draw sat half a line higher in some runs (run
/// 40022329180). The window draws again this often, for as long as CI takes to shoot it.
const REDRAW_EVERY: Duration = Duration::from_millis(200);
const REDRAWS: usize = 20;
/// A toast lasts 5 s; it is shown again before it goes, so the shot always has it.
const TOAST_AGAIN: Duration = Duration::from_secs(3);
/// The task of the row menu, Remove workspace and Add subtask shots.
pub(super) const TASK: &str = "T-0146";
/// The task whose new workspace is ready in the toast shot.
const READY: &str = "T-0144";
/// A task with a live terminal and no files to commit, for Remove workspace.
const REMOVED: &str = "T-0139";
pub(super) const TYPED: &str = "Show the PR checks on the board cards";
/// Screen 2: a side by side group at work, an agent that asks, a task after review, a task with
/// no workspace, and a done one.
pub(crate) const RUNNING: &str = "T-0146";
pub(super) const ASKING: &str = "T-0141";
pub(super) const REVIEWED: &str = "T-0143";
const NO_WORKSPACE: &str = "T-0135";
const FINISHED: &str = "T-0139";
/// The find shot's term: Terminal 1 of the reviewed task shows it five times.
const FOUND: &str = "src";
/// The terminals draw their first screen within this.
pub(super) const PANES_DRAWN: Duration = Duration::from_millis(1200);
/// Screen 3: a plan that waits for approval, a failed plan, and the second of three tries.
const PLAN_GATE: &str = "T-0150";
const PLAN_FAILED: &str = "T-0151";
const A_TRY: &str = "T-0152";
pub(super) const SEND_BACK_REASON: &str = "Add the error cases for an empty list.";
/// The finished stage of the asking task whose evidence has a pass longer than the panel.
const EVIDENCE_STAGE: &str = "context";
/// The Tries section is the sixth part of the Details tab of a try with an agent.
const TRIES_PART: usize = 5;
/// The projects of the fake data, blurred in the `sidebar-blurred` shot.
const BLURRED: [&str; 2] = ["natamux", SITE];
const SITE: &str = "natamux-site";
/// Screen 4: a running task with no file to commit, one with a new image; the reviewed task has
/// two changed files.
const CLEAN: &str = "T-0144";
const IMAGE: &str = "T-0147";
pub(super) const CHANGED_FILE: &str = "src/checkout.ts";
const COMMITTED_FILE: &str = "src/cart.ts";
/// The term of the diff's find shot.
const FOUND_IN_DIFF: &str = "total";
/// The lines Ask agent quotes: the new body of the function.
const ASKED_LINES: (u32, u32) = (5, 6);
/// The diff's language loads and parses in the background. A step to the change before the parse
/// ended drew no box behind the `}` of line 7 (run 41010846280), so the step waits for the parse,
/// checked this often, for at most `PARSE_TRIES` times.
pub(super) const PARSE_POLL: Duration = Duration::from_millis(50);
pub(super) const PARSE_TRIES: usize = 100;
/// The app prints this line once the state is in place, and CI shoots the window then
/// (`app-shots` in `.github/workflows/rust.yml`). A fixed wait from the start of the process
/// shot a slow start too early (run 41018471510: no tasks yet, or a step not done).
const READY_LINE: &str = "shot: ready";
/// The line comes no earlier than this after the window opens, near where the fixed wait of 3 s
/// shot a state with no steps.
const READY_AFTER: Duration = Duration::from_millis(2500);
/// After the last step: what it reads comes in and the window draws it.
const LAST_DRAWN: Duration = Duration::from_millis(500);

/// The task count the board shots grow to.
const GROWN: usize = 200;
/// The card at the top of the Done column in the `board-scrolled` shot.
const SCROLLED_TO: usize = 25;

/// Sets the fake's data before the window watches it. Call it before `window::open`.
pub fn prepare(shot: Shot) {
    if let Some(now) = parse_iso_ms(NOW) {
        clock::stop_at(now);
    }
    let (link, tasks, repos) = match shot {
        Shot::Skeleton => (FakeLink::Stalled, true, true),
        Shot::LoadError => (FakeLink::Down, true, true),
        Shot::Empty => (FakeLink::Live, false, true),
        Shot::NoProjects => (FakeLink::Live, false, false),
        _ => (FakeLink::Live, true, true),
    };
    fake_daemon::shared().set_up(link, tasks, repos);
    if shot == Shot::WorkspaceChangesComments {
        fake_daemon::shared().show_review_comments(REVIEWED);
    }
    if shot == Shot::WorkspaceChangesBranch {
        fake_daemon::shared().show_viewed_marks(REVIEWED, COMMITTED_FILE, CHANGED_FILE);
    }
    if shot == Shot::WorkspacePreparing {
        fake_daemon::shared().set_preparing(NO_WORKSPACE, PreparingStep::Fetch);
    }
    if shot == Shot::StatusIndexing {
        fake_daemon::shared().set_index_job();
    }
    if is_scrolled_board(shot) {
        // The seed has fewer tasks, so every copy is Done: far over the 50 a column draws.
        fake_daemon::shared().grow_tasks(GROWN, GROWN);
    }
    shots_questions::prepare(shot);
    shots_settings::prepare(shot);
    shots_terminal::prepare(shot);
    shots_text::prepare(shot);
}

fn is_scrolled_board(shot: Shot) -> bool {
    matches!(shot, Shot::BoardMore | Shot::BoardScrolled)
}

pub fn run(handle: WindowHandle<Root>, shot: Shot, cx: &mut App) {
    let fixed = handle.update(cx, |root, _, cx| {
        root.dashboard()
            .update(cx, |dashboard, cx| dashboard.use_view(view_of(shot), cx))
    });
    if fixed.is_err() {
        return;
    }
    // Off by default (T-0468); the editor shots show the lookups of the code index.
    crate::files::code_index::set(true, cx);
    if matches!(
        shot,
        Shot::DiffFind | Shot::EditorWhitespace | Shot::SettingsEditor | Shot::Code(CodeLang::Phpx)
    ) {
        // `use_view` only stores the view; Show whitespace and the extra extensions reach the
        // views through `apply`.
        super::appearance::apply(&view_of(shot), cx);
    }
    cx.spawn(async move |cx| {
        for _ in 0..REDRAWS {
            cx.background_executor().timer(REDRAW_EVERY).await;
            if handle.update(cx, |_, window, _| window.refresh()).is_err() {
                return;
            }
        }
    })
    .detach();
    cx.spawn(async move |cx| {
        let earliest = cx.background_executor().timer(READY_AFTER);
        if !steps(handle, shot, cx).await {
            return;
        }
        cx.background_executor().timer(LAST_DRAWN).await;
        earliest.await;
        println!("{READY_LINE}");
    })
    .detach();
}

/// Puts the window in the state, step by step. False when the window is gone.
async fn steps(handle: WindowHandle<Root>, shot: Shot, cx: &mut AsyncApp) -> bool {
    cx.background_executor().timer(SETTLE).await;
    if shots_stages::is_settings_shot(shot) {
        shots_stages::run(handle, shot, cx).await;
        return true;
    }
    if shots_files::is_files_shot(shot) {
        shots_files::run(handle, shot, cx).await;
        return true;
    }
    if shots_questions::is_question_shot(shot) {
        shots_questions::run(handle, shot, cx).await;
        return true;
    }
    if shots_search::is_search_shot(shot) {
        shots_search::run(handle, shot, cx).await;
        return true;
    }
    if shots_settings::is_screen7_shot(shot) {
        shots_settings::run(handle, shot, cx).await;
        return true;
    }
    if shots_start_task::is_start_task_shot(shot) {
        shots_start_task::run(handle, shot, cx).await;
        return true;
    }
    if shots_terminal::is_terminal_shot(shot) {
        shots_terminal::run(handle, shot, cx).await;
        return true;
    }
    if shots_text::is_text_shot(shot) {
        shots_text::run(handle, shot, cx).await;
        return true;
    }
    if let Err(error) = handle.update(cx, |root, window, cx| enter(shot, root, window, cx)) {
        eprintln!("shot: the window is gone: {error}");
        return false;
    }
    if shot == Shot::Toast {
        cx.spawn(async move |cx| keep_toast(handle, cx).await)
            .detach();
    }
    if matches!(
        shot,
        Shot::SendBack
            | Shot::DetailsMoreMenu
            | Shot::CompareTries
            | Shot::WorkspaceChangesDiff
            | Shot::WorkspaceChangesAsk
            | Shot::WorkspaceChangesComments
            | Shot::WorkspaceChangesBranch
            | Shot::Rollback
            | Shot::StageEvidence
            | Shot::DiffFind
            | Shot::DiffBlame
    ) {
        cx.background_executor().timer(SETTLE).await;
        if matches!(
            shot,
            Shot::WorkspaceChangesDiff | Shot::DiffFind | Shot::DiffBlame
        ) {
            wait_for_parse(handle, CHANGED_FILE, false, cx).await;
        }
        handle
            .update(cx, |root, window, cx| panel_step(shot, root, window, cx))
            .ok();
    }
    if is_scrolled_board(shot) {
        cx.background_executor().timer(SETTLE).await;
        let at = (shot == Shot::BoardScrolled).then_some(SCROLLED_TO);
        handle
            .update(cx, |root, _, cx| {
                let board = root.task_view().read(cx).board().clone();
                board.update(cx, |board, cx| board.scroll_column(TaskState::Done, at, cx));
            })
            .ok();
    }
    if shot == Shot::SidebarBlurred {
        wait_for_blur(cx).await;
    }
    if shot == Shot::TerminalFind {
        cx.background_executor().timer(PANES_DRAWN).await;
        handle
            .update(cx, |_, window, cx| find_in_pane(REVIEWED, window, cx))
            .ok();
    }
    true
}

fn view_of(shot: Shot) -> ViewState {
    let board = matches!(shot, Shot::TasksBoard | Shot::BoardHoverCard) || is_scrolled_board(shot);
    let agents = (shot == Shot::AgentsGrid).then(|| vec![ASKING.to_string(), RUNNING.to_string()]);
    let mut view = ViewState {
        blurred: if shot == Shot::SidebarBlurred {
            BLURRED.iter().map(|id| id.to_string()).collect()
        } else {
            Vec::new()
        },
        pinned: PINNED.iter().map(|id| id.to_string()).collect(),
        layout: match shot {
            _ if board => Layout::Board,
            Shot::TasksProgress => Layout::Progress,
            _ => Layout::Table,
        },
        agent_panes: agents,
        ..ViewState::default()
    };
    // The palette lists the workspaces opened last.
    view.recent = vec![RUNNING.to_string(), REVIEWED.to_string()];
    // The Ask agent shot shows the inline diff; the others keep side by side.
    view.show_finished = is_scrolled_board(shot);
    view.diff.side_by_side = shot != Shot::WorkspaceChangesAsk;
    shots_text::adjust_view(shot, &mut view);
    view.diff.show_whitespace = matches!(shot, Shot::DiffFind | Shot::EditorWhitespace);
    if shot == Shot::DiffBlame {
        // T-0318: side by side needs a 720 px diff: no sidebar, the narrowest file list.
        view.sidebar_open = false;
        view.files_width = 200;
    }
    view
}

/// Puts the window in the state. The data is there: the fake's feed sends it at once.
fn enter(shot: Shot, root: &mut Root, window: &mut Window, cx: &mut gpui::Context<Root>) {
    let dashboard = root.dashboard().clone();
    let task = |id: &str, cx: &App| dashboard.read(cx).data.task(id).cloned();
    match shot {
        Shot::TasksTable | Shot::TasksBoard => select(root, TASK, window, cx),
        // A real pointer move can be undone by the system before the capture, so the board
        // draws the hover look itself.
        Shot::BoardHoverCard => {
            let board = root.task_view().read(cx).board().clone();
            let first = board.read(cx).first_card(cx);
            board.update(cx, |board, cx| board.show_hover(first, cx));
        }
        // Only the Done column draws; its list is made at the next draw, so the scroll is a
        // step later (`run`).
        Shot::BoardMore | Shot::BoardScrolled => dashboard.update(cx, |dashboard, cx| {
            dashboard.set_state_filter(Some(TaskState::Done), cx)
        }),
        Shot::AddTaskDialog => add_task_dialog::open(&dashboard, Some(TYPED.into()), window, cx),
        // The title bar's + menu, opened under its button at the right end.
        Shot::AddMenu => {
            let width = window.viewport_size().width;
            open_add_menu(point(width - px(24.), px(30.)), window, cx);
        }
        // The menu bar of Windows and Linux, shown on macOS too, with its first menu open. The
        // menu opens under its button once the row has been drawn.
        Shot::MenuBar => {
            force_menu_row(cx);
            window.on_next_frame(|window, _| {
                window.on_next_frame(|window, cx| open_under(MenuName::App, window, cx));
            });
        }
        // The dock open with no task picked: nothing to do, the list starts with none.
        Shot::DetailsEmpty => {}
        Shot::StartTask => new_workspace_dialog::open(&dashboard, None, window, cx),
        Shot::StartTaskBranchMenu => branch_menu(&dashboard, window, cx),
        Shot::RemoveWorkspace => {
            if let Some(task) = task(REMOVED, cx) {
                remove_workspace_dialog::open(&dashboard, task, window, cx);
            }
        }
        // After Remove anyway: the reviewed task has 2 files that are not committed.
        Shot::RemoveWorkspaceAnyway => {
            if let Some(task) = task(REVIEWED, cx) {
                remove_workspace_dialog::open_with(&dashboard, task, true, window, cx);
            }
        }
        // The site's cancelled task has 2 files that are not committed: Remove anyway.
        Shot::ClearFinished => clear_finished(&dashboard, window, cx),
        Shot::AddSubtask => {
            if let Some(task) = task(TASK, cx) {
                add_subtask_dialog::open(task, window, cx);
            }
        }
        // The sidebar row's menu (ui-spec 4.13). Both shot sizes are under 1024, so the sidebar is
        // the drawer. Each step waits a frame: the drawer lays the tree out, then the focused row.
        Shot::TaskContextMenu => row_menu(root, window, cx),
        Shot::ProjectMenu => project_menu(root, window, cx),
        Shot::SidebarSortMenu => sort_menu(root, window, cx),
        Shot::RenameProject => {
            let repo = dashboard.read(cx).data.repos.first().cloned();
            if let Some(repo) = repo {
                rename_project_dialog::open(&dashboard, repo, window, cx);
            }
        }
        Shot::TasksLabelFilter => shots_labels::enter(&dashboard, window, cx),
        Shot::AddTaskLabels => add_task_dialog::open_labels_shot(&dashboard, window, cx),
        Shot::LabelPicker => label_picker::open_shot(&dashboard, window, cx),
        Shot::FilterMiss => {
            let filter = root.filter(cx);
            filter.set_text("zebra", window, cx);
        }
        Shot::Drawer => root.set_drawer(true, window, cx),
        Shot::WorkspaceTerminalRunning => open(&dashboard, RUNNING, cx),
        // Every project blurred (`view_of`) with the running task open, so its terminal rows show.
        // Opening a task closes the drawer when the window handles the `Opened` event, which is
        // after this function returns, so the drawer opens on the next frame. Where the sidebar
        // docks, the flag changes nothing.
        Shot::SidebarBlurred => {
            open(&dashboard, RUNNING, cx);
            cx.on_next_frame(window, |root, window, cx| root.set_drawer(true, window, cx));
        }
        Shot::TerminalFind | Shot::WorkspaceTerminalReview => open(&dashboard, REVIEWED, cx),
        Shot::WorkspaceTerminalNeedsInput => open(&dashboard, ASKING, cx),
        Shot::NoWorkspace | Shot::WorkspacePreparing => open(&dashboard, NO_WORKSPACE, cx),
        Shot::FinishedWrapUp => open(&dashboard, FINISHED, cx),
        Shot::AgentsGrid => dashboard.update(cx, |dashboard, cx| dashboard.open_agents(cx)),
        Shot::TaskDetailsReview => choose(root, REVIEWED, window, cx),
        Shot::TaskDetailsNeedsInput => choose(root, ASKING, window, cx),
        Shot::AnswerBanner | Shot::StageEvidence => progress(&dashboard, ASKING, cx),
        Shot::WorkspaceTerminalPlanGate => progress(&dashboard, PLAN_GATE, cx),
        Shot::WorkspaceProgress | Shot::SendBack => progress(&dashboard, REVIEWED, cx),
        Shot::StageFailed => progress(&dashboard, PLAN_FAILED, cx),
        Shot::DetailsDetails | Shot::DetailsMoreMenu => details(&dashboard, REVIEWED, cx),
        Shot::CompareTries => details(&dashboard, A_TRY, cx),
        Shot::FanOut => {
            details(&dashboard, NO_WORKSPACE, cx);
            if let Some(task) = task(NO_WORKSPACE, cx) {
                fan_out_dialog::open(&dashboard, &task, window, cx);
            }
        }
        // Screen 4, and the states that need no step.
        _ => enter_git(shot, &dashboard, cx),
    }
}

/// Screen 4: the workspace of the state's task on Changes or History.
fn enter_git(shot: Shot, dashboard: &gpui::Entity<Dashboard>, cx: &mut App) {
    match shot {
        Shot::WorkspaceChangesEmpty => changes(dashboard, CLEAN, cx),
        Shot::WorkspaceChangesList
        | Shot::WorkspaceChangesDiff
        | Shot::WorkspaceChangesAsk
        | Shot::WorkspaceChangesComments
        | Shot::WorkspaceChangesBranch
        | Shot::Rollback
        | Shot::DiffFind => changes(dashboard, REVIEWED, cx),
        Shot::ImageDiff => changes(dashboard, IMAGE, cx),
        // T-0351: the rail's History covers the terminals and closes the panel.
        Shot::WorkspaceHistory => dashboard.update(cx, |dashboard, cx| {
            dashboard.open(REVIEWED, cx);
            dashboard.show_view(DetailsView::History, cx);
        }),
        // T-0183: the panel closed, its rail still at the right edge.
        Shot::RailClosedPanel => dashboard.update(cx, |dashboard, cx| {
            dashboard.open(REVIEWED, cx);
            dashboard.set_details_open(false, cx);
        }),
        // T-0183: Changes over the terminals with the panel closed: main has the whole screen.
        Shot::ChangesOverMain | Shot::DiffBlame => dashboard.update(cx, |dashboard, cx| {
            dashboard.open_changes(REVIEWED, false, cx);
            dashboard.set_details_open(false, cx);
        }),
        _ => {}
    }
}

/// The drawer, then the task's row focused, then its menu, each a frame after the other.
pub(super) fn row_menu(root: &mut Root, window: &mut Window, cx: &mut gpui::Context<Root>) {
    root.set_drawer(true, window, cx);
    let tree = root.sidebar().read(cx).tree().clone();
    window.on_next_frame(move |window, cx| {
        tree.update(cx, |tree, cx| tree.focus_task(TASK, window, cx));
        window.on_next_frame(|window, cx| window.dispatch_action(Box::new(OpenRowMenu), cx));
    });
}

/// Remove finished workspaces of the site. The sidebar is a closed drawer here, so its tree has
/// no rows to take: the rows of its "N finished" fold are picked as `workspace_groups` does.
fn clear_finished(dashboard: &Entity<Dashboard>, window: &mut Window, cx: &mut App) {
    let data = &dashboard.read(cx).data;
    let Some(repo) = data.repos.iter().find(|repo| repo.id == SITE) else {
        return;
    };
    let in_fold = |task: &&Arc<Task>| {
        task.repo.as_deref() == Some(SITE)
            && task.state.is_finished()
            && task.workspace.is_some()
            && task.parent_id.is_none()
            && !PINNED.contains(&task.id.as_str())
    };
    let finished: Vec<_> = data.tasks.iter().filter(in_fold).cloned().collect();
    remove_finished::open(dashboard, repo.name.clone(), &finished, window, cx);
}

/// The drawer, then the first project's menu, once the drawer has laid the tree out.
fn project_menu(root: &mut Root, window: &mut Window, cx: &mut gpui::Context<Root>) {
    root.set_drawer(true, window, cx);
    let tree = root.sidebar().read(cx).tree().clone();
    let repos = &root.dashboard().read(cx).data.repos;
    let first = repos.first().map(|repo| repo.id.clone());
    after_frames(3, window, move |window, cx| {
        let at = point(px(200.), px(120.));
        if let Some(id) = first {
            tree.update(cx, |tree, cx| tree.open_project_menu(&id, at, window, cx));
        }
    });
}

/// The sort menu, opened just under the Workspaces header so its sort button stays in view.
fn sort_menu(root: &mut Root, window: &mut Window, cx: &mut gpui::Context<Root>) {
    root.set_drawer(true, window, cx);
    let dashboard = root.dashboard().clone();
    after_frames(3, window, move |window, cx| {
        open_sort_menu(&dashboard, point(px(220.), px(166.)), window, cx);
    });
}

/// The Start a task dialog's Branch from menu with its Remote branches submenu open. Each step
/// waits a frame: the dialog reads the branches, the menu lists them, then the keys of the menu
/// pick its last entry (Remote branches) and open it.
fn branch_menu(dashboard: &gpui::Entity<Dashboard>, window: &mut Window, cx: &mut App) {
    let dialog = new_workspace_dialog::open_with(dashboard, None, None, &[], window, cx);
    after_frames(2, window, move |window, cx| {
        let size = window.viewport_size();
        let at = point(size.width * 0.5, size.height * 0.5);
        if let Some(dialog) = dialog {
            dialog.update(cx, |dialog, cx| dialog.open_branch_menu(at, window, cx));
        }
    });
    after_frames(3, window, |window, cx| {
        menu_key("menu::SelectLast", window, cx)
    });
    after_frames(4, window, |window, cx| {
        menu_key("menu::SelectChild", window, cx)
    });
}

fn after_frames(
    frames: usize,
    window: &mut Window,
    step: impl FnOnce(&mut Window, &mut App) + 'static,
) {
    window.on_next_frame(move |window, cx| {
        if frames <= 1 {
            step(window, cx);
        } else {
            after_frames(frames - 1, window, step);
        }
    });
}

/// What a key does in the open menu: `MenuLayer` dispatches the same actions.
pub(super) fn menu_key(name: &str, window: &mut Window, cx: &mut App) {
    if let Ok(action) = cx.build_action(name, None) {
        window.dispatch_action(action, cx);
    }
}

/// The task's workspace on its Changes tab.
pub(super) fn changes(dashboard: &gpui::Entity<Dashboard>, id: &str, cx: &mut App) {
    dashboard.update(cx, |dashboard, cx| dashboard.open_changes(id, false, cx));
}

pub(crate) fn open(dashboard: &gpui::Entity<Dashboard>, id: &str, cx: &mut App) {
    dashboard.update(cx, |dashboard, cx| dashboard.open(id, cx));
}

/// The task's workspace with its panel on Progress.
pub(super) fn progress(dashboard: &gpui::Entity<Dashboard>, id: &str, cx: &mut App) {
    dashboard.update(cx, |dashboard, cx| {
        dashboard.open(id, cx);
        dashboard.show_progress(id, cx);
    });
}

/// The task's workspace with its panel on Details.
pub(super) fn details(dashboard: &gpui::Entity<Dashboard>, id: &str, cx: &mut App) {
    dashboard.update(cx, |dashboard, cx| {
        dashboard.open(id, cx);
        dashboard.set_details_view(DetailsView::Details, cx);
        dashboard.set_details_open(true, cx);
    });
}

/// A table row clicked: selected, with its panel open on Details.
fn choose(root: &mut Root, id: &str, window: &mut Window, cx: &mut gpui::Context<Root>) {
    select(root, id, window, cx);
    root.dashboard()
        .update(cx, |dashboard, cx| dashboard.choose(id, cx));
}

/// What needs the panel or the diff drawn first: the Send back dialog, the "..." menu, the
/// Tries section, a change of the diff, Ask agent, Rollback, a card's evidence.
fn panel_step(shot: Shot, root: &mut Root, window: &mut Window, cx: &mut gpui::Context<Root>) {
    let panel = root.details_panel().clone();
    match shot {
        Shot::SendBack => {
            let dialog = panel.update(cx, |panel, cx| panel.send_back_waiting(window, cx));
            if let Some(dialog) = dialog {
                dialog.update(cx, |dialog, cx| {
                    dialog.set_reason(SEND_BACK_REASON, window, cx)
                });
            }
        }
        Shot::DetailsMoreMenu => panel.update(cx, |panel, cx| panel.open_more_menu(window, cx)),
        Shot::CompareTries => panel.update(cx, |panel, cx| panel.center_on(TRIES_PART, cx)),
        Shot::StageEvidence => {
            panel.update(cx, |panel, cx| panel.open_evidence(EVIDENCE_STAGE, cx))
        }
        Shot::WorkspaceChangesDiff
        | Shot::WorkspaceChangesAsk
        | Shot::WorkspaceChangesComments
        | Shot::WorkspaceChangesBranch
        | Shot::Rollback
        | Shot::DiffFind
        | Shot::DiffBlame => {
            let changes = root.workspace_view().read(cx).changes_view().clone();
            changes.update(cx, |changes, cx| match shot {
                Shot::WorkspaceChangesDiff => changes.shot_change(CHANGED_FILE, 2, window, cx),
                Shot::WorkspaceChangesAsk => {
                    changes.shot_ask(ASKED_LINES.0, ASKED_LINES.1, window, cx)
                }
                Shot::WorkspaceChangesComments => changes.shot_comments(CHANGED_FILE, cx),
                Shot::WorkspaceChangesBranch => changes.set_scope(ChangeScope::Branch, cx),
                Shot::DiffFind => changes.shot_find(CHANGED_FILE, FOUND_IN_DIFF, window, cx),
                Shot::DiffBlame => changes.shot_blame(CHANGED_FILE, cx),
                _ => changes.shot_rollback(window, cx),
            });
        }
        _ => {}
    }
}

/// Waits until every blurred text has its picture: they render in the background, and a shot
/// taken before shows the soft bars. The first check comes after the rows drew once.
async fn wait_for_blur(cx: &mut AsyncApp) {
    cx.background_executor().timer(SETTLE).await;
    for _ in 0..PARSE_TRIES {
        cx.background_executor().timer(PARSE_POLL).await;
        if !cx.update(|cx| blur_bar::pictures_pending(cx)) {
            return;
        }
    }
    eprintln!("shot: the blurred texts have no picture in time");
}

/// Waits until the Changes tab draws `path` with its language parsed. `with_base`: the last
/// commit's side of the diff too.
pub(super) async fn wait_for_parse(
    handle: WindowHandle<Root>,
    path: &str,
    with_base: bool,
    cx: &mut AsyncApp,
) {
    for _ in 0..PARSE_TRIES {
        let parsed = handle.update(cx, |root, _, cx| {
            let changes = root.workspace_view().read(cx).changes_view().clone();
            let changes = changes.read(cx);
            if with_base {
                changes.shot_base_parsed(path, cx)
            } else {
                changes.shot_parsed(path, cx)
            }
        });
        if !matches!(parsed, Ok(false)) {
            return;
        }
        cx.background_executor().timer(PARSE_POLL).await;
    }
    eprintln!("shot: {path} was not parsed in time");
}

/// Mod+F in Terminal 1 of the task, and the term typed.
pub(super) fn find_in_pane(task_id: &str, window: &mut Window, cx: &mut App) {
    let key = terminal_key(task_id, "1");
    let Some(terminal) = TerminalCache::cached(&key, cx) else {
        eprintln!("shot: Terminal 1 of {task_id} is not on screen");
        return;
    };
    let focus = terminal.read(cx).view.focus_handle(cx);
    window.focus(&focus, cx);
    window.dispatch_action(Box::new(FindInTerminal), cx);
    let term = FOUND.to_string();
    window.on_next_frame(move |window, cx| {
        if let Some(find) = TerminalCache::find(&key, cx) {
            find.update(cx, |find, cx| find.set_term(&term, window, cx));
        }
    });
}

/// Selects the task in the table and gives the table the focus, as a click does.
fn select(root: &mut Root, id: &str, window: &mut Window, cx: &mut gpui::Context<Root>) {
    root.dashboard().update(cx, |dashboard, cx| {
        dashboard.select(Some(id.to_string()), cx)
    });
    let table = root.task_view().read(cx).table().clone();
    let focus = table.read(cx).focus_handle(cx);
    window.focus(&focus, cx);
}

/// The toast of a new workspace that is ready, made by the app's own rule (`onPrepared`). The
/// same text again replaces the toast, so one shows.
async fn keep_toast(handle: WindowHandle<Root>, cx: &mut AsyncApp) {
    loop {
        let shown = handle.update(cx, |root, _, cx| {
            root.dashboard().update(cx, |dashboard, cx| {
                let ready = dashboard.data.prepared(READY, None);
                dashboard.toast(&ready.text, ready.tone, None, cx);
            })
        });
        if shown.is_err() {
            return;
        }
        cx.background_executor().timer(TOAST_AGAIN).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_board_and_progress_shots_leave_the_table() {
        for shot in Shot::ALL {
            let layout = match shot {
                Shot::TasksBoard | Shot::BoardHoverCard | Shot::BoardMore | Shot::BoardScrolled => {
                    Layout::Board
                }
                Shot::TasksProgress => Layout::Progress,
                _ => Layout::Table,
            };
            assert_eq!(view_of(shot).layout, layout, "{}", shot.name());
            assert_eq!(view_of(shot).pinned, vec!["T-0141".to_string()]);
        }
    }

    #[test]
    fn the_shots_name_tasks_the_fake_has() {
        let fake = fake_daemon::FakeDaemon::default();
        for id in [TASK, REMOVED] {
            assert!(fake.list_events(id).is_ok());
            assert!(fake.graph(id, false).is_ok());
        }
        for id in [RUNNING, ASKING, REVIEWED, PLAN_GATE, PLAN_FAILED] {
            assert!(fake.list_terminals(id).is_ok(), "{id}");
            assert!(fake.graph(id, false).is_ok(), "{id}");
        }
        let tasks = fake.tasks();
        let task = |id: &str| tasks.iter().find(|task| task.id == id).cloned().unwrap();
        assert!(task(NO_WORKSPACE).workspace.is_none());
        assert!(
            task(A_TRY)
                .labels
                .iter()
                .any(|label| label == "tries-t-0135")
        );
        assert!(task(FINISHED).workspace.is_some());
        assert_eq!(fake.ended_shells(FINISHED).unwrap().len(), 5);
        assert!(fake.list_terminals(REMOVED).is_ok());
        assert!(fake.list_changes(REMOVED, false).unwrap().is_empty());
        assert!(fake.list_changes(CLEAN, false).unwrap().is_empty());
        let reviewed = fake.list_changes(REVIEWED, false).unwrap();
        assert!(reviewed.iter().any(|entry| entry.path == CHANGED_FILE));
        assert!(fake.file_diff(REVIEWED, CHANGED_FILE).is_ok());
        assert!(!fake.graph(REVIEWED, false).unwrap().commits.is_empty());
        let image = fake.list_changes(IMAGE, false).unwrap();
        assert!(image.iter().any(|entry| entry.path.ends_with(".png")));
    }
}
