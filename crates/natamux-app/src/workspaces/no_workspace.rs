//! A task with no workspace (docs/ui-spec.md 4.19 and 4.29, `features/workspaces/NoWorkspace.tsx`):
//! the empty state, "Branch from", Create workspace and Start agent; while the daemon makes the
//! workspace, its step.

use std::rc::Rc;

use gpui::{ClickEvent, FontWeight};
use natamux_proto::projects::repo::BranchList;
use natamux_proto::tasks::task::Task;
use natamux_proto::workspaces::workspace::PreparingStep;
use ui::{ButtonLike, ContextMenu, Tooltip, prelude::*};

use super::branches::branch_options;
use crate::components::button_style::{action_button, button_icon};
use crate::components::empty_state::EmptyState;
use crate::components::icons::icon_path;
use crate::components::menu::{MenuLayer, pick_entry};
use crate::components::spinner::Spinner;
use crate::tasks::details_rules::waits_for_text;

type OnClick = Rc<dyn Fn(&mut Window, &mut App)>;
type OnPick = Rc<dyn Fn(String, &mut Window, &mut App)>;

/// The branch a new workspace starts from: the parent's branch when the list has it (a
/// subtask), else the default branch, else the branch of the checkout.
pub fn no_workspace_start(
    list: Option<&BranchList>,
    parent_branch: Option<&str>,
) -> Option<String> {
    let list = list?;
    parent_branch
        .filter(|branch| list.branches.iter().any(|each| each == branch))
        .map(str::to_owned)
        .or_else(|| list.default_branch.clone())
        .or_else(|| list.current.clone())
}

/// `STEP_TEXT`.
pub fn step_text(step: PreparingStep) -> &'static str {
    match step {
        PreparingStep::Fetch => "Fetching the newest commits of the base branch\u{2026}",
        PreparingStep::Checkout => "Checking out the files\u{2026}",
        PreparingStep::Repair => {
            "Downloading missing git objects again\u{2026} This can take some minutes."
        }
        // A step of a later daemon: the spinner says enough.
        PreparingStep::Unknown => "",
    }
}

/// The step the view shows instead of its buttons: the daemon's, else the first one while a
/// click on Create workspace or Start agent waits for its answer.
pub fn shown_step(preparing: Option<PreparingStep>, busy: bool) -> Option<PreparingStep> {
    preparing.or(busy.then_some(PreparingStep::Fetch))
}

/// What a task that left the main checkout says: the daemon gives it no worktree, so it offers
/// no Create workspace nor Start agent.
pub const DETACHED: &str = "Detached from the main checkout. Start a new task to work on it again.";

#[derive(IntoElement)]
pub struct NoWorkspace {
    pub task: Task,
    pub branches: Option<BranchList>,
    /// The picked base; None: the start branch.
    pub base: Option<String>,
    pub parent_branch: Option<String>,
    pub busy: bool,
    pub waiting_for: Vec<String>,
    pub preparing: Option<PreparingStep>,
    pub on_pick: OnPick,
    pub on_create: OnClick,
    pub on_start: OnClick,
}

impl NoWorkspace {
    fn picker(&self, start: Option<&str>, cx: &App) -> Option<impl IntoElement> {
        let list = self.branches.clone()?;
        if list.branches.len() < 2 {
            return None;
        }
        let shown = self.base.clone().or_else(|| start.map(str::to_owned));
        let options = branch_options(&list.branches, list.current.as_deref(), None, start);
        let label = options
            .iter()
            .find(|option| Some(&option.value) == shown.as_ref())
            .map_or_else(
                || shown.clone().unwrap_or_default(),
                |option| option.label.clone(),
            );
        let on_pick = self.on_pick.clone();
        Some(
            v_flex()
                .gap_1()
                .w(rems_from_px(320.0_f32))
                .child(Label::new("Branch from").size(LabelSize::Small))
                .child(
                    ButtonLike::new("no-workspace-branch")
                        .style(ButtonStyle::Outlined)
                        .full_width()
                        .on_click(move |event: &ClickEvent, window, cx| {
                            let options = options.clone();
                            let shown = shown.clone();
                            let on_pick = on_pick.clone();
                            let menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
                                let mut group = None;
                                for option in &options {
                                    if group != Some(option.group) {
                                        menu = menu.header(option.group);
                                        group = Some(option.group);
                                    }
                                    let (value, pick) = (option.value.clone(), on_pick.clone());
                                    let label = option.label.clone();
                                    let picked = Some(&option.value) == shown.as_ref();
                                    let entry = pick_entry(label, "git-branch", picked);
                                    menu = menu.item(entry.handler(move |window, cx| {
                                        pick(value.clone(), window, cx)
                                    }));
                                }
                                menu
                            });
                            MenuLayer::open(menu, event.position(), window, cx);
                        })
                        .child(
                            h_flex()
                                .w_full()
                                .px_1()
                                .justify_between()
                                .child(Label::new(label).size(LabelSize::Small).buffer_font(cx))
                                .child(
                                    Icon::from_path(icon_path("chevron-down"))
                                        .size(IconSize::Small)
                                        .color(Color::Muted),
                                ),
                        ),
                ),
        )
    }
}

