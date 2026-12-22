use super::*;
use crate::app::editor_font::LineHeight;

fn temp_folder(name: &str) -> PathBuf {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("natamux-view-{name}-{unique}"))
}

#[test]
fn a_saved_view_reads_back_the_same() {
    let mut state = ViewState {
        folds: vec![("repo:r1".into(), false), ("task:T-1".into(), true)],
        blurred: vec!["r2".into()],
        pinned: vec!["T-3".into(), "T-1".into()],
        layout: Layout::Board,
        sidebar_open: false,
        sidebar_width: 300.0,
        show_finished: true,
        sidebar_ids: true,
        sidebar_sort: SidebarSort::Label,
        seen: vec![
            ("T-1".into(), TaskState::Running),
            ("T-2".into(), TaskState::NeedsInput),
        ],
        seen_results: vec![("T-1".into(), "2026-11-26T09:00:00.000Z".into())],
        last_base: Vec::new(),
        agent_panes: Some(vec!["T-2".into(), "T-1".into()]),
        pane_layout: PaneLayout::Two,
        details_width: 400.0,
        details_view: Some(DetailsView::Details),
        sections: vec![("notes".into(), false), ("details".into(), true)],
        details_open: false,
        notify: true,
        notify_always: true,
        notify_background_results: true,
        notify_command: "~/bin/notify.sh \"x\"".into(),
        menu_bar: false,
        keep_awake: false,
        flag_background_after_minutes: 60,
        tabs: vec![
            ("T-1".into(), WorkspaceTab::Changes),
            ("T-2".into(), WorkspaceTab::Docs),
        ],
        maximized: vec!["T-2".into()],
        terminals: vec![("T-2".into(), "9".into())],
        docs_source: true,
        changes_view: FileViewMode::Tree,
        files_width: 300,
        diff: DiffFlags {
            side_by_side: false,
            collapse_unchanged: false,
            ignore_whitespace: false,
            show_moves: true,
            wrap_prose: false,
            wrap_code: true,
            show_whitespace: true,
        },
        theme: "dark".into(),
        themes: ThemeNames {
            light: "Solarized Light",
            dark: "Tokyo Night",
        },
        ui_size: "large".into(),
        zoom_level: -2,
        terminal_font: Some(serde_json::json!({ "family": "Iosevka", "size": 15 })),
        editor_font: EditorFont {
            size: 16.,
            line_height: LineHeight::Standard,
        },
        recent: vec!["T-2".into(), "T-1".into()],
        open_task: Some("T-2".into()),
        selected_task: Some("T-1".into()),
        whats_new_seen: Some("1.0.19".into()),
        clean_on_save: true,
        show_root_folder: false,
        code_index: true,
        file_associations: vec![("inc".into(), "PHP".into()), ("phpx".into(), "PHP".into())],
        label_colors: BTreeMap::from([("ui".into(), 4), ("bug".into(), 12)]),
    };
    state.remember_base("r1", "main");
    let folder = temp_folder("round");
    save(&folder, &state).unwrap();
    assert_eq!(load(&folder), state);
    assert!(!folder.join("view.json.partial").exists());
    std::fs::remove_dir_all(folder).ok();
}

#[test]
fn a_missing_file_is_the_default_view() {
    assert_eq!(load(&temp_folder("missing")), ViewState::default());
}

