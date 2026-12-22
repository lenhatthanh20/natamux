//! Command line flags. CI uses them to check the app and take screenshots.

use std::sync::atomic::{AtomicUsize, Ordering};

use super::theme_catalog::ThemeKind;
use crate::bench::bench_view::{Output, TERMINALS};

pub const USAGE: &str =
    "usage: natamux-app [--smoke] [--theme light|dark] [--theme-name NAME] [--size WxH] [--hold SECONDS]
                   [--fake-daemon]
                   [--gate2 TASK [--terminals N] [--output flood|agent]]
                   [--shot STATE] [--count-draws] [--open-task TASK]
                   [--bench-flows [--bench-tasks N] [--bench-projects P] [--bench-stages S]
                                  [--bench-only FLOW [--bench-repeat N]]]
  --smoke   draw a frame, type into the text box, check it, then quit (exit 1 on failure)
            with --fake-daemon, also check that a workspace's terminal grid does not scroll
            and that the pipeline chart scrolls to its last step
  --theme   use this theme instead of following the system
  --theme-name  show this theme of the app, in its own look, such as ayu-light or nord (for screenshots)
  --size    window size in points, placed at the top left of the screen
  --hold    quit after this many seconds (for screenshots)
  --fake-daemon  show fixed tasks and a fixed terminal instead of the daemon's (for screenshots)
  --gate2   run gate 2 on TASK's shells 601-900 and 990, save the perf reports, print their paths, then quit
  --terminals  with --gate2: how many shells to bench, 1 to 300 (default 10)
  --output     with --gate2: what they print, flood (1 MB/s of text, the default) or agent (a TUI)
  --shot    open the window in one screen-1 or screen-2 state, for the CI screenshots (docs/rust-phase3.md)
  --count-draws  print the window's draws once a second, to measure the cost of motion
  --open-task    open TASK once the dashboard has it, as a click on its row does
  --bench-flows  time the user flows on the fake daemon 5 times each, save the perf report,
                 print a `flow_bench: {...}` line of numbers, then quit (docs/perf.md)
  --bench-only   run only this flow (resize, task_switch); implies --bench-flows, for a profiler
  --bench-repeat with --bench-only: run the flow's loop N times, 1 to 100 (default 1)
  --bench-tasks  with --bench-flows: the fake's task count for the event flows (default 200);
                 with --count-draws alone: grows the fake to N tasks
  --bench-projects  with --bench-flows: the fake grows to P projects for the owner's-scale flows (default 0: the seed's)
  --bench-stages    with --bench-flows: the fake's tasks get a pipeline of S stages with parallel groups (default 0: the seed's)

The daemon: NATAMUX_URL and NATAMUX_TOKEN, else http://127.0.0.1:4317 and the Natamux app's token.";

/// `--bench-tasks`: the default is the report's "200 tasks, 30 agents" case.
const BENCH_TASKS: usize = 200;
const MAX_BENCH_TASKS: usize = 10_000;
const MAX_BENCH_REPEAT: usize = 100;
const MAX_BENCH_PROJECTS: usize = 500;
const MAX_BENCH_STAGES: usize = 500;

/// `--bench-projects` and `--bench-stages`, kept where the flows can read them: `main` passes
/// only the task count to `flow_bench::run`.
static BENCH_PROJECTS: AtomicUsize = AtomicUsize::new(0);
static BENCH_STAGES: AtomicUsize = AtomicUsize::new(0);

