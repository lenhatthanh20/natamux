//! Workflow test T20 (plan 7.5): Start a task in a project whose commands wait for approval goes
//! on after Not now and after Approve; a 409 on Approve shows the changed commands; a dialog
//! closed while its upload is read still opens the task; the Tab ring follows what the dialog
//! shows; and its selects open their menus over it.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;

use gpui::{
    ClipboardItem, DismissEvent, Entity, Focusable, Image, ImageFormat, TestAppContext,
    VisualTestContext, point, px,
};
use natamux_proto::tasks::task::Task;

use super::{NewWorkspaceDialog, Pick, open_with};
use crate::app::dashboard::Dashboard;
use crate::app::fake_daemon;
use crate::app::test_driver::{activate, paste, press, text_of, type_text};
use crate::app::test_views::{self, PROJECT};
use crate::components::dialog::{DialogLayer, DialogView};
use crate::components::menu::MenuLayer;
use crate::projects::repo_trust_dialog::RepoTrustDialog;
use crate::projects::repo_trust_dialog::rules::CHANGED;
use crate::workspaces::new_workspace_rules::FileData;

const TITLE: &str = "Fix the login redirect";

/// The dialog in the fake's project, once it read the project's branches, settings and skills.
fn open_dialog(
    dashboard: &Entity<Dashboard>,
    cx: &mut VisualTestContext,
) -> Entity<NewWorkspaceDialog> {
    let dialog = cx.update(|window, cx| {
        open_with(dashboard, Some(PROJECT.into()), None, &[], window, cx)
            .expect("the dialog opened")
    });
    cx.run_until_parked();
    dialog
}

fn started(dashboard: &Entity<Dashboard>, cx: &mut VisualTestContext) -> Vec<Task> {
    dashboard.read_with(cx, |dashboard, _| {
        let tasks = dashboard.data.tasks.iter();
        let started = tasks.filter(|task| task.title == TITLE);
        started.map(|task| Task::clone(task)).collect()
    })
}

fn trust_dialog(cx: &mut VisualTestContext) -> Option<Entity<RepoTrustDialog>> {
    let top = cx.update(|_, cx| DialogLayer::top_view(cx))?;
    top.downcast::<RepoTrustDialog>().ok()
}

fn is_open(cx: &mut VisualTestContext) -> bool {
    cx.update(|_, cx| DialogLayer::is_open(cx))
}

fn trusted() -> bool {
    let view = fake_daemon::shared().repo_trust(PROJECT, None);
    view.expect("the project").trusted
}

/// Opens the dialog in the untrusted project, types the title and presses Mod+Enter: the trust
/// dialog opens over it.
fn start_untrusted(dashboard: &Entity<Dashboard>, cx: &mut VisualTestContext) {
    fake_daemon::shared().distrust_repo(PROJECT);
    open_dialog(dashboard, cx);
    type_text(cx, TITLE);
    press(cx, "mod-enter");
    assert!(trust_dialog(cx).is_some(), "the trust dialog did not open");
    assert!(started(dashboard, cx).is_empty());
}

/// The task started once, it is open in main, and every dialog closed.
fn started_once(dashboard: &Entity<Dashboard>, cx: &mut VisualTestContext) {
    let tasks = started(dashboard, cx);
    assert_eq!(tasks.len(), 1, "{tasks:?}");
    let open = dashboard.read_with(cx, |dashboard, _| dashboard.open_task.clone());
    assert_eq!(open.as_deref(), Some(tasks[0].id.as_str()));
    assert!(!is_open(cx));
}

#[gpui::test]
fn t20_not_now_in_the_trust_dialog_still_starts_the_task(cx: &mut TestAppContext) {
    let (_, dashboard, cx) = test_views::init_opener(cx);
    start_untrusted(&dashboard, cx);
    // Not now has the first focus.
    activate(cx);
    cx.run_until_parked();
    started_once(&dashboard, cx);
    assert!(!trusted());
}

#[gpui::test]
fn t20_approve_in_the_trust_dialog_starts_the_task(cx: &mut TestAppContext) {
    let (_, dashboard, cx) = test_views::init_opener(cx);
    start_untrusted(&dashboard, cx);
    press(cx, "tab");
    activate(cx);
    cx.run_until_parked();
    started_once(&dashboard, cx);
    assert!(trusted());
}

