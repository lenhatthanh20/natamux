#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

//! Natamux native app (docs/plan-rust-migration.md, phase 3): screen 1 (the app shell, the
//! sidebar, the task table and board) and screen 2 (the workspace, its terminals and the Agents
//! grid), on the daemon's HTTP and WebSocket API.

mod agents {
    pub mod agent_choices;
    pub mod limits_rules;
}
mod app {
    pub mod account_menu;
    pub mod app_log;
    pub mod appearance;
    pub mod appearance_rules;
    pub mod asset_table;
    pub mod assets;
    pub mod clock;
    pub mod command_types;
    pub mod command_when;
    pub mod commands;
    pub mod commands_app;
    pub mod commands_editor;
    pub mod commands_files;
    pub mod commands_git;
    pub mod commands_stages;
    pub mod dashboard;
    pub mod dashboard_changes;
    pub mod dashboard_data;
    pub mod dock_badge;
    pub mod editor_font;
    pub mod fake_daemon;
    pub mod flow_bench;
    pub mod flow_smoke;
    pub mod gate2;
    #[cfg(test)]
    pub mod golden_files;
    pub mod jobs;
    pub mod keep_awake;
    pub mod layout_mode;
    pub mod links;
    pub mod menu_bar;
    pub mod needs_you_announcer;
    pub mod notify;
    pub mod notify_command;
    pub mod notify_pull_request;
    pub mod notify_rules;
    pub mod options;
    pub mod phone_rules;
    pub mod read_pace;
    pub mod security_rules;
    pub mod settings_agents;
    pub mod settings_editor_font;
    pub mod settings_file_types;
    pub mod settings_font;
    pub mod settings_notify_command;
    pub mod settings_reads;
    pub mod settings_rules;
    pub mod settings_theme;
    pub mod settings_view;
    pub mod sheet_rules;
    pub mod shell_rules;
    pub mod shortcut_sheet;
    pub mod shortcut_text;
    pub mod shortcuts;
    pub mod shots;
    pub mod shots_files;
    pub mod shots_input;
    pub mod shots_labels;
    pub mod shots_questions;
    pub mod shots_search;
    pub mod shots_settings;
    pub mod shots_stages;
    pub mod shots_start_task;
    pub mod shots_terminal;
    pub mod shots_text;
    pub mod shots_trust;
    pub mod shown_cache;
    pub mod sign_in;
    pub mod sign_in_rules;
    pub mod smoke;
    pub mod source;
    pub mod status_bar;
    pub mod status_items;
    pub mod status_layout;
    pub mod status_limits;
    pub mod status_menu;
    pub mod status_menu_rules;
    pub mod tab_rules;
    #[cfg(test)]
    pub mod test_driver;
    #[cfg(test)]
    pub mod test_views;
    pub mod text_boxes;
    pub mod theme_catalog;
    #[cfg(test)]
    mod theme_golden_tests;
    pub mod title_bar;
    pub mod update;
    pub mod update_install;
    pub mod update_state;
    pub mod view_rules;
    pub mod view_state;
    pub mod whats_new;
    pub mod whats_new_rules;
    pub mod window;
}
mod bench {
    pub mod bench_view;
}
mod components {
    pub mod agent_badge;
    pub mod button_rows;
    pub mod button_style;
    pub mod chips;
    pub mod colors;
    pub mod confirm;
    #[cfg(test)]
    mod context_menu_tests;
    pub mod detail_section;
    pub mod dialog;
    pub mod dialog_frame;
    #[cfg(test)]
    mod dialog_tests;
    pub mod docs_markdown;
    pub mod empty_state;
    pub mod form;
    #[cfg(test)]
    mod form_tests;
    pub mod glyph;
    pub mod go_to_line;
    pub mod icons;
    pub mod input_rules;
    #[cfg(test)]
    pub mod kit_metrics;
    pub mod label_colors;
    pub mod label_fit;
    pub mod menu;
    #[cfg(test)]
    mod menu_tests;
    pub mod motion;
    pub mod motion_rules;
    pub mod popup_layer;
    pub mod resize_handle;
    pub mod resize_rules;
    pub mod scroll_rules;
    pub mod scrollbars;
    pub mod segmented;
    pub mod settings_card;
    pub mod settings_controls;
    pub mod settings_tile;
    pub mod shape;
    pub mod skeleton;
    pub mod spinner;
    pub mod tab_order;
    pub mod terminals_button;
    pub mod text_size;
    pub mod theme_contrast;
    pub mod timing_rules;
    pub mod toast_rules;
    pub mod toasts;
}
mod daemon {
    pub mod health_proof;
    pub mod process;
    #[cfg(test)]
    mod process_tests;
    pub mod start_async;
    #[cfg(test)]
    mod start_async_tests;
}
mod files {
    pub mod code_index;
    pub mod definition_hints;
    pub mod definitions;
    pub mod draft_store;
    pub mod explorer_tree;
    pub mod file_drafts;
    pub mod file_editor;
    pub mod file_editor_body;
    pub mod file_editor_header;
    pub mod file_editor_nav;
    pub mod file_editor_tools;
    pub mod file_icon_view;
    pub mod file_icons;
    pub mod file_picker;
    pub mod file_picker_match;
    pub mod file_picker_rows;
    pub mod file_picker_rules;
    pub mod file_reads;
    pub mod file_search;
    pub mod file_search_fields;
    pub mod file_search_kept;
    pub mod file_search_moves;
    pub mod file_search_preview;
    pub mod file_search_replace;
    pub mod file_search_rows;
    pub mod file_search_rules;
    pub mod file_status_bar;
    pub mod file_tab_strip;
    pub mod file_tree;
    pub mod file_tree_menu;
    pub mod file_tree_rows;
    pub mod file_types;
    pub mod file_writes;
    pub mod jumper;
    pub mod nav_history;
    pub mod open_files;
    pub mod outline_picker;
    pub mod outline_rules;
    pub mod symbol_picker;
    pub mod usages;
    pub mod usages_popup;
    pub mod usages_rows;
}
mod git {
    pub mod blame_marks;
    pub mod blame_rules;
    pub mod change_rules;
    pub mod change_tree;
    pub mod changes_view;
    pub mod code_target;
    pub mod comment_rules;
    pub mod commit_dialog;
    pub mod commit_rules;
    pub mod diff_arrows;
    pub mod diff_blame;
    #[cfg(test)]
    pub mod diff_cases;
    pub mod diff_cursor;
    pub mod diff_header;
    pub mod diff_hunk_controls;
    pub mod diff_model;
    pub mod diff_rows;
    pub mod diff_rules;
    pub mod diff_view;
    pub mod diff_words;
    pub mod editor_find;
    pub mod editor_find_rules;
    pub mod graph_lanes;
    pub mod graph_layout;
    pub mod gutter_marks;
    pub mod history_view;
    pub mod image_rules;
    pub mod languages;
    pub mod move_rules;
    pub mod review_blocks;
    pub mod review_row;
    pub mod review_rules;
    pub mod rollback_dialog;
    pub mod rollback_rules;
    pub mod whitespace_rules;
}
mod ime {
    pub mod ime_check;
    pub mod word_check;
}
mod palette {
    pub mod fuzzy;
    pub mod jump_rows;
    pub mod palette_layer;
    pub mod palette_list;
    pub mod palette_pick;
    pub mod palette_row;
    pub mod palette_rows;
    pub mod palette_view;
    pub mod task_match;
}
mod perf {
    pub mod draws;
    pub mod overlay;
    pub mod report;
    pub mod stats;
}
mod projects {
    pub mod branch_name_field;
    pub mod general_tab;
    pub mod idle_pause_field;
    pub mod issue_import;
    pub mod issue_rules;
    pub mod issues_tab;
    pub mod json_tab;
    pub mod project_rules;
    pub mod project_settings_page;
    pub mod projects_dialog;
    pub mod rename_project_dialog;
    pub mod repo_trust_dialog;
    pub mod send_backs_field;
    pub mod settings_bar;
    pub mod settings_header;
    pub mod settings_tab_rules;
    pub mod settings_tabs;
    pub mod settings_text;
    pub mod settings_writes;
    pub mod welcome;
    pub mod welcome_rules;
}
mod sidebar {
    pub mod blur_bar;
    pub mod blur_image;
    pub mod card_labels;
    pub mod card_rules;
    pub mod comet;
    pub mod project_buttons;
    pub mod project_color;
    pub mod project_header;
    pub mod project_moves;
    pub mod pull_request_text;
    pub mod row_menu;
    pub mod shell_rows;
    pub mod sidebar;
    pub mod sidebar_sort;
    pub mod sidebar_text;
    pub mod sidebar_tree;
    pub mod snapshot_memo;
    pub mod task_card;
    pub mod task_card_open;
    pub mod tree_entries;
    pub mod tree_keys;
    pub mod tree_lines;
    pub mod tree_model;
    pub mod tree_rename;
    pub mod tree_snapshot;
    pub mod workspace_groups;
    pub mod workspace_row;
    pub mod workspace_tree;
}
mod stages {
    pub mod add_menu;
    pub mod add_stage_dialog;
    pub mod advanced_rules;
    pub mod branch_details;
    pub mod branch_dialog;
    pub mod branch_dialog_fields;
    pub mod branch_dialog_paths;
    pub mod card_rules;
    pub mod ci_approval_rules;
    pub mod custom_stage_dialog;
    pub mod editor_branches;
    pub mod editor_catalog;
    pub mod editor_draft;
    pub mod editor_fields;
    pub mod editor_find;
    #[cfg(test)]
    pub mod editor_fixtures;
    pub mod editor_labels;
    pub mod editor_merge;
    pub mod editor_moves;
    pub mod flow_lines;
    pub mod flow_rules;
    pub mod group_dialog;
    pub mod group_rules;
    pub mod kind_icon;
    pub mod list_rules;
    pub mod overview_rules;
    pub mod path_add;
    pub mod pipeline_editor;
    pub mod pipeline_preview;
    pub mod pipeline_preview_branch;
    pub mod preview_rules;
    pub mod progress_board;
    pub mod progress_board_rules;
    pub mod progress_tab;
    pub mod prompt_field;
    pub mod send_back_dialog;
    pub mod send_back_rules;
    pub mod sheet_rules;
    pub mod skill_rules;
    pub mod source_tag;
    pub mod stage_blocks;
    pub mod stage_card;
    pub mod stage_choices;
    pub mod stage_details;
    pub mod stage_details_fields;
    pub mod stage_fields_view;
    pub mod stage_list;
    pub mod stage_list_menus;
    pub mod stage_marker;
    pub mod stage_options;
    pub mod stage_picker;
    pub mod stage_rows;
    pub mod stage_sheet;
    pub mod stage_sheet_column;
    pub mod stage_sheet_groups;
    pub mod stage_stepper;
    pub mod stage_view_rules;
    pub mod stages_tab;
}