/// (projects, stages) of the last parse; 0 means the seed's own.
pub fn bench_scale() -> (usize, usize) {
    (
        BENCH_PROJECTS.load(Ordering::Relaxed),
        BENCH_STAGES.load(Ordering::Relaxed),
    )
}
/// The flows `--bench-only` can run alone.
const ONLY_FLOWS: [&str; 2] = ["resize", "task_switch"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeMode {
    Light,
    Dark,
}

/// The screen-1 to screen-7 states CI shoots (`--shot`). `app/shots.rs` puts the window in each one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shot {
    TasksTable,
    TasksBoard,
    BoardHoverCard,
    AddTaskDialog,
    StartTask,
    RemoveWorkspace,
    ClearFinished,
    AddSubtask,
    TaskContextMenu,
    /// T-0440: the project menu with Rename…, and the Rename project dialog.
    ProjectMenu,
    /// T-0482: the sort menu of the Workspaces header.
    SidebarSortMenu,
    RenameProject,
    Skeleton,
    Toast,
    Empty,
    FilterMiss,
    NoProjects,
    LoadError,
    Drawer,
    WorkspaceTerminalRunning,
    TerminalFind,
    WorkspaceTerminalNeedsInput,
    WorkspaceTerminalReview,
    NoWorkspace,
    WorkspacePreparing,
    FinishedWrapUp,
    AgentsGrid,
    TaskDetailsReview,
    TaskDetailsNeedsInput,
    AnswerBanner,
    WorkspaceTerminalPlanGate,
    WorkspaceProgress,
    StageFailed,
    SendBack,
    DetailsDetails,
    CompareTries,
    DetailsMoreMenu,
    FanOut,
    WorkspaceChangesEmpty,
    WorkspaceChangesList,
    WorkspaceChangesDiff,
    WorkspaceChangesAsk,
    WorkspaceChangesComments,
    WorkspaceChangesBranch,
    Rollback,
    ImageDiff,
    WorkspaceHistory,
    TasksProgress,
    ProjectSettingsTabStages,
    ProjectSettingsStageSheet,
    ProjectSettingsStageSheetTesting,
    ProjectSettingsAddStage,
    ProjectSettingsBranch,
    ProjectSettingsProblems,
    ProjectSettingsConflict,
    DetailsFiles,
    WorkspaceDocs,
    WorkspaceDocsEdit,
    WorkspaceEditor,
    WorkspaceEditorSource,
    WorkspaceEditorDraft,
    WorkspaceEditorConflict,
    WorkspaceEditorTabs,
    WorkspaceEditorMarkdown,
    TerminalDropTarget,
    Palette,
    PaletteQuery,
    PaletteNoMatch,
    PaletteJump,
    Shortcuts,
    AccountMenu,
    Settings,
    SettingsGeneral,
    SettingsAppearance,
    SettingsEditor,
    SettingsAgents,
    SettingsAgentSheet,
    SettingsSearch,
    SettingsSecurity,
    SettingsSecurityWarning,
    SettingsPhone,
    SettingsPhoneStrict,
    Projects,
    ProjectSettings,
    ProjectSettingsTabGeneral,
    ProjectSettingsTabJson,
    ProjectSettingsJsonError,
    ProjectSettingsTrust,
    ImportIssues,
    SignIn,
    SignInError,
    AddMenu,
    MenuBar,
    DetailsEmpty,
    RailClosedPanel,
    ChangesOverMain,
    StageEvidence,
    StartTaskBranchMenu,
    StartTaskFilled,
    StartTaskFilledEnd,
    StartTaskNoWorktree,
    StartTaskOneAgent,
    StartTaskError,
    SidebarBlurred,
    RemoveWorkspaceAnyway,
    UpdateDownloading,
    UpdateReady,
    UpdateFailed,
    SettingsUpdateReady,
    RepoTrustDialog,
    /// T-0375: Start agent refused for a changed agent config, the trust dialog of the task's
    /// worktree, and the CI approval with new commits and a workflow change.
    ReviewConfigToast,
    RepoTrustTask,
    CiApprovalCommits,
    WhatsNew,
    /// T-0316: the find bar in the diff, Show whitespace on.
    DiffFind,
    /// T-0316: the editor tab's find bar, Go to line and Go to symbol.
    EditorFind,
    /// T-0402: the find bar with its Replace row.
    EditorReplace,
    /// T-0402: the menu of a file tab, and Open a file by name.
    EditorTabMenu,
    FilePicker,
    /// T-0432: Go to File with the match highlight, Find and Replace in Files, Find in Folder.
    FilePickerMatch,
    FindInFiles,
    FindInFilesEmpty,
    FindInFilesNone,
    ReplaceInFiles,
    ReplaceInFilesConfirm,
    FindInFolderMenu,
    EditorGoToLine,
    EditorOutline,
    /// T-0434: Go to symbol in workspace, the Mod+hover link, and the footer's index bar.
    /// T-0443: the usages popup (also while it searches), Choose Declaration and the hover hint.
    EditorUsages,
    EditorUsagesSearching,
    EditorChooseDeclaration,
    EditorHoverHint,
    EditorWorkspaceSymbols,
    EditorLinkHover,
    StatusIndexing,
    /// T-0318: Annotate with Git Blame on in the diff and in the editor tab.
    DiffBlame,
    EditorBlame,
    /// A Done column over its cap, scrolled to the end and to the middle.
    BoardMore,
    BoardScrolled,
    // The states of the MIT move (docs/plan-mit-license.md 7.2): what the later steps redraw.
    TerminalLook,
    TerminalCursors,
    TerminalCursorsUnderline,
    TerminalCursorsBar,
    TerminalSelection,
    TerminalAltScreen,
    TerminalScrolled,
    TerminalContextMenu,
    TerminalScrollbar,
    /// A link shown with the secondary key and its tooltip (S2.5).
    TerminalLinkTooltip,
    TextBoxSelection,
    TextBoxSelectionUnfocused,
    /// The Docs edit box with a selection over spaces, a tab and rows of other lengths (S3.3).
    WorkspaceDocsEditSelection,
    WorkspaceEditorScrollbar,
    /// The editor tab with Show whitespace on, with sticky rows from three nested blocks, and
    /// with the innermost sticky row pushed up by the end of its block (S4.3a).
    EditorWhitespace,
    EditorSticky,
    EditorStickyEnd,
    EditForm,
    TreeRename,
    SettingsFontError,
    SendBackLong,
    WorkspaceDocsSource,
    WorkspaceDocsSourceFocused,
    WorkspaceDocsRich,
    WorkspaceDocsHtml,
    WorkspaceDocsImage,
    WorkspaceEditorLong,
    WorkspaceEditorWrapped,
    ChangesDiffSideBySide,
    ChangesDiffCollapsed,
    ChangesDiffWrapped,
    ChangesDiffDeletedOnly,
    ChangesDiffFocused,
    ChangesDiffScrollbar,
    MenuKeyboard,
    ButtonFocus,
    ButtonDisabledTooltip,
    CheckboxStates,
    /// T-0466: All tasks filtered by labels, with the label filter's menu open.
    TasksLabelFilter,
    /// T-0466: the Add task dialog with the label type-ahead open.
    AddTaskLabels,
    /// T-0466: the label popover of a task with its colour row.
    LabelPicker,
    /// A subtask asks its parent: the parent's Details at the question, its answer box, and the
    /// Details of the subtask.
    SubtaskQuestion,
    SubtaskAnswer,
    SubtaskDetails,
    /// Another state with the bars of its scroll areas shown (`-scrollbar`).
    Bars(Bars),
    /// One code sample in the editor tab, per language of `git/languages.rs`.
    Code(CodeLang),
}

