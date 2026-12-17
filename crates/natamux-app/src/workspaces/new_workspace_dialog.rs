//! The Start a task dialog (`NewWorkspaceDialog.tsx`, docs/ui-spec.md 4.14 and K-06): a task, its
//! git worktree on a new branch, and an agent in it. It closes once the daemon made the task; the
//! dashboard toasts "being prepared", then ready or failed (ui-spec 5.4).

use gpui::{
    DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, ScrollHandle, Subscription,
};
use natamux_client::Answer;
use natamux_proto::agents::model::takes_model as agent_takes_model;
use natamux_proto::projects::repo::{BranchList, LoadedSettings, RemoteBranchList, SkillList};
use ui::prelude::*;

use super::new_workspace_rules::{
    PickedFile, SourceChoice, StartForm, blocked_reason, initial_repo, model_hint,
    new_workspace_input, pick_source, read_uploads, shown_repo, source_choices,
};
use crate::agents::agent_choices::{DEFAULT_AGENT, base_in, custom_agents, is_agent_id};
use crate::app::dashboard::Dashboard;
use crate::app::dashboard_data::{Part, Seen};
use crate::app::source::reason;
use crate::components::dialog::{DialogLayer, DialogSize, DialogView};
use crate::components::form::{input_style, text_editor};
use crate::components::toast_rules::ToastTone;
use crate::tasks::label_picker::LabelPicker;
use crate::text_view::text_box::{TextBox, TextEvent};

/// The Branch field's placeholder when the project sets no `git.branchName`.
const DEFAULT_BRANCH_HINT: &str = "{project}/{id}-{slug}";
/// The notes box starts at 3 lines and grows to 8, so the dialog fits a 768 px window.
const NOTES_LINES: (usize, usize) = (3, 8);

#[path = "new_workspace_fields.rs"]
mod fields;
#[path = "new_workspace_files.rs"]
mod files;
#[path = "new_workspace_menus.rs"]
mod menus;
#[path = "new_workspace_shot.rs"]
mod shot;
#[path = "new_workspace_trust.rs"]
mod trust;
#[path = "new_workspace_view.rs"]
mod view;

use menus::Pick;
pub use shot::StartShot;

/// Opens the dialog, in `repo` when given, with the title focused. With no project yet it only
/// says so: the projects panel comes with a later screen.
pub fn open(
    dashboard: &Entity<Dashboard>,
    repo: Option<String>,
    window: &mut Window,
    cx: &mut App,
) {
    open_with(dashboard, repo, None, &[], window, cx);
}

/// `open` with `title` in the title field and `labels` in the Labels field: what was typed in the
/// quick add or Add task. Gives the dialog, or None when it did not open.
pub fn open_with(
    dashboard: &Entity<Dashboard>,
    repo: Option<String>,
    title: Option<String>,
    labels: &[String],
    window: &mut Window,
    cx: &mut App,
) -> Option<Entity<NewWorkspaceDialog>> {
    let board = dashboard.read(cx);
    if board.data.loaded && board.data.repos.is_empty() {
        dashboard.update(cx, |dashboard, cx| {
            dashboard.toast("Add a project first.", ToastTone::Info, None, cx)
        });
        return None;
    }
    let dashboard = dashboard.clone();
    let view = cx.new(|cx| NewWorkspaceDialog::new(dashboard, repo, labels, window, cx));
    let field = view.read(cx).title.clone();
    if let Some(title) = title {
        field.set_text(title, window, cx);
    }
    DialogLayer::open(view.clone(), window, cx);
    window.focus(&field.focus_handle(cx), cx);
    Some(view)
}

/// The dialog made its task (`onCreated`).
pub struct Created;

