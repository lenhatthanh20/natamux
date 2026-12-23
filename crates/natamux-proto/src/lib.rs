//! Wire types of the Natamux daemon's HTTP and WebSocket API (L0). These Rust types are the source
//! of truth; names and values are kept from the old TypeScript schemas, so clients stay compatible.

pub mod agents {
    pub mod activity;
    pub mod claude_code;
    pub mod custom;
    pub mod limits;
    pub mod model;
    pub mod start;
}
pub mod events {
    pub mod kind;
    pub mod notice_reason;
    pub mod resume_plan;
    pub mod task_event;
}
pub mod projects {
    pub mod agent_settings;
    pub mod issues;
    pub mod mobile;
    pub mod repo;
    pub mod repo_trust;
    pub mod security;
    pub mod settings_rules;
}
pub mod stages {
    pub mod actions;
    pub mod capabilities;
    pub mod catalog;
    mod catalog_text;
    pub mod context_rules;
    mod field_rules;
    pub mod pipeline_rules;
    pub mod position;
    pub mod progress;
    pub mod prompt;
    pub mod resolve;
    pub mod schema;
    pub mod terminal_lane;
}
pub mod tasks {
    pub mod attachments;
    pub mod data_files;
    pub mod job;
    pub mod label_names;
    pub mod open_question;
    pub mod ports;
    pub mod question;
    pub mod search;
    pub mod slot_wait;
    pub mod started_with;
    pub mod task;
    pub mod template;
}
pub mod terminals {
    pub mod ended;
    pub mod history;
    pub mod list;
    pub mod messages;
    pub mod query;
    pub mod text;
}
pub mod workspaces {
    pub mod changes;
    pub mod files;
    pub mod review_comments;
    pub mod search;
    pub mod symbols;
    pub mod viewed_files;
    pub mod workspace;
}
