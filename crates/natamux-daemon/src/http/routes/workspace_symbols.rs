//! The code index routes (T-0434): where a name is defined, the search of Go to Symbol in
//! Workspace, and how far the index of a worktree is. A request waits while the worktree builds.

use std::sync::Arc;

use hyper::StatusCode;
use natamux_core::zod::{Issue, Issues, Rule, string};
use natamux_proto::workspaces::symbols::{DefinitionQuery, UsageQuery};
use serde_json::{Value, json};

use crate::http::errors::Answer;
use crate::http::routes::workspace_files::{param, parsed};
use crate::http::routes::workspaces::answer;
use crate::http::server::{AppState, query_value};

const MAX_TEXT: usize = 1024;
const MAX_TYPES: usize = 4096;
const USAGE_KINDS: [&str; 6] = ["class", "function", "method", "const", "property", "other"];

fn to_value<T: serde::Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

/// A text parameter; a missing one is empty.
fn text(query: &str, key: &str, max: usize, issues: &mut Issues) -> Option<String> {
    match query_value(query, key) {
        None => Some(String::new()),
        Some(value) => string(Some(&value), &[json!(key)], &[Rule::Max(max)], issues),
    }
}

/// An optional name: missing or empty is None.
fn named(query: &str, key: &str, issues: &mut Issues) -> Option<Option<String>> {
    text(query, key, MAX_TEXT, issues).map(|value| (!value.is_empty()).then_some(value))
}

fn definition_query(query: &str, issues: &mut Issues) -> Option<DefinitionQuery> {
    let name = string(
        query_value(query, "name").as_ref(),
        &[json!("name")],
        &[Rule::Min(1), Rule::Max(MAX_TEXT)],
        issues,
    );
    let want = text(query, "want", MAX_TEXT, issues);
    let class = named(query, "class", issues);
    let self_class = named(query, "selfClass", issues);
    let call_class = named(query, "callClass", issues);
    let call_name = named(query, "callName", issues);
    let from = text(query, "from", MAX_TEXT, issues);
    let types = text(query, "types", MAX_TYPES, issues);
    let prop_class = named(query, "propClass", issues);
    let prop_name = named(query, "propName", issues);
    let with_line = query_value(query, "withLine") == Some(Value::String("true".into()));
    Some(DefinitionQuery {
        name: name?,
        want: want?,
        class: class?,
        self_class: self_class?,
        call_class: call_class?,
        call_name: call_name?,
        from: from?,
        types: types?,
        prop_class: prop_class?,
        prop_name: prop_name?,
        with_line,
    })
}

/// A row or a column: missing is 0.
fn number(query: &str, key: &str, issues: &mut Issues) -> Option<u32> {
    let value = text(query, key, 10, issues)?;
    if value.is_empty() {
        return Some(0);
    }
    let found = value.parse::<u32>().ok();
    if found.is_none() {
        let message = format!("{key}: Expected a number");
        issues.push(Issue::custom(&[json!(key)], &message));
    }
    found
}

fn usage_query(query: &str, issues: &mut Issues) -> Option<UsageQuery> {
    let name = string(
        query_value(query, "name").as_ref(),
        &[json!("name")],
        &[Rule::Min(1), Rule::Max(MAX_TEXT)],
        issues,
    );
    let kind = text(query, "kind", MAX_TEXT, issues);
    if let Some(kind) = kind.as_deref()
        && !USAGE_KINDS.contains(&kind)
    {
        let message = "kind: Expected class, function, method, const, property or other";
        issues.push(Issue::custom(&[json!("kind")], message));
    }
    let class = named(query, "class", issues);
    let path = text(query, "path", MAX_TEXT, issues);
    let row = number(query, "row", issues);
    let column = number(query, "column", issues);
    let after = text(query, "after", MAX_TEXT, issues);
    let types = text(query, "types", MAX_TYPES, issues);
    Some(UsageQuery {
        name: name?,
        kind: kind.filter(|kind| USAGE_KINDS.contains(&kind.as_str()))?,
        class: class?,
        path: path?,
        row: row?,
        column: column?,
        after: after?,
        types: types?,
    })
}

pub async fn definitions(state: Arc<AppState>, id: String, query: &str) -> Answer {
    let id = match param(&id) {
        Ok(id) => id,
        Err(answer) => return *answer,
    };
    let query = match parsed(|issues| definition_query(query, issues)) {
        Ok(query) => query,
        Err(answer) => return *answer,
    };
    answer(StatusCode::OK, move || {
        Ok(to_value(&state.workspaces.symbol_definitions(&id, &query)?))
    })
    .await
}

pub async fn usages(state: Arc<AppState>, id: String, query: &str) -> Answer {
    let id = match param(&id) {
        Ok(id) => id,
        Err(answer) => return *answer,
    };
    let query = match parsed(|issues| usage_query(query, issues)) {
        Ok(query) => query,
        Err(answer) => return *answer,
    };
    answer(StatusCode::OK, move || {
        Ok(to_value(&state.workspaces.symbol_usages(&id, &query)?))
    })
    .await
}

pub async fn search(state: Arc<AppState>, id: String, query: &str) -> Answer {
    let id = match param(&id) {
        Ok(id) => id,
        Err(answer) => return *answer,
    };
    let (text_query, types) = match parsed(|issues| {
        let found = text(query, "query", MAX_TEXT, issues);
        let types = text(query, "types", MAX_TYPES, issues);
        found.zip(types)
    }) {
        Ok(found) => found,
        Err(answer) => return *answer,
    };
    answer(StatusCode::OK, move || {
        Ok(to_value(&state.workspaces.symbol_search(
            &id,
            &text_query,
            &types,
        )?))
    })
    .await
}

/// The app's custom extensions, sent when it connects and when the setting changes: the index
/// is built with them at once, not at the first lookup.
async fn set_types(state: Arc<AppState>, query: &str) -> Answer {
    let types = match parsed(|issues| text(query, "types", MAX_TYPES, issues)) {
        Ok(types) => types,
        Err(answer) => return *answer,
    };
    answer(StatusCode::OK, move || {
        state.workspaces.set_symbol_types(&types);
        Ok(json!({}))
    })
    .await
}

/// The switch of the code index, sent when the app connects and when the setting changes.
async fn set_enabled(state: Arc<AppState>, query: &str) -> Answer {
    let on = match parsed(|issues| {
        let on = match query_value(query, "on").as_ref().and_then(Value::as_str) {
            Some("true") => Some(true),
            Some("false") => Some(false),
            _ => None,
        };
        if on.is_none() {
            issues.push(Issue::custom(&[json!("on")], "on: Expected true or false"));
        }
        on
    }) {
        Ok(on) => on,
        Err(answer) => return *answer,
    };
    answer(StatusCode::OK, move || {
        state.workspaces.set_index_enabled(on);
        Ok(json!({}))
    })
    .await
}

/// `PUT /symbols/types` and `PUT /symbols/enabled`: one arm of the router for both.
pub async fn put(state: Arc<AppState>, what: &str, query: &str) -> Answer {
    if what == "enabled" {
        set_enabled(state, query).await
    } else {
        set_types(state, query).await
    }
}

pub async fn state(state: Arc<AppState>, id: String) -> Answer {
    let id = match param(&id) {
        Ok(id) => id,
        Err(answer) => return *answer,
    };
    answer(StatusCode::OK, move || {
        Ok(to_value(&state.workspaces.symbol_state(&id)?))
    })
    .await
}