pub struct NewWorkspaceDialog {
    dashboard: Entity<Dashboard>,
    title: TextBox,
    labels: Entity<LabelPicker>,
    notes: TextBox,
    branch_name: TextBox,
    /// What the field holds from a refill: a text equal to it is not an edit by the user.
    filled: String,
    /// The user typed a branch: the title and project no longer refill it, until the reset
    /// button makes it follow the title again.
    branch_edited: bool,
    branch_hint: String,
    reference: TextBox,
    /// The Reference field's placeholder now: the hint of the source and skill.
    ref_hint: String,
    picked_repo: String,
    base: String,
    agent: String,
    single_agent: bool,
    /// Passed to the agent as `--model`; empty: its own default.
    model: TextBox,
    /// The Model field's placeholder now: an example for the picked agent.
    model_hint: String,
    /// "Create a worktree": unchecked makes the task only.
    worktree: bool,
    picked_source: String,
    skill: String,
    files: Vec<PickedFile>,
    refused: Vec<String>,
    next_file: u64,
    branches: Option<BranchList>,
    /// The branches of origin; None while origin is asked.
    remote_branches: Option<Vec<String>>,
    settings: Option<LoadedSettings>,
    skills: Option<SkillList>,
    read_for: Option<String>,
    busy: bool,
    error: Option<String>,
    focus: FocusHandle,
    scroll: ScrollHandle,
    stops: Stops,
    _reads: Vec<gpui::Task<()>>,
    _subscriptions: Vec<Subscription>,
}

/// The focus stops that are not fields.
struct Stops {
    source: FocusHandle,
    skill: FocusHandle,
    files: FocusHandle,
    project: FocusHandle,
    worktree: FocusHandle,
    branch: FocusHandle,
    /// The Branch field's reset button, shown once the user typed a branch.
    reset: FocusHandle,
    agent: FocusHandle,
    flow: FocusHandle,
    cancel: FocusHandle,
    submit: FocusHandle,
}

/// Branch names read in the buffer font, 12 px as the mockup's mono inputs.
fn set_mono(editor: &TextBox, cx: &mut App) {
    let font = theme::theme_settings(cx).buffer_font(cx).family.clone();
    editor.set_style(input_style(Some(font), Some(12.0)), cx);
}

impl NewWorkspaceDialog {
    fn new(
        dashboard: Entity<Dashboard>,
        repo: Option<String>,
        labels: &[String],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let title = text_editor("Task title", None, window, cx);
        let picker = dashboard.clone();
        let labels = cx.new(|cx| LabelPicker::new(picker, labels, None, window, cx));
        let notes = text_editor(
            "Optional. What to change and why, where to look (files, screens), and how to tell \
             it is done.",
            Some(NOTES_LINES),
            window,
            cx,
        );
        let reference = text_editor("", None, window, cx);
        let branch_name = text_editor(DEFAULT_BRANCH_HINT, None, window, cx);
        set_mono(&branch_name, cx);
        let model_hint = model_hint(DEFAULT_AGENT);
        let model = text_editor(&model_hint, None, window, cx);
        set_mono(&model, cx);
        let ids = repo_ids(&dashboard, cx);
        let mut seen = Seen::default();
        let follow = Dashboard::observe(&dashboard, cx, move |this, dashboard, cx| {
            let gens = dashboard.read(cx).data.gens;
            if seen.changed(&gens, &[Part::Repos]) {
                this.read_repo(cx);
            }
        });
        let mut subscriptions = vec![follow];
        for field in [&title, &notes, &reference, &model] {
            subscriptions.push(field.subscribe(cx, |_, _, event, cx| {
                if event == TextEvent::Edited {
                    cx.notify();
                }
            }));
        }
        subscriptions.push(branch_name.subscribe(cx, |this, editor, event, cx| {
            if event == TextEvent::Edited {
                let text = editor.text(cx);
                // A refill sets the text too; only another text is the user's.
                if text != this.filled {
                    this.branch_edited = !text.is_empty();
                }
                cx.notify();
            }
        }));
        let mut dialog = NewWorkspaceDialog {
            dashboard,
            title,
            labels,
            notes,
            branch_name,
            filled: String::new(),
            branch_edited: false,
            branch_hint: DEFAULT_BRANCH_HINT.into(),
            reference,
            ref_hint: String::new(),
            picked_repo: initial_repo(repo.as_deref(), &ids),
            base: String::new(),
            agent: DEFAULT_AGENT.into(),
            single_agent: false,
            model,
            model_hint,
            worktree: true,
            picked_source: "manual".into(),
            skill: String::new(),
            files: Vec::new(),
            refused: Vec::new(),
            next_file: 0,
            branches: None,
            remote_branches: None,
            settings: None,
            skills: None,
            read_for: None,
            busy: false,
            error: None,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            stops: Stops {
                source: cx.focus_handle(),
                skill: cx.focus_handle(),
                files: cx.focus_handle(),
                project: cx.focus_handle(),
                worktree: cx.focus_handle(),
                branch: cx.focus_handle(),
                reset: cx.focus_handle(),
                agent: cx.focus_handle(),
                flow: cx.focus_handle(),
                cancel: cx.focus_handle(),
                submit: cx.focus_handle(),
            },
            _reads: Vec::new(),
            _subscriptions: subscriptions,
        };
        dialog.read_repo(cx);
        dialog
    }