impl Shot {
    pub const ALL: [Shot; 212] = [
        Shot::TasksTable,
        Shot::TasksBoard,
        Shot::BoardHoverCard,
        Shot::AddTaskDialog,
        Shot::StartTask,
        Shot::RemoveWorkspace,
        Shot::ClearFinished,
        Shot::AddSubtask,
        Shot::TaskContextMenu,
        Shot::ProjectMenu,
        Shot::SidebarSortMenu,
        Shot::RenameProject,
        Shot::Skeleton,
        Shot::Toast,
        Shot::Empty,
        Shot::FilterMiss,
        Shot::NoProjects,
        Shot::LoadError,
        Shot::Drawer,
        Shot::WorkspaceTerminalRunning,
        Shot::TerminalFind,
        Shot::WorkspaceTerminalNeedsInput,
        Shot::WorkspaceTerminalReview,
        Shot::NoWorkspace,
        Shot::WorkspacePreparing,
        Shot::FinishedWrapUp,
        Shot::AgentsGrid,
        Shot::TaskDetailsReview,
        Shot::TaskDetailsNeedsInput,
        Shot::AnswerBanner,
        Shot::WorkspaceTerminalPlanGate,
        Shot::WorkspaceProgress,
        Shot::StageFailed,
        Shot::SendBack,
        Shot::DetailsDetails,
        Shot::CompareTries,
        Shot::DetailsMoreMenu,
        Shot::FanOut,
        Shot::WorkspaceChangesEmpty,
        Shot::WorkspaceChangesList,
        Shot::WorkspaceChangesDiff,
        Shot::WorkspaceChangesAsk,
        Shot::WorkspaceChangesComments,
        Shot::WorkspaceChangesBranch,
        Shot::Rollback,
        Shot::ImageDiff,
        Shot::WorkspaceHistory,
        Shot::TasksProgress,
        Shot::ProjectSettingsTabStages,
        Shot::ProjectSettingsStageSheet,
        Shot::ProjectSettingsStageSheetTesting,
        Shot::ProjectSettingsAddStage,
        Shot::ProjectSettingsBranch,
        Shot::ProjectSettingsProblems,
        Shot::ProjectSettingsConflict,
        Shot::DetailsFiles,
        Shot::WorkspaceDocs,
        Shot::WorkspaceDocsEdit,
        Shot::WorkspaceEditor,
        Shot::WorkspaceEditorSource,
        Shot::WorkspaceEditorDraft,
        Shot::WorkspaceEditorConflict,
        Shot::WorkspaceEditorTabs,
        Shot::WorkspaceEditorMarkdown,
        Shot::TerminalDropTarget,
        Shot::Palette,
        Shot::PaletteQuery,
        Shot::PaletteNoMatch,
        Shot::PaletteJump,
        Shot::Shortcuts,
        Shot::AccountMenu,
        Shot::Settings,
        Shot::SettingsGeneral,
        Shot::SettingsAppearance,
        Shot::SettingsEditor,
        Shot::SettingsAgents,
        Shot::SettingsAgentSheet,
        Shot::SettingsSearch,
        Shot::SettingsSecurity,
        Shot::SettingsSecurityWarning,
        Shot::SettingsPhone,
        Shot::SettingsPhoneStrict,
        Shot::Projects,
        Shot::ProjectSettings,
        Shot::ProjectSettingsTabGeneral,
        Shot::ProjectSettingsTabJson,
        Shot::ProjectSettingsJsonError,
        Shot::ProjectSettingsTrust,
        Shot::ImportIssues,
        Shot::SignIn,
        Shot::SignInError,
        Shot::AddMenu,
        Shot::MenuBar,
        Shot::DetailsEmpty,
        Shot::RailClosedPanel,
        Shot::ChangesOverMain,
        Shot::StageEvidence,
        Shot::StartTaskBranchMenu,
        Shot::StartTaskFilled,
        Shot::StartTaskFilledEnd,
        Shot::StartTaskNoWorktree,
        Shot::StartTaskOneAgent,
        Shot::StartTaskError,
        Shot::SidebarBlurred,
        Shot::RemoveWorkspaceAnyway,
        Shot::UpdateDownloading,
        Shot::UpdateReady,
        Shot::UpdateFailed,
        Shot::SettingsUpdateReady,
        Shot::RepoTrustDialog,
        Shot::ReviewConfigToast,
        Shot::RepoTrustTask,
        Shot::CiApprovalCommits,
        Shot::WhatsNew,
        Shot::DiffFind,
        Shot::EditorFind,
        Shot::EditorReplace,
        Shot::EditorTabMenu,
        Shot::FilePicker,
        Shot::FilePickerMatch,
        Shot::FindInFiles,
        Shot::FindInFilesEmpty,
        Shot::FindInFilesNone,
        Shot::ReplaceInFiles,
        Shot::ReplaceInFilesConfirm,
        Shot::FindInFolderMenu,
        Shot::EditorGoToLine,
        Shot::EditorOutline,
        Shot::EditorUsages,
        Shot::EditorUsagesSearching,
        Shot::EditorChooseDeclaration,
        Shot::EditorHoverHint,
        Shot::EditorWorkspaceSymbols,
        Shot::EditorLinkHover,
        Shot::StatusIndexing,
        Shot::DiffBlame,
        Shot::EditorBlame,
        Shot::BoardMore,
        Shot::BoardScrolled,
        Shot::TerminalLook,
        Shot::TerminalCursors,
        Shot::TerminalCursorsUnderline,
        Shot::TerminalCursorsBar,
        Shot::TerminalSelection,
        Shot::TerminalAltScreen,
        Shot::TerminalScrolled,
        Shot::TerminalContextMenu,
        Shot::TerminalScrollbar,
        Shot::TerminalLinkTooltip,
        Shot::TextBoxSelection,
        Shot::TextBoxSelectionUnfocused,
        Shot::WorkspaceDocsEditSelection,
        Shot::WorkspaceEditorScrollbar,
        Shot::EditorWhitespace,
        Shot::EditorSticky,
        Shot::EditorStickyEnd,
        Shot::EditForm,
        Shot::TreeRename,
        Shot::SettingsFontError,
        Shot::SendBackLong,
        Shot::WorkspaceDocsSource,
        Shot::WorkspaceDocsSourceFocused,
        Shot::WorkspaceDocsRich,
        Shot::WorkspaceDocsHtml,
        Shot::WorkspaceDocsImage,
        Shot::WorkspaceEditorLong,
        Shot::WorkspaceEditorWrapped,
        Shot::ChangesDiffSideBySide,
        Shot::ChangesDiffCollapsed,
        Shot::ChangesDiffWrapped,
        Shot::ChangesDiffDeletedOnly,
        Shot::ChangesDiffFocused,
        Shot::ChangesDiffScrollbar,
        Shot::MenuKeyboard,
        Shot::ButtonFocus,
        Shot::ButtonDisabledTooltip,
        Shot::CheckboxStates,
        Shot::Bars(Bars::ProjectSettings),
        Shot::Bars(Bars::TabStages),
        Shot::Bars(Bars::StageSheet),
        Shot::Bars(Bars::Branch),
        Shot::Bars(Bars::AddStage),
        Shot::Bars(Bars::DocsRich),
        Shot::Code(CodeLang::Bash),
        Shot::Code(CodeLang::C),
        Shot::Code(CodeLang::Cpp),
        Shot::Code(CodeLang::Css),
        Shot::Code(CodeLang::Diff),
        Shot::Code(CodeLang::Env),
        Shot::Code(CodeLang::GitCommit),
        Shot::Code(CodeLang::Go),
        Shot::Code(CodeLang::GoMod),
        Shot::Code(CodeLang::GoWork),
        Shot::Code(CodeLang::JavaScript),
        Shot::Code(CodeLang::JsDoc),
        Shot::Code(CodeLang::Json),
        Shot::Code(CodeLang::Jsonc),
        Shot::Code(CodeLang::Markdown),
        Shot::Code(CodeLang::MarkdownInline),
        Shot::Code(CodeLang::Python),
        Shot::Code(CodeLang::Regex),
        Shot::Code(CodeLang::Rust),
        Shot::Code(CodeLang::Tsx),
        Shot::Code(CodeLang::TypeScript),
        Shot::Code(CodeLang::Yaml),
        Shot::Code(CodeLang::Phpx),
        Shot::TasksLabelFilter,
        Shot::AddTaskLabels,
        Shot::LabelPicker,
        Shot::SubtaskQuestion,
        Shot::SubtaskAnswer,
        Shot::SubtaskDetails,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Shot::TasksTable => "tasks-table",
            Shot::TasksBoard => "tasks-board",
            Shot::BoardHoverCard => "board-hover-card",
            Shot::AddTaskDialog => "add-task-dialog",
            Shot::StartTask => "start-task",
            Shot::RemoveWorkspace => "remove-workspace",
            Shot::ClearFinished => "clear-finished",
            Shot::AddSubtask => "add-subtask",
            Shot::TaskContextMenu => "task-context-menu",
            Shot::ProjectMenu => "project-menu",
            Shot::SidebarSortMenu => "sidebar-sort-menu",
            Shot::RenameProject => "rename-project",
            Shot::Skeleton => "skeleton",
            Shot::Toast => "toast",
            Shot::Empty => "empty",
            Shot::FilterMiss => "filter-miss",
            Shot::NoProjects => "no-projects",
            Shot::LoadError => "load-error",
            Shot::Drawer => "drawer",
            Shot::WorkspaceTerminalRunning => "workspace-terminal-running",
            Shot::TerminalFind => "terminal-find",
            Shot::WorkspaceTerminalNeedsInput => "workspace-terminal-needs-input",
            Shot::WorkspaceTerminalReview => "workspace-terminal-review",
            Shot::NoWorkspace => "no-workspace",
            Shot::WorkspacePreparing => "workspace-preparing",
            Shot::FinishedWrapUp => "finished-wrap-up",
            Shot::AgentsGrid => "agents-grid",
            Shot::TaskDetailsReview => "task-details-review",
            Shot::TaskDetailsNeedsInput => "task-details-needs-input",
            Shot::AnswerBanner => "answer-banner",
            Shot::WorkspaceTerminalPlanGate => "workspace-terminal-plan-gate",
            Shot::WorkspaceProgress => "workspace-progress",
            Shot::StageFailed => "stage-failed",
            Shot::SendBack => "send-back",
            Shot::DetailsDetails => "details-details",
            Shot::CompareTries => "compare-tries",
            Shot::DetailsMoreMenu => "details-more-menu",
            Shot::FanOut => "fan-out",
            Shot::WorkspaceChangesEmpty => "workspace-changes-empty",
            Shot::WorkspaceChangesList => "workspace-changes-list",
            Shot::WorkspaceChangesDiff => "workspace-changes-diff",
            Shot::WorkspaceChangesAsk => "workspace-changes-ask",
            Shot::WorkspaceChangesComments => "workspace-changes-comments",
            Shot::WorkspaceChangesBranch => "workspace-changes-branch",
            Shot::Rollback => "rollback",
            Shot::ImageDiff => "image-diff",
            Shot::WorkspaceHistory => "workspace-history",
            Shot::TasksProgress => "tasks-progress",
            Shot::ProjectSettingsTabStages => "project-settings-tab-stages",
            Shot::ProjectSettingsStageSheet => "project-settings-stage-sheet",
            Shot::ProjectSettingsStageSheetTesting => "project-settings-stage-sheet-testing",
            Shot::ProjectSettingsAddStage => "project-settings-add-stage",
            Shot::ProjectSettingsBranch => "project-settings-branch",
            Shot::ProjectSettingsProblems => "project-settings-problems",
            Shot::ProjectSettingsConflict => "project-settings-conflict",
            Shot::DetailsFiles => "details-files",
            Shot::WorkspaceDocs => "workspace-docs",
            Shot::WorkspaceDocsEdit => "workspace-docs-edit",
            Shot::WorkspaceEditor => "workspace-editor",
            Shot::WorkspaceEditorSource => "workspace-editor-source",
            Shot::WorkspaceEditorDraft => "workspace-editor-draft",
            Shot::WorkspaceEditorConflict => "workspace-editor-conflict",
            Shot::WorkspaceEditorTabs => "workspace-editor-tabs",
            Shot::WorkspaceEditorMarkdown => "workspace-editor-markdown",
            Shot::TerminalDropTarget => "terminal-drop-target",
            Shot::Palette => "palette",
            Shot::PaletteQuery => "palette-query",
            Shot::PaletteNoMatch => "palette-no-match",
            Shot::PaletteJump => "palette-jump",
            Shot::Shortcuts => "shortcuts",
            Shot::AccountMenu => "account-menu",
            Shot::Settings => "settings",
            Shot::SettingsGeneral => "settings-general",
            Shot::SettingsAppearance => "settings-appearance",
            Shot::SettingsEditor => "settings-editor",
            Shot::SettingsAgents => "settings-agents",
            Shot::SettingsAgentSheet => "settings-agent-sheet",
            Shot::SettingsSearch => "settings-search",
            Shot::SettingsSecurity => "settings-security",
            Shot::SettingsSecurityWarning => "settings-security-warning",
            Shot::SettingsPhone => "settings-phone",
            Shot::SettingsPhoneStrict => "settings-phone-strict",
            Shot::Projects => "projects",
            Shot::ProjectSettings => "project-settings",
            Shot::ProjectSettingsTabGeneral => "project-settings-tab-general",
            Shot::ProjectSettingsTabJson => "project-settings-tab-json",
            Shot::ProjectSettingsJsonError => "project-settings-json-error",
            Shot::ProjectSettingsTrust => "project-settings-trust",
            Shot::ImportIssues => "import-issues",
            Shot::SignIn => "sign-in",
            Shot::SignInError => "sign-in-error",
            Shot::AddMenu => "add-menu",
            Shot::MenuBar => "menu-bar",
            Shot::DetailsEmpty => "details-empty",
            Shot::RailClosedPanel => "rail-closed-panel",
            Shot::ChangesOverMain => "changes-over-main",
            Shot::StageEvidence => "stage-evidence",
            Shot::StartTaskBranchMenu => "start-task-branch-menu",
            Shot::StartTaskFilled => "start-task-filled",
            Shot::StartTaskFilledEnd => "start-task-filled-end",
            Shot::StartTaskNoWorktree => "start-task-no-worktree",
            Shot::StartTaskOneAgent => "start-task-one-agent",
            Shot::StartTaskError => "start-task-error",
            Shot::SidebarBlurred => "sidebar-blurred",
            Shot::RemoveWorkspaceAnyway => "remove-workspace-anyway",
            Shot::UpdateDownloading => "update-downloading",
            Shot::UpdateReady => "update-ready",
            Shot::UpdateFailed => "update-failed",
            Shot::SettingsUpdateReady => "settings-update-ready",
            Shot::RepoTrustDialog => "repo-trust-dialog",
            Shot::ReviewConfigToast => "review-config-toast",
            Shot::RepoTrustTask => "repo-trust-task",
            Shot::CiApprovalCommits => "ci-approval-commits",
            Shot::WhatsNew => "whats-new",
            Shot::DiffFind => "diff-find",
            Shot::EditorFind => "editor-find",
            Shot::EditorReplace => "editor-replace",
            Shot::EditorTabMenu => "editor-tab-menu",
            Shot::FilePicker => "file-picker",
            Shot::FilePickerMatch => "file-picker-match",
            Shot::FindInFiles => "find-in-files",
            Shot::FindInFilesEmpty => "find-in-files-empty",
            Shot::FindInFilesNone => "find-in-files-none",
            Shot::ReplaceInFiles => "replace-in-files",
            Shot::ReplaceInFilesConfirm => "replace-in-files-confirm",
            Shot::FindInFolderMenu => "find-in-folder-menu",
            Shot::EditorGoToLine => "editor-go-to-line",
            Shot::EditorOutline => "editor-outline",
            Shot::EditorUsages => "editor-usages",
            Shot::EditorUsagesSearching => "editor-usages-searching",
            Shot::EditorChooseDeclaration => "editor-choose-declaration",
            Shot::EditorHoverHint => "editor-hover-hint",
            Shot::EditorWorkspaceSymbols => "editor-workspace-symbols",
            Shot::EditorLinkHover => "editor-link-hover",
            Shot::StatusIndexing => "status-indexing",
            Shot::DiffBlame => "diff-blame",
            Shot::EditorBlame => "editor-blame",
            Shot::BoardMore => "board-more",
            Shot::BoardScrolled => "board-scrolled",
            Shot::TerminalLook => "terminal-look",
            Shot::TerminalCursors => "terminal-cursors",
            Shot::TerminalCursorsUnderline => "terminal-cursors-underline",
            Shot::TerminalCursorsBar => "terminal-cursors-bar",
            Shot::TerminalSelection => "terminal-selection",
            Shot::TerminalAltScreen => "terminal-alt-screen",
            Shot::TerminalScrolled => "terminal-scrolled",
            Shot::TerminalContextMenu => "terminal-context-menu",
            Shot::TerminalScrollbar => "terminal-scrollbar",
            Shot::TerminalLinkTooltip => "terminal-link-tooltip",
            Shot::TextBoxSelection => "text-box-selection",
            Shot::TextBoxSelectionUnfocused => "text-box-selection-unfocused",
            Shot::WorkspaceDocsEditSelection => "workspace-docs-edit-selection",
            Shot::WorkspaceEditorScrollbar => "workspace-editor-scrollbar",
            Shot::EditorWhitespace => "editor-whitespace",
            Shot::EditorSticky => "editor-sticky",
            Shot::EditorStickyEnd => "editor-sticky-end",
            Shot::EditForm => "edit-form",
            Shot::TreeRename => "tree-rename",
            Shot::SettingsFontError => "settings-font-error",
            Shot::SendBackLong => "send-back-long",
            Shot::WorkspaceDocsSource => "workspace-docs-source",
            Shot::WorkspaceDocsSourceFocused => "workspace-docs-source-focused",
            Shot::WorkspaceDocsRich => "workspace-docs-rich",
            Shot::WorkspaceDocsHtml => "workspace-docs-html",
            Shot::WorkspaceDocsImage => "workspace-docs-image",
            Shot::WorkspaceEditorLong => "workspace-editor-long",
            Shot::WorkspaceEditorWrapped => "workspace-editor-wrapped",
            Shot::ChangesDiffSideBySide => "changes-diff-side-by-side",
            Shot::ChangesDiffCollapsed => "changes-diff-collapsed",
            Shot::ChangesDiffWrapped => "changes-diff-wrapped",
            Shot::ChangesDiffDeletedOnly => "changes-diff-deleted-only",
            Shot::ChangesDiffFocused => "changes-diff-focused",
            Shot::ChangesDiffScrollbar => "changes-diff-scrollbar",
            Shot::MenuKeyboard => "menu-keyboard",
            Shot::ButtonFocus => "button-focus",
            Shot::ButtonDisabledTooltip => "button-disabled-tooltip",
            Shot::CheckboxStates => "checkbox-states",
            Shot::TasksLabelFilter => "tasks-label-filter",
            Shot::AddTaskLabels => "add-task-labels",
            Shot::LabelPicker => "label-picker",
            Shot::SubtaskQuestion => "subtask-question",
            Shot::SubtaskAnswer => "subtask-answer",
            Shot::SubtaskDetails => "subtask-details",
            Shot::Bars(bars) => bars.state(),
            Shot::Code(lang) => lang.state(),
        }
    }

    /// The state whose files and steps this one takes: a `-scrollbar` state takes those of the
    /// state it shows.
    pub fn steps_of(self) -> Shot {
        match self {
            Shot::Bars(bars) => bars.of(),
            shot => shot,
        }
    }

    fn parse(text: &str) -> Result<Shot, String> {
        Shot::ALL
            .into_iter()
            .find(|shot| shot.name() == text)
            .ok_or_else(|| format!("--shot does not know the state {text:?}"))
    }
}