impl RenderOnce for NoWorkspace {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let body: AnyElement = match shown_step(self.preparing, self.busy) {
            Some(step) => v_flex()
                .items_center()
                .gap_1()
                .child(Spinner::new(IconSize::Medium))
                .child(Label::new("Preparing workspace").weight(FontWeight::MEDIUM))
                .child(Label::new(step_text(step)).color(Color::Muted))
                .into_any_element(),
            // In a column: taffy counts the free space twice when the auto margins of the state and
            // `justify_center` are on one axis, and the state sat at the right.
            None if self.task.main_checkout == Some(true) => {
                let state = EmptyState::new("no-workspace", "folder-git-2", "No workspace");
                v_flex().child(state.body(DETACHED)).into_any_element()
            }
            None => {
                let start =
                    no_workspace_start(self.branches.as_ref(), self.parent_branch.as_deref());
                let waits = waits_for_text(&self.waiting_for);
                let create = {
                    let run = self.on_create.clone();
                    action_button("no-workspace-create", "Create workspace")
                        .disabled(self.busy)
                        .on_click(move |_: &ClickEvent, window, cx| run(window, cx))
                };
                let start_agent = {
                    let run = self.on_start.clone();
                    let off = self.busy || waits.is_some();
                    let button = action_button("no-workspace-start", "Start agent")
                        .start_icon(button_icon("play"))
                        .disabled(off)
                        .on_click(move |_: &ClickEvent, window, cx| run(window, cx));
                    match waits {
                        Some(reason) => button.tooltip(Tooltip::text(reason)),
                        None => button,
                    }
                };
                v_flex()
                    .items_center()
                    .gap_3()
                    .child(
                        EmptyState::new("no-workspace", "folder-git-2", "No workspace").body(
                            format!(
                                "{} has no workspace yet. Create one to work on it, or start an agent in a new one.",
                                self.task.id
                            ),
                        ),
                    )
                    .children(self.picker(start.as_deref(), cx))
                    .child(h_flex().flex_wrap().gap_2().child(create).child(start_agent))
                    .into_any_element()
            }
        };
        v_flex().size_full().child(
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .child(body),
        )
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;
    use crate::app::test_views;

    const WIDTH: f32 = 900.;

    struct Host {
        main_checkout: Option<bool>,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let task = Task {
                id: "T-1".into(),
                main_checkout: self.main_checkout,
                ..Task::default()
            };
            div().w(px(WIDTH)).h(px(600.)).child(NoWorkspace {
                task,
                branches: None,
                base: None,
                parent_branch: None,
                busy: false,
                waiting_for: Vec::new(),
                preparing: None,
                on_pick: Rc::new(|_: String, _: &mut Window, _: &mut App| {}),
                on_create: Rc::new(|_: &mut Window, _: &mut App| {}),
                on_start: Rc::new(|_: &mut Window, _: &mut App| {}),
            })
        }
    }

    fn assert_centred(main_checkout: Option<bool>, cx: &mut TestAppContext) {
        test_views::init(cx);
        let (_host, cx) = cx.add_window_view(move |_, _| Host { main_checkout });
        cx.run_until_parked();
        let state = cx.debug_bounds("empty-state").expect("no empty state");
        let off = f32::from(state.center().x) - WIDTH / 2.;
        assert!(off.abs() < 1., "{off} px from the middle");
    }

    #[gpui::test]
    fn a_detached_task_has_its_empty_state_in_the_middle(cx: &mut TestAppContext) {
        assert_centred(Some(true), cx);
    }

    #[gpui::test]
    fn a_task_that_never_had_a_workspace_has_it_in_the_middle(cx: &mut TestAppContext) {
        assert_centred(None, cx);
    }

    fn list(branches: &[&str], current: Option<&str>, default: Option<&str>) -> BranchList {
        BranchList {
            branches: branches.iter().map(|each| each.to_string()).collect(),
            current: current.map(Into::into),
            default_branch: default.map(Into::into),
        }
    }

    #[test]
    fn starts_from_the_parents_branch_then_the_default_then_the_checkouts() {
        let branches = list(&["main", "dev", "natamux/t-1"], Some("dev"), Some("main"));
        assert_eq!(
            no_workspace_start(Some(&branches), Some("natamux/t-1")).as_deref(),
            Some("natamux/t-1")
        );
        assert_eq!(
            no_workspace_start(Some(&branches), Some("gone")).as_deref(),
            Some("main")
        );
        let no_default = list(&["dev"], Some("dev"), None);
        assert_eq!(
            no_workspace_start(Some(&no_default), None).as_deref(),
            Some("dev")
        );
        assert_eq!(no_workspace_start(None, None), None);
    }

    #[test]
    fn shows_the_first_step_while_a_new_workspace_waits_for_its_answer() {
        let checkout = Some(PreparingStep::Checkout);
        assert_eq!(shown_step(checkout, false), checkout);
        assert_eq!(shown_step(checkout, true), checkout);
        assert_eq!(shown_step(None, true), Some(PreparingStep::Fetch));
        assert_eq!(shown_step(None, false), None);
    }

    #[test]
    fn says_each_step_of_a_new_workspace() {
        assert_eq!(
            step_text(PreparingStep::Fetch),
            "Fetching the newest commits of the base branch\u{2026}"
        );
        assert_eq!(
            step_text(PreparingStep::Checkout),
            "Checking out the files\u{2026}"
        );
        assert_eq!(
            step_text(PreparingStep::Repair),
            "Downloading missing git objects again\u{2026} This can take some minutes."
        );
    }
}