    /// The project shown: the picked one, or the first while the picked one is gone.
    fn repo(&self, cx: &App) -> String {
        shown_repo(&self.picked_repo, &repo_ids(&self.dashboard, cx))
    }

    /// Reads the branches, settings and skills of the shown project once it changes.
    fn read_repo(&mut self, cx: &mut Context<Self>) {
        let repo = self.repo(cx);
        if self.read_for.as_deref() == Some(repo.as_str()) {
            return;
        }
        self.read_for = Some(repo.clone());
        self.branches = None;
        self.remote_branches = None;
        self.settings = None;
        self.skills = None;
        let Some(source) = self.dashboard.read(cx).source().cloned() else {
            return;
        };
        self._reads = vec![
            read(source.list_branches(Some(&repo)), cx, |this, list| {
                this.branches = Some(list)
            }),
            read_remote(source.list_remote_branches(&repo), cx),
            read(source.load_settings(&repo), cx, |this, settings| {
                this.settings = Some(settings)
            }),
            // Skills that fail to load offer no agent skill.
            read(source.list_skills(&repo), cx, |this, skills| {
                this.skills = Some(skills)
            }),
        ];
        cx.notify();
    }

    fn choices(&self) -> Vec<SourceChoice> {
        let configured = self
            .settings
            .as_ref()
            .map(|loaded| loaded.settings.context.sources.as_slice());
        let has_skills = self
            .skills
            .as_ref()
            .is_some_and(|list| !list.skills.is_empty());
        source_choices(configured, has_skills)
    }

    fn choice(&self) -> SourceChoice {
        pick_source(&self.choices(), &self.picked_source)
    }

    fn form(&self, cx: &App) -> StartForm {
        StartForm {
            title: self.title.text(cx),
            repo: self.repo(cx),
            base: self.base.clone(),
            branch: self.branch_name.text(cx),
            agent: self.agent.clone(),
            single_agent: self.single_agent,
            notes: self.notes.text(cx),
            reference: self.reference.text(cx),
            skill: self.skill.clone(),
            no_worktree: !self.worktree,
            model: if self.takes_model() {
                self.model.text(cx)
            } else {
                String::new()
            },
            labels: self.labels.read(cx).labels(cx),
        }
    }

    /// A built-in agent, or a custom one on a built-in base, that Natamux knows takes `--model`.
    fn takes_model(&self) -> bool {
        let custom = custom_agents();
        let base = base_in(&self.agent, &custom);
        !self.agent.is_empty() && is_agent_id(Some(base)) && agent_takes_model(base)
    }

    /// The project's `git.branchName`, once its settings are loaded.
    fn branch_pattern(&self) -> Option<String> {
        self.settings
            .as_ref()
            .and_then(|loaded| loaded.settings.git.branch_name.clone())
    }

    /// The name of the shown project, which `{project}` of the branch name is made from.
    fn project_name(&self, cx: &App) -> String {
        let repo = self.repo(cx);
        let board = self.dashboard.read(cx);
        let found = board.data.repos.iter().find(|known| known.id == repo);
        found.map_or(repo, |known| known.name.clone())
    }

    fn last_base(&self, cx: &App) -> Option<String> {
        let repo = self.repo(cx);
        self.dashboard
            .read(cx)
            .view()
            .last_base(&repo)
            .map(str::to_string)
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        let form = self.form(cx);
        let choice = self.choice();
        if self.busy || blocked_reason(&form, &choice).is_some() {
            return;
        }
        self.busy = true;
        self.error = None;
        let files = self.files.clone();
        let dashboard = self.dashboard.clone();
        let uploads = cx
            .background_executor()
            .spawn(async move { read_uploads(&files) });
        cx.spawn(async move |this, cx| {
            let result = match uploads.await {
                Ok(uploads) => {
                    let input = new_workspace_input(&form, &choice, uploads);
                    let written =
                        dashboard.update(cx, |dashboard, cx| dashboard.new_workspace(input, cx));
                    written.await.map_err(|error| reason(&error))
                }
                Err(error) => Err(error),
            };
            match result {
                Ok(task) => {
                    // Opened even when the dialog was closed while it waited.
                    dashboard.update(cx, |dashboard, cx| dashboard.open(&task.id, cx));
                    this.update(cx, |_, cx| {
                        cx.emit(Created);
                        cx.emit(DismissEvent);
                    })
                    .ok();
                }
                Err(error) => {
                    this.update(cx, |this, cx| {
                        this.busy = false;
                        this.error = Some(error);
                        cx.notify();
                    })
                    .ok();
                }
            }
        })
        .detach();
        cx.notify();
    }
}