/// The states that show the bars of another state's scroll areas: the Zed scrollbars of
/// `components/scrollbars.rs` and the Markdown view (docs/plan-mit-license.md, A35).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bars {
    /// The page of Project settings.
    ProjectSettings,
    /// The pipeline preview of the Stages tab.
    TabStages,
    /// The right column of the stage sheet.
    StageSheet,
    /// The branch sheet.
    Branch,
    /// The stage picker of the Add stage sheet.
    AddStage,
    /// The code blocks and tables of the Markdown view.
    DocsRich,
}

impl Bars {
    /// The name of its `--shot` state.
    pub fn state(self) -> &'static str {
        match self {
            Bars::ProjectSettings => "project-settings-scrollbar",
            Bars::TabStages => "project-settings-tab-stages-scrollbar",
            Bars::StageSheet => "project-settings-stage-sheet-scrollbar",
            Bars::Branch => "project-settings-branch-scrollbar",
            Bars::AddStage => "project-settings-add-stage-scrollbar",
            Bars::DocsRich => "workspace-docs-rich-scrollbar",
        }
    }

    /// The state it shows.
    pub fn of(self) -> Shot {
        match self {
            Bars::ProjectSettings => Shot::ProjectSettings,
            Bars::TabStages => Shot::ProjectSettingsTabStages,
            Bars::StageSheet => Shot::ProjectSettingsStageSheet,
            Bars::Branch => Shot::ProjectSettingsBranch,
            Bars::AddStage => Shot::ProjectSettingsAddStage,
            Bars::DocsRich => Shot::WorkspaceDocsRich,
        }
    }
}