#[gpui::test]
fn t20_a_409_on_approve_shows_the_changed_commands(cx: &mut TestAppContext) {
    let (_, dashboard, cx) = test_views::init_opener(cx);
    start_untrusted(&dashboard, cx);
    let trust = trust_dialog(cx).expect("open");
    let before = trust.read_with(cx, |trust, _| trust.shown().0.clone());
    fake_daemon::shared().change_repo_commands(PROJECT);
    press(cx, "mod-enter");
    let (view, error) = trust.read_with(cx, |trust, _| {
        let (view, error) = trust.shown();
        (view.clone(), error.map(str::to_owned))
    });
    assert_eq!(error.as_deref(), Some(CHANGED));
    assert_ne!(view.hash, before.hash);
    assert_eq!(view.commands.len(), before.commands.len() + 1);
    assert!(trust_dialog(cx).is_some());
    assert!(started(&dashboard, cx).is_empty());
    assert!(!trusted());
    // The new commands, approved, let the start go on.
    press(cx, "mod-enter");
    started_once(&dashboard, cx);
    assert!(trusted());
}

/// macOS deletes a dragged screenshot thumbnail soon after the drop, so the dialog holds it.
#[gpui::test]
fn a_dropped_screenshot_thumbnail_is_read_at_once(cx: &mut TestAppContext) {
    let (_, dashboard, cx) = test_views::init_opener(cx);
    let dialog = open_dialog(&dashboard, cx);
    let root = std::env::temp_dir().join(format!("natamux-drag-ui-{}", std::process::id()));
    let folder = root.join("TemporaryItems/NSIRD_screencaptureui_test");
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("Screenshot.png");
    std::fs::write(&file, "hello").unwrap();
    dialog.update(cx, |dialog, cx| dialog.add_paths(vec![file], cx));
    // Gone before the background read of the sizes ran.
    std::fs::remove_dir_all(&root).unwrap();
    cx.run_until_parked();
    let files = dialog.read_with(cx, |dialog, _| dialog.files.clone());
    assert_eq!(files.len(), 1, "{files:?}");
    assert_eq!(files[0].name, "Screenshot.png");
    assert_eq!(files[0].size, 5);
    assert_eq!(files[0].data, FileData::Pasted(b"hello".as_slice().into()));
}

#[gpui::test]
fn t20_a_dialog_closed_while_the_upload_is_read_still_opens_the_task(cx: &mut TestAppContext) {
    let (_, dashboard, cx) = test_views::init_opener(cx);
    let dialog = open_dialog(&dashboard, cx);
    type_text(cx, TITLE);
    let file = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml"));
    dialog.update(cx, |dialog, cx| dialog.add_paths(vec![file], cx));
    cx.run_until_parked();
    assert_eq!(dialog.read_with(cx, |dialog, _| dialog.files.len()), 1);
    // What Start does once the trust check is done; the close button emits DismissEvent before
    // the upload task ran.
    dialog.update(cx, |dialog, cx| {
        dialog.start(cx);
        cx.emit(DismissEvent);
    });
    assert!(!is_open(cx));
    assert!(started(&dashboard, cx).is_empty());
    cx.run_until_parked();
    started_once(&dashboard, cx);
}

/// The ring, each stop named by its part.
fn ring_names(dialog: &Entity<NewWorkspaceDialog>, cx: &mut VisualTestContext) -> Vec<String> {
    dialog.read_with(cx, |dialog, cx| {
        let stops = &dialog.stops;
        let parts = [
            ("title", dialog.title.focus_handle(cx)),
            ("labels", dialog.labels.read(cx).focus_handle(cx)),
            ("source", stops.source.clone()),
            ("skill", stops.skill.clone()),
            ("notes", dialog.notes.focus_handle(cx)),
            ("reference", dialog.reference.focus_handle(cx)),
            ("files", stops.files.clone()),
            ("project", stops.project.clone()),
            ("worktree", stops.worktree.clone()),
            ("branch", stops.branch.clone()),
            ("branch name", dialog.branch_name.focus_handle(cx)),
            ("reset", stops.reset.clone()),
            ("agent", stops.agent.clone()),
            ("flow", stops.flow.clone()),
            ("model", dialog.model.focus_handle(cx)),
            ("cancel", stops.cancel.clone()),
            ("submit", stops.submit.clone()),
        ];
        dialog
            .tab_ring(cx)
            .iter()
            .map(|stop| {
                let part = parts.iter().find(|(_, handle)| handle == stop);
                part.map_or("unnamed", |(name, _)| *name).to_string()
            })
            .collect()
    })
}

