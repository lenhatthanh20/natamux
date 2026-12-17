//! The label popover (T-0466 acceptance 4 and 6) on the fake daemon: each change saves at once, a
//! comma adds what was typed, a swatch sets the colour of a label on every task, and Reset clears
//! it.

use gpui::{AppContext as _, Entity, TestAppContext, VisualTestContext};
use natamux_proto::tasks::task::Task;

use crate::app::dashboard::Dashboard;
use crate::app::fake_daemon;
use crate::app::test_driver::{click_on, press, type_text};
use crate::app::test_views;
use crate::components::label_colors::label_index;
use crate::components::popup_layer::PopupLayer;

/// A task of the fake with the labels `implement` and `ui`.
const TASK: &str = "T-0146";

fn task(dashboard: &Entity<Dashboard>, cx: &mut VisualTestContext) -> Task {
    dashboard.read_with(cx, |dashboard, _| {
        dashboard.data.task(TASK).cloned().expect("the task")
    })
}

fn open_popover(dashboard: &Entity<Dashboard>, cx: &mut VisualTestContext) {
    let task = task(dashboard, cx);
    cx.update(|window, cx| super::open(dashboard, &task, window, cx));
    cx.run_until_parked();
    assert!(cx.update(|_, cx| PopupLayer::is_open(cx)));
}

#[gpui::test]
fn each_change_in_the_popover_saves_at_once(cx: &mut TestAppContext) {
    let (_, dashboard, cx) = test_views::init_opener(cx);
    open_popover(&dashboard, cx);
    type_text(cx, "Hotfix");
    press(cx, "enter");
    assert_eq!(task(&dashboard, cx).labels, ["implement", "ui", "hotfix"]);
    press(cx, "backspace");
    assert_eq!(task(&dashboard, cx).labels, ["implement", "ui"]);
    type_text(cx, "perf, Docs,");
    cx.run_until_parked();
    assert_eq!(
        task(&dashboard, cx).labels,
        ["implement", "ui", "perf", "docs"]
    );
    click_on(cx, "LABEL_REMOVE-ui");
    cx.run_until_parked();
    assert_eq!(task(&dashboard, cx).labels, ["implement", "perf", "docs"]);
}

#[gpui::test]
fn a_swatch_colours_the_label_everywhere_and_reset_clears_it(cx: &mut TestAppContext) {
    let (_, dashboard, cx) = test_views::init_opener(cx);
    let index =
        |name: &'static str, cx: &mut VisualTestContext| cx.update(|_, cx| label_index(name, cx));
    let stored = |cx: &mut VisualTestContext| {
        dashboard.read_with(cx, |dashboard, _| dashboard.view().label_colors.clone())
    };
    let default = index("ui", cx);
    let other = if default == 3 { 4 } else { 3 };
    let swatch = if other == 3 {
        "LABEL_SWATCH-3"
    } else {
        "LABEL_SWATCH-4"
    };
    open_popover(&dashboard, cx);
    // `implement` is the first chip, so the colour row starts on it; a click picks `ui`.
    click_on(cx, "LABEL_CHIP-ui");
    cx.run_until_parked();
    click_on(cx, swatch);
    cx.run_until_parked();
    assert_eq!(index("ui", cx), other);
    assert_eq!(stored(cx).get("ui").copied(), Some(other));
    assert_eq!(index("implement", cx), 0);
    click_on(cx, "LABEL_COLOUR_RESET");
    cx.run_until_parked();
    assert_eq!(index("ui", cx), default);
    assert!(stored(cx).is_empty());
}

#[gpui::test]
fn a_failed_save_puts_the_chips_back_to_the_stored_labels(cx: &mut TestAppContext) {
    let (_, dashboard, cx) = test_views::init_opener(cx);
    open_popover(&dashboard, cx);
    let stored = task(&dashboard, cx).labels;
    fake_daemon::shared().fail_next("update_task");
    type_text(cx, "Hotfix");
    press(cx, "enter");
    cx.run_until_parked();
    let picker = cx
        .update(|_, cx| PopupLayer::top_view(cx))
        .and_then(|view| view.downcast::<super::LabelPicker>().ok())
        .expect("the popover is open");
    assert_eq!(
        picker.read_with(cx, |picker, _| picker.labels.clone()),
        stored
    );
    assert_eq!(task(&dashboard, cx).labels, stored);
}

/// Regression (T-0472 F10): a typed label over the limits was dropped without a word when the
/// dialog or the form saved. `checked_labels` gives the error instead; empty text is fine.
#[gpui::test]
fn checked_labels_refuses_typed_text_that_cannot_be_a_label(cx: &mut TestAppContext) {
    let (_, dashboard, cx) = test_views::init_opener(cx);
    let ten: Vec<String> = (0..10).map(|n| format!("l{n}")).collect();
    let picker = |labels: &[String], cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            cx.new(|cx| super::LabelPicker::new(dashboard.clone(), labels, None, window, cx))
        })
    };
    let checked = |picker: &Entity<super::LabelPicker>, typed: &str, cx: &mut VisualTestContext| {
        let input = picker.read_with(cx, |picker, _| picker.input_box().clone());
        cx.update(|window, cx| input.set_text(typed, window, cx));
        cx.run_until_parked();
        picker.read_with(cx, |picker, cx| picker.checked_labels(cx))
    };
    let one = picker(&["bug".to_string()], cx);
    let long = "x".repeat(25);
    assert!(checked(&one, &long, cx).is_err());
    assert_eq!(checked(&one, "", cx), Ok(vec!["bug".to_string()]));
    assert_eq!(checked(&one, "  ", cx), Ok(vec!["bug".to_string()]));
    assert_eq!(
        checked(&one, "UI", cx),
        Ok(vec!["bug".to_string(), "ui".to_string()])
    );
    let full = picker(&ten, cx);
    assert!(checked(&full, "eleventh", cx).is_err());
    assert_eq!(checked(&full, "l3", cx), Ok(ten.clone()));
}