/// The languages of the `code-<lang>` shots: each language of `git/languages.rs`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodeLang {
    Bash,
    C,
    Cpp,
    Css,
    Diff,
    Env,
    GitCommit,
    Go,
    GoMod,
    GoWork,
    JavaScript,
    JsDoc,
    Json,
    Jsonc,
    Markdown,
    MarkdownInline,
    Python,
    Regex,
    Rust,
    Tsx,
    TypeScript,
    Yaml,
    /// A PHP file with a custom extension (`phpx`, mapped in Settings > Editor).
    Phpx,
}

impl CodeLang {
    /// The name of its `--shot` state.
    pub fn state(self) -> &'static str {
        match self {
            CodeLang::Bash => "code-bash",
            CodeLang::C => "code-c",
            CodeLang::Cpp => "code-cpp",
            CodeLang::Css => "code-css",
            CodeLang::Diff => "code-diff",
            CodeLang::Env => "code-env",
            CodeLang::GitCommit => "code-gitcommit",
            CodeLang::Go => "code-go",
            CodeLang::GoMod => "code-gomod",
            CodeLang::GoWork => "code-gowork",
            CodeLang::JavaScript => "code-javascript",
            CodeLang::JsDoc => "code-jsdoc",
            CodeLang::Json => "code-json",
            CodeLang::Jsonc => "code-jsonc",
            CodeLang::Markdown => "code-markdown",
            CodeLang::MarkdownInline => "code-markdown-inline",
            CodeLang::Python => "code-python",
            CodeLang::Regex => "code-regex",
            CodeLang::Rust => "code-rust",
            CodeLang::Tsx => "code-tsx",
            CodeLang::TypeScript => "code-typescript",
            CodeLang::Yaml => "code-yaml",
            CodeLang::Phpx => "code-phpx",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    pub smoke: bool,
    pub theme: Option<ThemeMode>,
    /// `--theme-name`: the theme and its look; it wins over `--theme`.
    pub theme_name: Option<(&'static str, ThemeKind)>,
    pub size: Option<(u32, u32)>,
    pub hold_seconds: Option<u64>,
    pub fake_daemon: bool,
    pub gate2: Option<String>,
    pub gate2_terminals: u16,
    pub gate2_output: Output,
    pub shot: Option<Shot>,
    pub count_draws: bool,
    pub open_task: Option<String>,
    pub bench_flows: bool,
    pub bench_tasks: usize,
    /// `--bench-tasks` was given: with `--count-draws` alone it grows the fake.
    pub bench_tasks_given: bool,
    pub bench_only: Option<String>,
    pub bench_repeat: usize,
    pub bench_projects: usize,
    pub bench_stages: usize,
}

impl Options {
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Options, String> {
        let mut options = Options {
            smoke: false,
            theme: None,
            theme_name: None,
            size: None,
            hold_seconds: None,
            fake_daemon: false,
            gate2: None,
            gate2_terminals: TERMINALS,
            gate2_output: Output::Flood,
            shot: None,
            count_draws: false,
            open_task: None,
            bench_flows: false,
            bench_tasks: BENCH_TASKS,
            bench_tasks_given: false,
            bench_only: None,
            bench_repeat: 1,
            bench_projects: 0,
            bench_stages: 0,
        };
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--smoke" => options.smoke = true,
                "--fake-daemon" => options.fake_daemon = true,
                "--count-draws" => options.count_draws = true,
                // The flows run on the fake's data only.
                "--bench-flows" => {
                    options.bench_flows = true;
                    options.fake_daemon = true;
                }
                "--bench-only" => {
                    options.bench_only = Some(parse_only(&value(&mut args, &arg)?)?);
                    options.bench_flows = true;
                    options.fake_daemon = true;
                }
                "--bench-repeat" => options.bench_repeat = parse_repeat(&value(&mut args, &arg)?)?,
                "--bench-tasks" => {
                    options.bench_tasks = parse_tasks(&value(&mut args, &arg)?)?;
                    options.bench_tasks_given = true;
                }
                "--bench-projects" => {
                    let text = value(&mut args, &arg)?;
                    options.bench_projects = parse_count(&text, &arg, MAX_BENCH_PROJECTS)?;
                }
                "--bench-stages" => {
                    let text = value(&mut args, &arg)?;
                    options.bench_stages = parse_count(&text, &arg, MAX_BENCH_STAGES)?;
                }
                "--theme" => options.theme = Some(parse_theme(&value(&mut args, &arg)?)?),
                "--theme-name" => {
                    options.theme_name = Some(parse_theme_name(&value(&mut args, &arg)?)?);
                }
                "--size" => options.size = Some(parse_size(&value(&mut args, &arg)?)?),
                "--gate2" => options.gate2 = Some(value(&mut args, &arg)?),
                "--terminals" => {
                    options.gate2_terminals = parse_terminals(&value(&mut args, &arg)?)?;
                }
                "--output" => options.gate2_output = parse_output(&value(&mut args, &arg)?)?,
                "--open-task" => options.open_task = Some(value(&mut args, &arg)?),
                "--shot" => options.shot = Some(Shot::parse(&value(&mut args, &arg)?)?),
                "--hold" => {
                    let seconds = value(&mut args, &arg)?;
                    let seconds = seconds
                        .parse()
                        .map_err(|_| format!("--hold takes whole seconds, not {seconds:?}"))?;
                    options.hold_seconds = Some(seconds);
                }
                _ => return Err(format!("unknown argument {arg:?}")),
            }
        }
        BENCH_PROJECTS.store(options.bench_projects, Ordering::Relaxed);
        BENCH_STAGES.store(options.bench_stages, Ordering::Relaxed);
        Ok(options)
    }
}

#[path = "options_parse.rs"]
mod parse;

use parse::{
    parse_count, parse_only, parse_output, parse_repeat, parse_size, parse_tasks, parse_terminals,
    parse_theme, parse_theme_name, value,
};

#[cfg(test)]
#[path = "options_tests.rs"]
mod tests;