mod tasks {
    pub mod add_subtask_dialog;
    pub mod add_task_dialog;
    pub mod delete_finished;
    pub mod details_commands;
    pub mod details_panel;
    pub mod details_rail;
    pub mod details_rules;
    pub mod edit_form;
    pub mod edit_rules;
    pub mod fan_out_dialog;
    pub mod frozen_order;
    pub mod label_filter;
    pub mod label_filter_rules;
    pub mod label_picker;
    pub mod label_picker_parts;
    pub mod label_picker_rules;
    pub mod pull_request_need;
    pub mod state_filter;
    pub mod state_filter_rules;
    pub mod subtask_rules;
    pub mod summary_rules;
    pub mod table_columns;
    pub mod table_menu;
    pub mod table_rules;
    pub mod task_attention;
    pub mod task_board;
    pub mod task_changes;
    pub mod task_confirms;
    pub mod task_events_rules;
    pub mod task_rules;
    pub mod task_sort;
    pub mod task_table;
    pub mod task_table_cells;
    pub mod task_time;
    pub mod task_view;
    pub mod task_view_rules;
    pub mod tries_rules;
    pub mod usage_rules;
}
mod terminals {
    pub mod agent_panes;
    pub mod drag_copy;
    pub mod file_links;
    pub mod find_rules;
    pub mod pane_drop;
    pub mod pane_facts;
    pub mod pane_grid;
    pub mod pane_header;
    pub mod pane_rules;
    pub mod paste_rules;
    pub mod remote_terminal;
    pub mod shell_panes;
    /// The terminal (docs/plan-mit-license.md S2): `remote_terminal::screen` names it. Some
    /// helpers are for its tests only.
    #[cfg_attr(not(test), allow(dead_code))]
    pub mod term {
        pub mod cell_layout;
        pub mod colors;
        pub mod contrast;
        pub mod element;
        pub mod event_loop;
        pub mod grid_layout;
        pub mod ime;
        pub mod input_bytes;
        pub mod links;
        pub mod model;
        pub mod mouse_report;
        pub mod scrollbar;
        pub mod view;
        pub mod writer;
    }
    pub mod terminal_cache;
    pub mod terminal_find;
    pub mod terminal_font;
    pub mod terminal_pane;
    pub mod terminal_parser;
    pub mod terminal_screen;
    pub mod terminal_size;
    pub mod terminal_tabs;
}
/// The text model of the own text input (docs/plan-mit-license.md S3.3): plain Rust. Some helpers
/// are for its tests only.
#[cfg_attr(not(test), allow(dead_code))]
mod text {
    pub mod minimal;
    pub mod model;
    pub mod motion;
}
/// The own code view (plan S4) and its goldens, recorded on the editor it replaces.
mod text_view {
    mod blink;
    mod code_bar;
    mod code_commands;
    #[cfg(test)]
    mod code_commands_tests;
    mod code_contrast;
    mod code_editor;
    mod code_enter;
    mod code_find;
    mod code_gutter;
    mod code_hint;
    pub mod code_jump;
    mod code_langs;
    mod code_langs_extra;
    mod code_lines_edit;
    /// Change marks in the gutter and on the scrollbar (T-0402).
    pub mod code_marks;
    mod code_menu;
    #[cfg(test)]
    mod code_mouse_tests;
    mod code_occurrences;
    mod code_paint;
    #[cfg(test)]
    mod code_parse_tests;
    mod code_rules;
    mod code_runs;
    mod code_sticky;
    mod code_typing;
    #[cfg(test)]
    mod code_typing_tests;
    /// The code view (docs/plan-mit-license.md S4.3b): the JSON tab and the Docs views.
    pub mod code_view;
    #[cfg(test)]
    mod code_view_tests;
    mod diff_paint;
    /// One side of the own diff view (docs/plan-mit-license.md S6.2).
    pub mod diff_side;
    /// The own text input (docs/plan-mit-license.md S3.3), the default since S3.4.
    #[cfg_attr(not(test), allow(dead_code))]
    pub mod element;
    #[cfg(test)]
    mod ime_tests;
    #[cfg(test)]
    mod mouse_tests;
    #[cfg(test)]
    mod text_box_facade_tests;
    #[cfg(test)]
    mod text_box_tests;
    // The code view uses it; a few parts wait for the editor tab (S4.3c).
    #[cfg_attr(not(test), allow(dead_code))]
    pub mod highlight;
    mod ime;
    /// The outline of a text (docs/plan-mit-license.md S4.3c): Go to symbol and sticky scroll.
    #[cfg_attr(not(test), allow(dead_code))]
    pub mod outline;
    pub mod text_box;
    #[cfg_attr(not(test), allow(dead_code))]
    pub mod text_input;
}
mod workspaces {
    pub mod branches;
    pub mod docs_comments;
    pub mod docs_list;
    #[cfg(test)]
    mod docs_markdown_golden_tests;
    pub mod docs_rules;
    pub mod docs_tab;
    pub mod docs_view;
    pub mod docs_writes;
    pub mod finished_banner;
    pub mod finished_rules;
    pub mod finished_summary;
    pub mod new_workspace_dialog;
    pub mod new_workspace_rules;
    pub mod new_workspace_view_rules;
    pub mod no_workspace;
    pub mod remove_dialog_rules;
    pub mod remove_finished;
    pub mod remove_finished_rules;
    pub mod remove_workspace_dialog;
    pub mod workspace_header;
    pub mod workspace_rules;
    pub mod workspace_view;
    pub mod wrap_up;
    pub mod wrap_up_rules;
}