#[gpui::test]
fn t20_the_tab_ring_follows_what_the_dialog_shows(cx: &mut TestAppContext) {
    let (_, dashboard, cx) = test_views::init_opener(cx);
    // Before the project's reads come back.
    let dialog = cx.update(|window, cx| {
        open_with(&dashboard, Some(PROJECT.into()), None, &[], window, cx)
            .expect("the dialog opened")
    });
    let mut seen = vec![format!("opened: {:?}", ring_names(&dialog, cx))];
    cx.run_until_parked();
    seen.push(format!("read: {:?}", ring_names(&dialog, cx)));
    dialog.update(cx, |dialog, cx| {
        dialog.picked_source = "skill:".into();
        cx.notify();
    });
    cx.run_until_parked();
    seen.push(format!("agent skill: {:?}", ring_names(&dialog, cx)));
    assert_eq!(
        seen,
        [
            "opened: [\"title\", \"labels\", \"notes\", \"files\", \"project\", \
             \"worktree\", \"branch name\", \"agent\", \"flow\", \"model\", \"cancel\", \
             \"submit\"]",
            "read: [\"title\", \"labels\", \"source\", \"notes\", \"files\", \"project\", \
             \"worktree\", \"branch\", \"branch name\", \"agent\", \"flow\", \"model\", \
             \"cancel\", \"submit\"]",
            "agent skill: [\"title\", \"labels\", \"source\", \"skill\", \"reference\", \
             \"files\", \"project\", \"worktree\", \"branch\", \"branch name\", \"agent\", \
             \"flow\", \"model\", \"cancel\", \"submit\"]",
        ]
    );
    // Tab follows the ring as it is now.
    let ring = dialog.read_with(cx, |dialog, cx| dialog.tab_ring(cx));
    cx.update(|window, cx| window.focus(&ring[0], cx));
    cx.run_until_parked();
    let mut wrong = Vec::new();
    for (step, want) in ring.iter().enumerate().skip(1) {
        press(cx, "tab");
        if !cx.update(|window, _| want.is_focused(window)) {
            wrong.push(format!("Tab {step} missed its stop"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// What a pick changed in the dialog, as a text.
fn picked(dialog: &Entity<NewWorkspaceDialog>, pick: Pick, cx: &mut VisualTestContext) -> String {
    dialog.read_with(cx, |dialog, _| match pick {
        Pick::Source => dialog.picked_source.clone(),
        Pick::Skill => dialog.skill.clone(),
        Pick::Project => dialog.picked_repo.clone(),
        Pick::Branch => dialog.base.clone(),
        Pick::Agent => dialog.agent.clone(),
    })
}

/// The stop of each select, where the menu gives the focus back.
fn stop_of(
    dialog: &Entity<NewWorkspaceDialog>,
    pick: Pick,
    cx: &mut VisualTestContext,
) -> gpui::FocusHandle {
    dialog.read_with(cx, |dialog, _| {
        let stops = &dialog.stops;
        match pick {
            Pick::Source => stops.source.clone(),
            Pick::Skill => stops.skill.clone(),
            Pick::Project => stops.project.clone(),
            Pick::Branch => stops.branch.clone(),
            Pick::Agent => stops.agent.clone(),
        }
    })
}

fn open_menu(dialog: &Entity<NewWorkspaceDialog>, pick: Pick, cx: &mut VisualTestContext) {
    let stop = stop_of(dialog, pick, cx);
    cx.update(|window, cx| window.focus(&stop, cx));
    dialog.update_in(cx, |dialog, window, cx| {
        dialog.open_menu(pick, point(px(200.), px(200.)), window, cx)
    });
    cx.run_until_parked();
}

/// Menus over the dialog (T23): Esc closes the menu and leaves the dialog, with the focus back
/// on the select; a menu opens with the checked option picked (else the first), so Down then
/// Enter picks the one after it.
#[gpui::test]
fn t20_the_selects_open_their_menus_over_the_dialog(cx: &mut TestAppContext) {
    let (_, dashboard, cx) = test_views::init_opener(cx);
    let dialog = open_dialog(&dashboard, cx);
    dialog.update(cx, |dialog, cx| {
        dialog.picked_source = "skill:".into();
        cx.notify();
    });
    cx.run_until_parked();
    let mut seen = Vec::new();
    for pick in [
        Pick::Source,
        Pick::Skill,
        Pick::Project,
        Pick::Branch,
        Pick::Agent,
    ] {
        open_menu(&dialog, pick, cx);
        let opened = cx.update(|_, cx| MenuLayer::open_menu(cx)).is_some();
        press(cx, "escape");
        let stop = stop_of(&dialog, pick, cx);
        let back = cx.update(|window, _| stop.is_focused(window));
        let closed = cx.update(|_, cx| MenuLayer::open_menu(cx)).is_none();
        let dialog_open = is_open(cx);
        open_menu(&dialog, pick, cx);
        press(cx, "down enter");
        seen.push(format!(
            "{pick:?}: opened {opened}, esc closed {closed}, dialog {dialog_open}, focus back \
             {back}; down enter {:?}",
            picked(&dialog, pick, cx)
        ));
        // A pick of Source may change the ring; keep the agent skill shown.
        dialog.update(cx, |dialog, cx| {
            dialog.picked_source = "skill:".into();
            cx.notify();
        });
        cx.run_until_parked();
    }
    assert!(is_open(cx));
    assert_eq!(
        seen,
        [
            "Source: opened true, esc closed true, dialog true, focus back true; down enter \
             \"manual\"",
            "Skill: opened true, esc closed true, dialog true, focus back true; down enter \
             \"natamux-stage-check\"",
            "Project: opened true, esc closed true, dialog true, focus back true; down enter \
             \"natamux-site\"",
            "Branch: opened true, esc closed true, dialog true, focus back true; down enter \
             \"dev\"",
            "Agent: opened true, esc closed true, dialog true, focus back true; down enter \
             \"codex\"",
        ]
    );
}

/// Flow is a segmented control since main's Start a task redesign (#629; it was a select): Right and Left on its stop
/// pick Single agent and Full flow, and the dialog stays open.
#[gpui::test]
fn t20_the_flow_control_takes_the_arrows(cx: &mut TestAppContext) {
    let (_, dashboard, cx) = test_views::init_opener(cx);
    let dialog = open_dialog(&dashboard, cx);
    let flow = dialog.read_with(cx, |dialog, _| dialog.stops.flow.clone());
    cx.update(|window, cx| window.focus(&flow, cx));
    cx.run_until_parked();
    let single = |cx: &mut VisualTestContext| dialog.read_with(cx, |dialog, _| dialog.single_agent);
    let mut seen = vec![single(cx)];
    press(cx, "right");
    seen.push(single(cx));
    press(cx, "left");
    seen.push(single(cx));
    assert_eq!(seen, [false, true, false]);
    assert!(is_open(cx));
    assert!(cx.update(|window, _| flow.is_focused(window)));
}

/// Labels typed in the dialog reach the new task, with the worktree switch on and off.
#[gpui::test]
fn t20_the_labels_typed_reach_the_new_task(cx: &mut TestAppContext) {
    let (_, dashboard, cx) = test_views::init_opener(cx);
    let mut seen = Vec::new();
    for worktree in [true, false] {
        let dialog = open_dialog(&dashboard, cx);
        dialog.update(cx, |dialog, cx| {
            dialog.worktree = worktree;
            cx.notify();
        });
        let title = format!("Labelled, worktree {worktree}");
        type_text(cx, &title);
        press(cx, "tab");
        type_text(cx, "bug,");
        type_text(cx, "UI");
        press(cx, "mod-enter");
        cx.run_until_parked();
        let labels = dashboard.read_with(cx, |dashboard, _| {
            let tasks = &dashboard.data.tasks;
            let task = tasks.iter().find(|task| task.title == title);
            task.map(|task| task.labels.clone())
        });
        seen.push(labels);
    }
    let want = Some(vec!["bug".to_string(), "ui".to_string()]);
    assert_eq!(seen, [want.clone(), want]);
}

/// Regression (T-0472 F10, M1): a typed label over the limit stops Mod+Enter; the text stays
/// and the error shows.
#[gpui::test]
fn t20_a_typed_label_over_the_limit_blocks_the_start(cx: &mut TestAppContext) {
    let (_, dashboard, cx) = test_views::init_opener(cx);
    let dialog = open_dialog(&dashboard, cx);
    type_text(cx, TITLE);
    press(cx, "tab");
    let long = "x".repeat(30);
    type_text(cx, &long);
    press(cx, "mod-enter");
    cx.run_until_parked();
    assert!(started(&dashboard, cx).is_empty());
    assert!(trust_dialog(cx).is_none());
    assert!(is_open(cx));
    let picker = dialog.read_with(cx, |dialog, _| dialog.labels.clone());
    let typed = picker.read_with(cx, |picker, cx| picker.input_box().text(cx));
    assert_eq!(typed, long);
    assert!(picker.read_with(cx, |picker, _| picker.error().is_some()));
}

#[gpui::test]
fn t20_opens_with_the_labels_it_is_given(cx: &mut TestAppContext) {
    let (_, dashboard, cx) = test_views::init_opener(cx);
    let labels = ["bug".to_string()];
    let dialog = cx.update(|window, cx| {
        open_with(&dashboard, None, None, &labels, window, cx).expect("the dialog opened")
    });
    let picked = dialog.read_with(cx, |dialog, cx| dialog.labels.read(cx).labels(cx));
    assert_eq!(picked, ["bug"]);
}

/// T-0473 manual test M1.3: Esc with the label list open closes only the list; the next Esc
/// closes the dialog.
#[gpui::test]
fn t20_esc_in_the_labels_field_closes_the_list_first(cx: &mut TestAppContext) {
    let (_, dashboard, cx) = test_views::init_opener(cx);
    let dialog = open_dialog(&dashboard, cx);
    press(cx, "tab");
    type_text(cx, "b");
    let picker = dialog.read_with(cx, |dialog, _| dialog.labels.clone());
    let shown = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| picker.read(cx).list_visible(window, cx))
    };
    assert!(shown(cx));
    press(cx, "escape");
    cx.run_until_parked();
    assert!(!shown(cx));
    assert!(is_open(cx));
    press(cx, "escape");
    cx.run_until_parked();
    assert!(!is_open(cx));
}

/// T-0515 M29: an image pasted into a box of the dialog is attached; text still goes to the box.
#[gpui::test]
fn a_pasted_image_becomes_an_attachment(cx: &mut TestAppContext) {
    let (_, dashboard, cx) = test_views::init_opener(cx);
    let dialog = open_dialog(&dashboard, cx);
    let image = Image::from_bytes(ImageFormat::Png, b"hello".to_vec());
    cx.write_to_clipboard(ClipboardItem::new_image(&image));
    press(cx, "mod-v");
    let files = dialog.read_with(cx, |dialog, _| dialog.files.clone());
    assert_eq!(files.len(), 1, "{files:?}");
    assert_eq!(files[0].name, "pasted-image.png");
    assert_eq!(files[0].data, FileData::Pasted(b"hello".as_slice().into()));
    paste(cx, "Lake");
    let title = dialog.read_with(cx, |dialog, _| dialog.title.clone());
    assert_eq!(text_of(&title, cx), "Lake");
    assert_eq!(dialog.read_with(cx, |dialog, _| dialog.files.len()), 1);
}

#[test]
fn the_title_box_matches_the_labels_box() {
    // T-0493: the Title input was 24 px, radius 5; the Labels box is 32 px, radius 6.
    let source = include_str!("new_workspace_fields.rs");
    for part in [".height(FIELD_HEIGHT)", ".radius(FIELD_RADIUS)"] {
        assert!(source.contains(part), "the Title input lacks {part}");
    }
}