#[test]
fn notify_me_is_on_by_default_and_always_notify_off() {
    let fresh = ViewState::parse("{}");
    assert!(fresh.notify);
    assert!(!fresh.notify_always);
    assert!(!ViewState::parse(r#"{"notify": false}"#).notify);
    assert!(ViewState::parse(r#"{"notify": true}"#).notify);
}

#[test]
fn the_sidebar_sort_is_newest_first_when_missing_or_unknown() {
    assert_eq!(ViewState::parse("{}").sidebar_sort, SidebarSort::Newest);
    let read = |text: &str| ViewState::parse(&format!(r#"{{"sidebarSort": {text}}}"#));
    assert_eq!(read(r#""title""#).sidebar_sort, SidebarSort::Title);
    assert_eq!(read(r#""sideways""#).sidebar_sort, SidebarSort::Newest);
    assert_eq!(read("3").sidebar_sort, SidebarSort::Newest);
    let saved = ViewState {
        sidebar_sort: SidebarSort::Oldest,
        ..ViewState::default()
    };
    assert!(saved.to_json().contains(r#""sidebarSort": "oldest""#));
    assert_eq!(
        ViewState::parse(&saved.to_json()).sidebar_sort,
        SidebarSort::Oldest
    );
}

#[test]
fn there_is_no_notify_command_by_default() {
    assert_eq!(ViewState::parse("{}").notify_command, "");
    let wrong = ViewState::parse(r#"{"notifyCommand": 3}"#);
    assert_eq!(wrong.notify_command, "");
}

#[test]
fn the_menu_bar_item_is_on_by_default() {
    assert!(ViewState::parse("{}").menu_bar);
    assert!(!ViewState::parse(r#"{"menuBar": false}"#).menu_bar);
}

#[test]
fn the_mac_is_kept_awake_by_default() {
    assert!(ViewState::parse("{}").keep_awake);
    assert!(!ViewState::parse(r#"{"keepAwake": false}"#).keep_awake);
}

#[test]
fn the_sidebar_hides_task_ids_until_switched_on() {
    assert!(!ViewState::parse("{}").sidebar_ids);
    assert!(ViewState::parse(r#"{"sidebarIds": true}"#).sidebar_ids);
}

#[test]
fn a_broken_file_is_ignored_and_replaced_on_the_next_save() {
    let folder = temp_folder("broken");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join(FILE_NAME), "{\"pinned\": [\"T-1\"").unwrap();
    let mut state = load(&folder);
    assert_eq!(state, ViewState::default());
    state.pinned.push("T-2".into());
    save(&folder, &state).unwrap();
    assert_eq!(load(&folder).pinned, ["T-2"]);
    std::fs::remove_dir_all(folder).ok();
}

#[test]
fn a_part_of_the_wrong_kind_falls_back_to_its_default() {
    let state = ViewState::parse(
        r#"{"folds": [1], "pinned": "T-1", "layout": "grid", "sidebarOpen": "no",
            "sidebarWidth": 9000, "seen": {"T-1": "running", "T-2": 4},
            "lastBase": {"r1": "dev", "r2": 3}}"#,
    );
    assert_eq!(state.folds, Vec::new());
    assert_eq!(state.pinned, Vec::<String>::new());
    assert_eq!(state.layout, Layout::Table);
    assert!(state.sidebar_open);
    assert_eq!(state.sidebar_width, SIDEBAR_MAX);
    assert_eq!(state.seen, vec![("T-1".into(), TaskState::Running)]);
    assert_eq!(state.last_base, vec![("r1".into(), "dev".into())]);
}

#[test]
fn the_details_panel_keeps_its_width_tab_and_folded_sections() {
    let state = ViewState::parse(
        r#"{"detailsWidth": 900, "detailsView": "progress", "sections": {"usage": false, "x": 1}}"#,
    );
    assert_eq!(state.details_width, DETAILS_MAX);
    assert_eq!(state.details_view, Some(DetailsView::Progress));
    assert!(!state.section_open("usage", true));
    assert!(state.section_open("x", true));
    assert!(!state.section_open("details", false));
    let broken = ViewState::parse(r#"{"detailsView": "terminal", "notify": "yes"}"#);
    assert_eq!(broken.details_view, None);
    assert!(broken.notify);
}

// The details dock: one global flag.

#[test]
fn starts_with_the_details_dock_open_when_nothing_was_stored() {
    let view = ViewState::parse("{}");
    assert_eq!(view.details_view, None);
    assert!(view.details_open);
}

#[test]
fn keeps_the_details_flag_after_a_reload() {
    let closed = ViewState::parse(r#"{"detailsOpen": false}"#);
    assert!(!closed.details_open);
    assert!(!ViewState::parse(&closed.to_json()).details_open);
    assert!(ViewState::parse(r#"{"detailsOpen": "no"}"#).details_open);
}

#[test]
fn an_old_file_with_per_task_flags_still_loads() {
    let old = ViewState::parse(
        r#"{"detailOpen": {"T-1": false}, "detailsOpen": {"T-2": true}, "detailsWidth": 400}"#,
    );
    assert!(old.details_open);
    assert_eq!(old.details_width, 400.0);
    assert!(!old.to_json().contains("T-1"));
}

#[test]
fn the_sidebar_and_details_keep_their_own_widths() {
    let old = ViewState::parse(r#"{"sidebarWidth": 300, "detailsWidth": 400}"#);
    assert_eq!((old.sidebar_width, old.details_width), (300.0, 400.0));
    let mut state = ViewState::parse(r#"{"sidebarWidth": 300}"#);
    assert_eq!(state.details_width, 280.0);
    state.set_details_width(450.0);
    assert_eq!((state.sidebar_width, state.details_width), (300.0, 450.0));
    state.set_sidebar_width(350.0);
    assert_eq!((state.sidebar_width, state.details_width), (350.0, 450.0));
    assert_eq!(ViewState::parse(&state.to_json()).details_width, 450.0);
    assert_eq!(ViewState::default().sidebar_width, 320.0);
    assert_eq!(ViewState::default().details_width, 280.0);
    assert_eq!(
        ViewState::parse(r#"{"detailsWidth": 100}"#).details_width,
        DETAILS_MIN
    );
    assert_eq!(
        ViewState::parse(r#"{"detailsWidth": "wide"}"#).details_width,
        280.0
    );
    assert_eq!(
        ViewState::parse(r#"{"sidebarWidth": 100}"#).sidebar_width,
        280.0
    );
    assert_eq!(
        ViewState::parse(r#"{"sidebarWidth": 900}"#).sidebar_width,
        480.0
    );
}

#[test]
fn uses_the_view_the_user_picked_last() {
    use crate::app::view_rules::details_view_for;
    assert_eq!(
        details_view_for(Some(DetailsView::Details), true),
        DetailsView::Details
    );
    assert_eq!(
        details_view_for(Some(DetailsView::Progress), false),
        DetailsView::Progress
    );
}

#[test]
fn shows_the_progress_beside_an_open_workspace_and_the_details_over_the_list() {
    use crate::app::view_rules::details_view_for;
    assert_eq!(details_view_for(None, true), DetailsView::Progress);
    assert_eq!(details_view_for(None, false), DetailsView::Details);
}

#[test]
fn remembers_the_view_the_user_picks_also_on_the_next_visit() {
    let view = ViewState {
        details_view: Some(DetailsView::Details),
        ..ViewState::default()
    };
    assert_eq!(
        ViewState::parse(&view.to_json()).details_view,
        Some(DetailsView::Details)
    );
}

#[test]
fn starts_with_no_picked_view_when_nothing_or_something_unknown_was_stored() {
    assert_eq!(ViewState::parse("{}").details_view, None);
    assert_eq!(
        ViewState::parse(r#"{"detailsView": "terminal"}"#).details_view,
        None
    );
    assert_eq!(ViewState::parse(r#"{"detailsView": 3}"#).details_view, None);
}

#[test]
fn stores_progress_again_when_the_user_picks_it_again() {
    let mut view = ViewState {
        details_view: Some(DetailsView::Details),
        ..ViewState::default()
    };
    view.details_view = Some(DetailsView::Progress);
    assert_eq!(
        ViewState::parse(&view.to_json()).details_view,
        Some(DetailsView::Progress)
    );
}

#[test]
fn keeps_the_newest_folded_sections() {
    let mut state = ViewState::default();
    for at in 0..60 {
        state.set_section(&format!("s{at}"), false);
    }
    state.set_section("s10", true);
    assert_eq!(state.sections.len(), parts::MAX_SECTIONS);
    assert_eq!(state.sections.last(), Some(&("s10".to_string(), true)));
    assert!(state.section_open("s0", true));
}

#[test]
fn the_agents_grid_keeps_the_users_list_and_columns() {
    let chosen = ViewState::parse(r#"{"agentPanes": ["T-2", 3, "T-1"], "paneLayout": "4"}"#);
    assert_eq!(chosen.agent_panes, Some(vec!["T-2".into(), "T-1".into()]));
    assert_eq!(chosen.pane_layout, PaneLayout::Four);
    let default = ViewState::parse(r#"{"agentPanes": null, "paneLayout": "9"}"#);
    assert_eq!(default.agent_panes, None);
    assert_eq!(default.pane_layout, PaneLayout::Auto);
}

#[test]
fn remembers_one_base_per_project_and_blurs_by_toggle() {
    let mut state = ViewState::default();
    state.remember_base("r1", "main");
    state.remember_base("r2", "dev");
    state.remember_base("r1", "release");
    assert_eq!(state.last_base("r1"), Some("release"));
    assert_eq!(state.last_base("r3"), None);
    state.toggle_blurred("r1");
    state.toggle_blurred("r2");
    state.toggle_blurred("r1");
    assert_eq!(state.blurred, ["r2"]);
    state.set_sidebar_width(100.0);
    assert_eq!(state.sidebar_width, SIDEBAR_MIN);
    state.set_details_width(900.0);
    assert_eq!(state.details_width, DETAILS_MAX);
}

#[test]
fn the_data_folder_follows_each_os() {
    let env = |name: &str| match name {
        "HOME" => Some("/Users/an".into()),
        "APPDATA" => Some("C:\\Users\\an\\AppData\\Roaming".into()),
        _ => None,
    };
    let none = |_: &Path| false;
    assert_eq!(
        folder_for("macos", env, none),
        Some(PathBuf::from(
            "/Users/an/Library/Application Support/Natamux"
        ))
    );
    assert_eq!(
        folder_for("windows", env, none),
        Some(PathBuf::from("C:\\Users\\an\\AppData\\Roaming").join("Natamux"))
    );
    assert_eq!(
        folder_for("linux", env, none),
        Some(PathBuf::from("/Users/an/.config/Natamux"))
    );
    let xdg = |name: &str| (name == "XDG_CONFIG_HOME").then(|| "/data".into());
    assert_eq!(
        folder_for("linux", xdg, none),
        Some(PathBuf::from("/data/Natamux"))
    );
    assert_eq!(folder_for("macos", |_| None, none), None);
}

#[test]
fn the_app_dir_variable_moves_the_folder_on_every_os() {
    let env = |value: &'static str| {
        move |name: &str| match name {
            "NATAMUX_APP_DIR" => Some(value.into()),
            "HOME" => Some("/Users/an".into()),
            "LOCALAPPDATA" => Some("C:\\Users\\an\\AppData\\Local".into()),
            _ => None,
        }
    };
    let none = |_: &Path| false;
    assert_eq!(
        folder_for("macos", env("/tmp/box/natamux"), none),
        Some(PathBuf::from("/tmp/box/natamux"))
    );
    assert_eq!(
        folder_for("linux", env("/tmp/box"), none),
        Some(PathBuf::from("/tmp/box"))
    );
    assert_eq!(
        folder_for("windows", env("C:\\box"), none),
        Some(PathBuf::from("C:\\box"))
    );
    // Empty: the normal folder. Relative: no folder, never the real one.
    assert_eq!(
        folder_for("macos", env(""), none),
        Some(PathBuf::from(
            "/Users/an/Library/Application Support/Natamux"
        ))
    );
    assert_eq!(folder_for("macos", env("box"), none), None);
    assert_eq!(folder_for("linux", env("box"), none), None);
    assert_eq!(folder_for("windows", env("box"), none), None);
}

#[test]
fn the_windows_data_folder_is_local_unless_only_the_old_roaming_one_exists() {
    let env = |name: &str| match name {
        "LOCALAPPDATA" => Some("C:\\Users\\an\\AppData\\Local".into()),
        "APPDATA" => Some("C:\\Users\\an\\AppData\\Roaming".into()),
        _ => None,
    };
    let local = PathBuf::from("C:\\Users\\an\\AppData\\Local").join("Natamux");
    let roaming = PathBuf::from("C:\\Users\\an\\AppData\\Roaming").join("Natamux");
    assert_eq!(folder_for("windows", env, |_| false), Some(local.clone()));
    assert_eq!(folder_for("windows", env, |_| true), Some(local.clone()));
    let only_roaming = |path: &Path| path == roaming;
    assert_eq!(
        folder_for("windows", env, only_roaming),
        Some(roaming.clone())
    );
    let both_with_data = |path: &Path| path == roaming || path.starts_with(&local);
    assert_eq!(
        folder_for("windows", env, both_with_data),
        Some(local.clone())
    );
}

#[test]
fn opens_the_details_of_a_task_on_its_progress() {
    let mut view = ViewState {
        details_view: Some(DetailsView::Details),
        ..ViewState::default()
    };
    view.details_open = false;
    view.show_progress();
    assert_eq!(view.details_view, Some(DetailsView::Progress));
    assert!(view.details_open);
}

#[test]
fn the_changes_tab_starts_with_the_defaults_of_the_web() {
    let state = ViewState::parse("{}");
    assert!(state.tabs.is_empty());
    assert_eq!(state.changes_view, FileViewMode::List);
    assert_eq!(state.files_width, 260);
    assert_eq!(
        state.diff,
        DiffFlags {
            side_by_side: true,
            collapse_unchanged: true,
            ignore_whitespace: true,
            show_moves: false,
            wrap_prose: true,
            wrap_code: false,
            show_whitespace: false,
        }
    );
    assert_eq!(state, ViewState::default());
}

#[test]
fn reads_the_tabs_the_view_and_the_flags_of_the_changes_tab() {
    let state = ViewState::parse(
        r#"{"tabs": {"T-1": "terminal", "T-2": "changes", "T-3": "history"},
            "changesView": "tree", "filesWidth": 330,
            "diff": {"sideBySide": false, "showMoves": true}}"#,
    );
    assert_eq!(state.tab_of("T-1"), Some(WorkspaceTab::Terminal));
    assert_eq!(state.tab_of("T-2"), Some(WorkspaceTab::Changes));
    // History over main (T-0231) is remembered as Changes is.
    assert_eq!(state.tab_of("T-3"), Some(WorkspaceTab::History));
    assert_eq!(state.tab_of("T-4"), None);
    assert_eq!(state.changes_view, FileViewMode::Tree);
    assert_eq!(state.files_width, 330);
    assert!(!state.diff.side_by_side && state.diff.show_moves);
    assert!(state.diff.collapse_unchanged && state.diff.wrap_prose);
}

#[test]
fn a_bad_value_of_the_changes_tab_is_its_default() {
    let state = ViewState::parse(
        r#"{"tabs": {"T-1": "docs", "T-2": "editor", "T-3": "nope", "T-4": 3, "T-5": "changes"},
            "changesView": "grid", "filesWidth": "wide", "diff": {"wrapCode": "yes", "showMoves": 1}}"#,
    );
    assert_eq!(
        state.tabs,
        vec![
            ("T-1".into(), WorkspaceTab::Docs),
            ("T-5".into(), WorkspaceTab::Changes)
        ]
    );
    assert_eq!(state.changes_view, FileViewMode::List);
    assert_eq!(state.files_width, FILES_DEFAULT);
    assert_eq!(state.diff, DiffFlags::default());
    let all = ViewState::parse(r#"{"tabs": [1], "changesView": 4, "diff": "x"}"#);
    assert_eq!(all, ViewState::default());
}

#[test]
fn the_files_width_stays_between_200_and_420() {
    assert_eq!(ViewState::parse(r#"{"filesWidth": 50}"#).files_width, 200);
    assert_eq!(ViewState::parse(r#"{"filesWidth": 9000}"#).files_width, 420);
    assert_eq!(ViewState::parse(r#"{"filesWidth": -5}"#).files_width, 200);
    let mut state = ViewState::default();
    state.set_files_width(100);
    assert_eq!(state.files_width, 200);
    state.set_files_width(500);
    assert_eq!(state.files_width, 420);
}

#[test]
fn keeps_the_newest_200_tabs() {
    let tabs: Map<String, Value> = (0..205)
        .map(|at| (format!("T-{at}"), Value::from("changes")))
        .collect();
    let state = ViewState::parse(&json!({ "tabs": tabs }).to_string());
    assert_eq!(state.tabs.len(), 200);
    assert_eq!(state.tabs[0].0, "T-5");
    assert_eq!(state.tab_of("T-204"), Some(WorkspaceTab::Changes));
}

#[test]
fn remembers_the_last_tab_of_each_workspace_in_the_file() {
    let mut state = ViewState::default();
    state.remember_tab("T-1", WorkspaceTab::Changes);
    state.remember_tab("T-2", WorkspaceTab::Docs);
    state.remember_tab("T-1", WorkspaceTab::Terminal);
    assert_eq!(state.tab_of("T-1"), Some(WorkspaceTab::Terminal));
    assert_eq!(state.tab_of("T-2"), Some(WorkspaceTab::Docs));
    assert_eq!(ViewState::parse(&state.to_json()).tabs, state.tabs);
}

#[test]
fn does_not_remember_the_editor_tab_which_needs_an_open_file() {
    let mut state = ViewState::default();
    state.remember_tab("T-1", WorkspaceTab::Terminal);
    state.remember_tab("T-1", WorkspaceTab::Editor);
    assert_eq!(state.tab_of("T-1"), Some(WorkspaceTab::Terminal));
}

#[test]
fn keeps_a_remembered_docs_tab_after_a_reload() {
    let state = ViewState::parse(r#"{"tabs": {"T-0001": "docs"}}"#);
    assert_eq!(state.tab_of("T-0001"), Some(WorkspaceTab::Docs));
    assert_eq!(ViewState::parse(&state.to_json()).tabs, state.tabs);
}

#[test]
fn opens_the_details_of_a_task_on_its_files_and_remembers_that_view() {
    let mut state = ViewState {
        details_open: false,
        ..ViewState::default()
    };
    state.show_files();
    assert!(state.details_open);
    assert_eq!(state.details_view, Some(DetailsView::Files));
    assert_eq!(
        ViewState::parse(&state.to_json()).details_view,
        Some(DetailsView::Files)
    );
}

#[test]
fn keeps_the_docs_view_mode_and_starts_on_rendered() {
    assert!(!ViewState::default().docs_source);
    assert!(ViewState::parse(r#"{"docsSource": true}"#).docs_source);
    assert!(!ViewState::parse(r#"{"docsSource": "source"}"#).docs_source);
}

#[test]
fn follows_the_tab_that_the_user_picks_in_the_open_workspace_only() {
    use crate::workspaces::workspace_rules::shown_after_remember;
    let mut view = ViewState::default();
    let open = Some("T-0001");
    let shown = shown_after_remember(open, WorkspaceTab::Terminal, "T-0001", WorkspaceTab::Docs);
    view.remember_tab("T-0001", WorkspaceTab::Docs);
    assert_eq!(shown, WorkspaceTab::Docs);
    let shown = shown_after_remember(open, shown, "T-0002", WorkspaceTab::Changes);
    view.remember_tab("T-0002", WorkspaceTab::Changes);
    assert_eq!(shown, WorkspaceTab::Docs);
    assert_eq!(view.tab_of("T-0002"), Some(WorkspaceTab::Changes));
}

#[test]
fn drops_a_remembered_progress_or_editor_tab_which_is_gone() {
    let view =
        ViewState::parse(r#"{"tabs":{"T-0001":"progress","T-0002":"editor","T-0003":"docs"}}"#);
    assert_eq!(view.tabs, vec![("T-0003".to_string(), WorkspaceTab::Docs)]);
}

#[test]
fn remembers_no_tab_when_the_stored_tabs_are_broken() {
    for broken in [
        r#"{"tabs":"{oops"}"#,
        r#"{"tabs":[1,2]}"#,
        r#"{"tabs":{"T-0001":3}}"#,
    ] {
        assert!(ViewState::parse(broken).tabs.is_empty(), "{broken}");
    }
}

#[test]
fn keeps_the_progress_layout_in_the_file() {
    let state = ViewState::parse(r#"{"layout": "progress"}"#);
    assert_eq!(state.layout, Layout::Progress);
    assert!(state.to_json().contains(r#""layout": "progress""#));
    let again = ViewState::parse(&state.to_json());
    assert_eq!(again.layout, Layout::Progress);
}

#[test]
fn keeps_the_theme_the_text_size_the_terminal_font_and_the_recent_workspaces() {
    let state = ViewState::parse(
        r#"{"theme":"light","uiSize":"compact","terminalFont":{"size":18},"recent":["T-3","T-1"]}"#,
    );
    assert_eq!(state.theme, "light");
    assert_eq!(state.ui_size, "compact");
    assert_eq!(state.terminal_font, Some(serde_json::json!({ "size": 18 })));
    assert_eq!(state.recent, ["T-3", "T-1"]);
    let default = ViewState::parse(r#"{"theme":3,"terminalFont":"Menlo"}"#);
    assert_eq!(default.theme, "system");
    assert_eq!(default.ui_size, "default");
    assert_eq!(default.terminal_font, None);
}

#[test]
fn keeps_the_extra_extensions_and_drops_wrong_entries() {
    let state = ViewState::parse(
        r#"{"fileAssociations":{".PHPX":"PHP","inc":"php","bad":3,"":"PHP","x":"Cobol"}}"#,
    );
    let pairs: Vec<(&str, &str)> = state
        .file_associations
        .iter()
        .map(|(from, to)| (from.as_str(), to.as_str()))
        .collect();
    assert_eq!(pairs, [("phpx", "PHP"), ("inc", "PHP")]);
    assert!(state.to_json().contains(r#""phpx": "PHP""#));
    // An old file without them, and a wrong value, give none.
    assert!(ViewState::parse("{}").file_associations.is_empty());
    assert!(
        ViewState::parse(r#"{"fileAssociations":"phpx=php"}"#)
            .file_associations
            .is_empty()
    );
}

#[test]
fn keeps_the_zoom_level_and_reads_a_bad_one_as_the_nearest_level_or_zero() {
    let state = ViewState::parse(r#"{"zoomLevel":2}"#);
    assert_eq!(state.zoom_level, 2);
    assert!(state.to_json().contains(r#""zoomLevel": 2"#));
    for (raw, level) in [
        ("{}", 0),
        (r#"{"zoomLevel":"big"}"#, 0),
        (r#"{"zoomLevel":99}"#, 5),
        (r#"{"zoomLevel":-1e30}"#, -3),
        (r#"{"zoomLevel":1.4}"#, 1),
    ] {
        assert_eq!(ViewState::parse(raw).zoom_level, level, "{raw}");
    }
}

#[test]
fn keeps_the_theme_of_each_look_and_drops_a_name_it_does_not_offer() {
    let state = ViewState::parse(r#"{"lightTheme":"GitHub Light","darkTheme":"Dracula"}"#);
    assert_eq!(state.themes.light, "GitHub Light");
    assert_eq!(state.themes.dark, "Dracula");
    let text = state.to_json();
    assert!(text.contains(r#""lightTheme": "GitHub Light""#), "{text}");
    assert!(text.contains(r#""darkTheme": "Dracula""#), "{text}");
    let unknown = ViewState::parse(r#"{"lightTheme":"Dracula","darkTheme":"Monokai"}"#);
    assert_eq!(unknown.themes, ThemeNames::default());
    assert_eq!(ViewState::parse("{}").themes.dark, "Natamux Dark");
}

/// T-0158 review 1: the details dock is one saved flag, as a Zed dock, so a tab never closes it.
/// Showing Changes closed it before (main under 900), for every task and after a restart too.
#[test]
fn showing_the_changes_tab_keeps_the_details_dock_open() {
    let mut state = ViewState::default();
    state.remember_tab("T-1", WorkspaceTab::Changes);
    assert!(state.details_open);
    assert!(ViewState::parse(&state.to_json()).details_open);
}

#[test]
fn keeps_the_version_of_the_last_release_notes() {
    let state = ViewState::parse(r#"{"whatsNewSeen":"1.0.19"}"#);
    assert_eq!(state.whats_new_seen.as_deref(), Some("1.0.19"));
    assert_eq!(ViewState::parse(&state.to_json()), state);
    assert_eq!(ViewState::parse("{}").whats_new_seen, None);
    assert_eq!(
        ViewState::parse(r#"{"whatsNewSeen":7}"#).whats_new_seen,
        None
    );
}

/// T-0316: an older file has neither flag; both start off.
#[test]
fn whitespace_and_clean_on_save_start_off_and_read_back() {
    let old = ViewState::parse(r#"{"diff": {"sideBySide": false}}"#);
    assert!(!old.diff.show_whitespace && !old.clean_on_save);
    let new = ViewState::parse(r#"{"diff": {"showWhitespace": true}, "cleanOnSave": true}"#);
    assert!(new.diff.show_whitespace && new.clean_on_save);
    assert_eq!(ViewState::parse(&new.to_json()), new);
}

/// T-0445 P4: a bad size or line height loads as the nearest good value, and both are written.
#[test]
fn the_editor_font_starts_at_13_comfortable_and_reads_back() {
    let size = |json: &str| ViewState::parse(json).editor_font.size;
    assert_eq!(ViewState::parse("{}").editor_font, EditorFont::default());
    assert_eq!(size(r#"{"editorFontSize": 4}"#), 8.);
    assert_eq!(size(r#"{"editorFontSize": 99}"#), 32.);
    assert_eq!(size(r#"{"editorFontSize": "x"}"#), 13.);
    let odd = ViewState::parse(r#"{"editorLineHeight": "tight"}"#);
    assert_eq!(odd.editor_font.line_height, LineHeight::Comfortable);
    let set = ViewState::parse(r#"{"editorFontSize": 16, "editorLineHeight": "standard"}"#);
    let saved: Value = serde_json::from_str(&set.to_json()).unwrap();
    assert_eq!(saved["editorFontSize"], json!(16.0));
    assert_eq!(saved["editorLineHeight"], json!("standard"));
    assert_eq!(ViewState::parse(&set.to_json()), set);
}

#[test]
fn show_root_folder_starts_on_and_reads_back() {
    assert!(ViewState::parse("{}").show_root_folder);
    assert!(ViewState::parse(r#"{"showRootFolder": "no"}"#).show_root_folder);
    let off = ViewState::parse(r#"{"showRootFolder": false}"#);
    assert!(!off.show_root_folder);
    let saved: Value = serde_json::from_str(&off.to_json()).unwrap();
    assert_eq!(saved["showRootFolder"], json!(false));
}

/// T-0468: a `view.json` of an older version has no `codeIndex`, so the index is off.
#[test]
fn the_code_index_starts_off_and_reads_back() {
    assert!(!ViewState::default().code_index);
    assert!(!ViewState::parse("{}").code_index);
    assert!(!ViewState::parse(r#"{"codeIndex": "yes"}"#).code_index);
    let off: Value = serde_json::from_str(&ViewState::default().to_json()).unwrap();
    assert_eq!(off["codeIndex"], json!(false));
    let on = ViewState::parse(r#"{"codeIndex": true}"#);
    assert!(on.code_index);
    let saved: Value = serde_json::from_str(&on.to_json()).unwrap();
    assert_eq!(saved["codeIndex"], json!(true));
    assert_eq!(ViewState::parse(&on.to_json()), on);
}

#[test]
fn label_colours_are_read_back_and_a_bad_index_is_dropped() {
    let state = ViewState::parse(
        r#"{"labelColors": {"ui": 4, "bug": 12, "big": 13, "neg": -1, "text": "x", "": 2}}"#,
    );
    assert_eq!(
        state.label_colors,
        BTreeMap::from([("bug".to_owned(), 12), ("ui".to_owned(), 4)])
    );
    assert_eq!(ViewState::parse(&state.to_json()), state);
    assert!(ViewState::parse("{}").label_colors.is_empty());
}

#[test]
fn a_label_colour_is_set_by_normalised_name_and_reset() {
    let mut state = ViewState::default();
    state.set_label_color("  UI ", 4);
    state.set_label_color("bug", 13);
    assert_eq!(state.label_colors, BTreeMap::from([("ui".to_owned(), 4)]));
    state.set_label_color("ui", 7);
    assert_eq!(state.label_colors.get("ui"), Some(&7));
    state.reset_label_color("Ui");
    assert!(state.label_colors.is_empty());
}