use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use gpui::{App, WindowHandle};

use app::assets::NatamuxAssets;
use app::dashboard::SavedView;
use app::options::{Options, USAGE};
use app::sign_in::StartProblem;
use app::source::Source;
use app::view_state::{self, ViewState};
use app::window::Root;
use daemon::process::DaemonSlot;
use daemon::start_async::{self, Started};
use natamux_client::{Client, ClientError, Config};

fn main() -> ExitCode {
    perf::report::mark_start();
    if let Err(message) = natamux_client::config::app_dir() {
        eprintln!("natamux-app: {message}");
        return ExitCode::FAILURE;
    }
    daemon::process::make_folder_private();
    app::update::init_offline();
    perf::report::timed("log_trim_ms", app::app_log::trim_at_start);
    let options = match Options::parse(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("{message}\n{USAGE}");
            return ExitCode::FAILURE;
        }
    };
    let fake = options.fake_daemon || options.shot.is_some();
    let owns_daemon = !fake && std::env::var_os("NATAMUX_URL").is_none();
    let owned = Arc::new(Mutex::new(DaemonSlot::default()));
    // The daemon starts beside the fonts and the window, not before them (T-0221 1.1).
    let started = owns_daemon.then(|| start_async::begin(Arc::clone(&owned)));
    let run_owned = Arc::clone(&owned);
    let failed = Arc::new(AtomicBool::new(false));
    let start_failed = Arc::clone(&failed);
    gpui_platform::application()
        .with_assets(NatamuxAssets)
        .run(move |cx| {
            if let Err(error) = start(&options, started, run_owned, &start_failed, cx) {
                eprintln!("natamux-app: {error:#}");
                start_failed.store(true, Ordering::Relaxed);
                // On Linux a quit asked before the event loop runs is lost: ask from a task.
                cx.spawn(async move |cx| cx.update(|cx| cx.quit())).detach();
            }
        });
    app::update_install::finish_quit(&owned);
    if failed.load(Ordering::Relaxed) {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// `started`: the app's own daemon, still starting. `failed`: set by a failed `--smoke` start.
fn start(
    options: &Options,
    started: Option<Started>,
    owned: Arc<Mutex<DaemonSlot>>,
    failed: &Arc<AtomicBool>,
    cx: &mut App,
) -> anyhow::Result<()> {
    perf::report::timed("fonts_ms", || NatamuxAssets.load_fonts(cx))?;
    // The theme, the UI size and the terminal font of view.json apply before the first frame.
    let fake = options.fake_daemon || options.shot.is_some();
    let folder = view_state::folder().filter(|_| !fake);
    let view = match &folder {
        Some(folder) => perf::report::timed("view_state_ms", || view_state::load(folder)),
        None => ViewState::default(),
    };
    let inputs = app::appearance::Inputs {
        flag: options.theme,
        theme_name: options.theme_name,
        shot: options.shot.map(app::options::Shot::name),
    };
    app::appearance::init(inputs, cx);
    app::appearance::apply(&view, cx);
    perf::report::timed("themes_ms", || theme::init(NatamuxAssets, cx))?;
    perf::report::timed("keymap_ms", || app::shortcuts::bind(cx));
    app::shortcuts::set_menus_early(cx);
    perf::overlay::init(cx);
    components::motion::init(options.shot.is_some(), cx);

    // One window: closing it quits. With a bench running, the window quits first instead
    // (app/window.rs), so the quit handler that ends the bench's shells still finds it.
    cx.on_window_closed(|cx, _| {
        if cx.windows().is_empty() {
            cx.quit();
        }
    })
    .detach();
    if let Some(shot) = options.shot {
        app::shots::prepare(shot.steps_of());
    }
    if options.fake_daemon && options.open_task.is_some() {
        app::fake_daemon::shared().clear_jobs();
    }
    let quit_owned = Arc::clone(&owned);
    cx.on_app_quit(move |_| {
        app::update_install::finish_quit(&quit_owned);
        async {}
    })
    .detach();
    let source = source(options, started.is_some());
    let saved = SavedView { view, folder };
    let open = || app::window::open(options, source, saved, cx);
    let window = perf::report::timed("window_open_ms", open)?;
    app::update::set_window(window, cx);
    if !fake && !options.smoke {
        app::update::start_timers(cx);
        app::whats_new::on_start(window, cx);
    }
    if let Some(started) = started {
        let smoke = options.smoke.then(|| Arc::clone(failed));
        start_async::follow(started, window, owned, smoke, cx);
    }
    window.update(cx, |_, window, _| {
        window.on_next_frame(|_, cx| {
            perf::report::mark_first_frame();
            app::shortcuts::set_menus_late(cx);
        })
    })?;
    run_modes(options, window, cx);
    cx.activate(true);
    perf::report::mark_start_done();
    Ok(())
}

/// The CI and bench modes of the flags, on the open window.
fn run_modes(options: &Options, window: WindowHandle<Root>, cx: &mut App) {
    if let Some(shot) = options.shot {
        app::shots::run(window, shot.steps_of(), cx);
    }
    if options.smoke {
        app::smoke::run(
            window,
            options.hold_seconds.is_none(),
            options.fake_daemon,
            cx,
        );
    }
    if let Some(task) = &options.gate2 {
        app::gate2::run(
            window,
            task.clone(),
            options.gate2_terminals,
            options.gate2_output,
            cx,
        );
    }
    if options.bench_flows {
        let only = options.bench_only.clone();
        app::flow_bench::run(window, options.bench_tasks, only, options.bench_repeat, cx);
    }
    if options.fake_daemon && options.bench_tasks_given && !options.bench_flows {
        // Same call as the flows: the idle cost case measures a busy list (motion-cost.sh).
        app::fake_daemon::shared().grow_tasks(options.bench_tasks, 0);
    }
    if options.count_draws {
        perf::draws::start(window, cx);
    }
    if let Some(task) = &options.open_task {
        perf::draws::open_task(window, task.clone(), cx);
    }
    perf::draws::hold(options, window, cx);
}

/// The daemon, or why the app has none: the window then asks for a token, or says why.
/// `owns_daemon`: the app's own daemon still starts; `start_async::follow` hands it over.
fn source(options: &Options, owns_daemon: bool) -> Result<Arc<Source>, StartProblem> {
    // A shot never reads a real daemon.
    if options.fake_daemon || options.shot.is_some() {
        return Ok(Arc::new(Source::FakeDaemon));
    }
    if owns_daemon {
        return Err(StartProblem::Starting);
    }
    let access = app::sign_in::access_file();
    let client = match Config::from_env_with(access.as_deref()) {
        Err(ClientError::NoToken) => return Err(StartProblem::SignIn),
        config => config.and_then(Client::new),
    };
    client
        .map(|client| Arc::new(Source::Daemon(Arc::new(client))))
        .map_err(|error| StartProblem::Down(error.to_string()))
}