fn repo_ids(dashboard: &Entity<Dashboard>, cx: &App) -> Vec<String> {
    let board = dashboard.read(cx);
    board
        .data
        .repos
        .iter()
        .map(|repo| repo.id.clone())
        .collect()
}

/// Reads one answer for the dialog; an error leaves the part as not loaded.
fn read<T: 'static>(
    answer: Answer<T>,
    cx: &mut Context<NewWorkspaceDialog>,
    set: impl FnOnce(&mut NewWorkspaceDialog, T) + 'static,
) -> gpui::Task<()> {
    cx.spawn(async move |this, cx| {
        if let Ok(value) = answer.await {
            this.update(cx, |this, cx| {
                set(this, value);
                cx.notify();
            })
            .ok();
        }
    })
}

/// Reads the branches of origin. A failed read (no network) offers none, so the menu stops
/// saying they load.
fn read_remote(
    answer: Answer<RemoteBranchList>,
    cx: &mut Context<NewWorkspaceDialog>,
) -> gpui::Task<()> {
    cx.spawn(async move |this, cx| {
        let branches = answer.await.map(|list| list.branches).unwrap_or_default();
        this.update(cx, |this, cx| {
            this.remote_branches = Some(branches);
            cx.notify();
        })
        .ok();
    })
}

impl NewWorkspaceDialog {
    /// The title box, for the flow tests.
    #[cfg(test)]
    pub fn title_box(&self) -> &TextBox {
        &self.title
    }

    /// The label picker, for the flow tests.
    #[cfg(test)]
    pub fn label_picker(&self) -> &Entity<LabelPicker> {
        &self.labels
    }
}

impl EventEmitter<DismissEvent> for NewWorkspaceDialog {}

impl EventEmitter<Created> for NewWorkspaceDialog {}

impl Focusable for NewWorkspaceDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl DialogView for NewWorkspaceDialog {
    fn size(&self) -> DialogSize {
        DialogSize::Wide
    }

    fn tab_ring(&self, cx: &App) -> Vec<FocusHandle> {
        let choice = self.choice();
        let mut ring = vec![
            self.title.focus_handle(cx),
            self.labels.read(cx).focus_handle(cx),
        ];
        if self.choices().len() > 1 {
            ring.push(self.stops.source.clone());
        }
        if choice == SourceChoice::AgentSkill {
            ring.push(self.stops.skill.clone());
        }
        let text = if choice.kind() == "manual" {
            &self.notes
        } else {
            &self.reference
        };
        ring.push(text.focus_handle(cx));
        let stops = &self.stops;
        ring.extend([&stops.files, &stops.project, &stops.worktree].map(FocusHandle::clone));
        if self.worktree {
            if self.branches.is_some() {
                ring.push(stops.branch.clone());
            }
            // The reset button sits after the branch input.
            ring.push(self.branch_name.focus_handle(cx));
            if self.branch_edited {
                ring.push(stops.reset.clone());
            }
        }
        ring.extend([&stops.agent, &stops.flow].map(FocusHandle::clone));
        if self.takes_model() {
            ring.push(self.model.focus_handle(cx));
        }
        ring.extend([&stops.cancel, &stops.submit].map(FocusHandle::clone));
        ring
    }

    fn busy(&self, _: &App) -> bool {
        self.busy
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.start_checked(window, cx);
    }

    /// Esc with the label list open closes only the list.
    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.labels
            .update(cx, |labels, cx| labels.close_list(window, cx))
    }
}

#[cfg(test)]
#[path = "new_workspace_dialog_tests.rs"]
mod tests;
