//! The Rust daemon (L2): the HTTP and WebSocket server, auth, and the terminals (phase 4, part 1
//! of `docs/plan-rust-migration.md`), the tasks (part 2), the stage engine with agent start
//! (part 3), the hooks, signals, activity and usage of the agents (part 4), and the workspaces, git
//! and GitHub (part 5). It answers as the Node daemon in `packages/daemon` does.

pub mod agents {
    pub mod access_revoke;
    mod agent_exit;
    pub mod agent_gone;
    pub(crate) mod claude_settings;
    mod codex_turns;
    pub mod custom_agents;
    pub mod errors;
    pub mod failure_cause;
    pub mod generic_signals;
    mod hook_activity;
    pub mod hook_config_watch;
    mod hook_moves;
    #[cfg(test)]
    mod hook_paths;
    pub mod hook_service;
    mod hook_stages;
    mod hook_turns;
    mod hook_usage;
    mod hook_waits;
    pub mod idle_pause;
    pub mod lane_report;
    pub mod launch_guard;
    pub mod launch_policy_check;
    pub(crate) mod launch_text;
    pub mod notice_shells;
    pub mod notices;
    mod open_dialog;
    pub mod parent_verbs;
    pub mod pasted_prompt;
    pub mod question_rules;
    pub mod questions;
    pub mod runner;
    pub mod silent_turns;
    pub mod task_access;
    mod usage_file;
    pub mod usage_service;
}
pub mod config;
pub mod github {
    pub mod issue_importer;
    pub mod issue_linker;
    pub mod pull_request_watcher;
}
pub mod http {
    pub mod agent_actions;
    pub mod agent_grants;
    pub mod agent_rules;
    pub mod auth;
    pub mod body;
    pub mod edge_rules;
    pub mod errors;
    pub mod event_socket;
    pub mod health;
    pub mod routes {
        pub mod agent_fields;
        pub mod agent_views;
        pub mod agents;
        pub mod github;
        pub mod launch_check;
        pub mod mobile;
        pub mod projects;
        pub mod questions;
        pub mod review_comments;
        pub mod security;
        pub mod stages;
        pub mod support;
        pub mod tasks;
        pub mod terminals;
        pub mod workspace_body;
        pub mod workspace_files;
        pub mod workspace_rights;
        pub mod workspace_search;
        pub mod workspace_symbols;
        pub mod workspaces;
    }
    pub mod server;
    pub mod terminal_socket;
}
pub mod mobile {
    mod answers;
    mod approve;
    pub mod audit;
    mod changes;
    pub mod devices;
    pub mod edge;
    mod list;
    pub mod listener;
    mod new_task;
    mod page_files;
    pub mod pairing;
    mod push;
    mod push_send;
    mod push_sign;
    pub mod routes;
    mod screen;
    pub mod settings;
    mod stop;
    mod subtasks;
    mod waits;
}
pub mod projects {
    pub mod errors;
    pub mod repo_add;
    pub mod repo_store;
    pub mod repo_trust;
    pub mod repo_trust_files;
    pub mod repo_trust_worktree;
    pub mod repos;
    pub mod settings;
    pub mod settings_parse;
    pub mod settings_trim;
}
pub mod privacy {
    pub mod audit;
    pub mod retention;
    pub mod support_bundle;
}
pub mod security {
    pub mod store;
}
pub mod shared {
    pub mod accept;
    pub mod event_bus;
    pub mod jobs;
    pub mod map_limit;
    pub mod scheduler;
    pub mod slug;
    pub mod ttl_cache;
    pub mod turns;
}
pub mod terminals {
    pub mod input_trace;
    pub mod isolation;
    pub mod isolation_network;
    pub mod isolation_plan;
    pub mod limits;
    pub mod login_path;
    pub mod open_shells;
    mod open_shells_pause;
    mod open_shells_sync;
    pub mod open_shells_write;
    pub mod screen_files;
    pub mod service;
    pub mod service_rows;
    pub mod service_typing;
    pub mod session_input;
    pub mod session_lifecycle;
    pub mod session_output;
    pub mod session_snapshot;
    pub mod session_trim;
    pub mod shell_files;
    pub mod shells;
    pub mod tickets;
    pub mod types;
}
pub mod stages {
    pub mod act;
    mod agent_slots;
    mod branch_path;
    pub mod ci_approval;
    pub mod context;
    pub mod cut_turns;
    pub mod errors;
    mod gate;
    mod gate_ci;
    pub mod isolated_command;
    pub mod launcher;
    mod launcher_resume;
    pub mod picked_agent;
    mod removal_hold;
    mod resume_plans;
    pub mod run;
    pub mod runner;
    mod setup_hold;
    pub mod shells;
    mod shells_finish;
    pub mod stage_tickets;
    pub mod start_prompt;
    mod subtask_work;
    mod typing;
}
pub mod start;
pub mod start_privacy;
pub mod tasks {
    pub mod errors;
    pub mod helpers;
    pub(crate) mod model_note;
    mod picked_steps;
    pub mod purge;
    pub mod records;
    mod records_ci;
    mod removal;
    pub mod search;
    pub mod service;
    pub mod step_memo;
    pub mod store;
    pub mod templates;
    pub mod upload;
}
pub mod workspaces {
    pub mod agent_once;
    pub mod branch_name;
    pub mod branch_sync;
    pub mod change_lists;
    pub mod changes;
    pub mod cleanup_script;
    pub mod create;
    pub mod create_repair;
    pub mod delete_task;
    pub mod diff_stats;
    pub mod dirty;
    pub mod draft_agent;
    pub mod errors;
    pub mod fan_out;
    pub mod fetch_share;
    pub mod files;
    pub mod kept_files;
    pub mod main_checkout;
    pub mod new_workspace;
    pub mod publish;
    pub mod remove;
    pub mod remove_merged;
    pub mod replace;
    pub mod review_comments;
    pub mod search;
    pub mod service;
    pub mod setup_script;
    pub mod trash;
    pub mod viewed_files;
    pub mod symbols {
        pub mod api;
        pub mod blobs;
        pub mod free_memory;
        pub mod maps;
        pub mod parse;
        pub mod queue;
        pub mod resolve;
        pub mod resolve_files;
        pub mod usages;
        pub mod worktree;
    }
}
