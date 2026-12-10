//! The code index routes (T-0434): where a name is defined, the search of Go to Symbol in
//! Workspace, and how far the index of a worktree is. A request waits while the worktree builds.

use std::sync::Arc;

use hyper::StatusCode;
use natamux_core::zod::{Issues, Rule, string};
use natamux_proto::workspaces::symbols::DefinitionQuery;
use serde_json::{Value, json};

use crate::http::errors::Answer;
use crate::http::routes::workspace_files::{param, parsed};
use crate::http::routes::workspaces::answer;
use crate::http::server::{AppState, query_value};

const MAX_TEXT: usize = 1024;
const MAX_TYPES: usize = 4096;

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
    Some(DefinitionQuery {
        name: name?,
        want: want?,
        class: class?,
        self_class: self_class?,
        call_class: call_class?,
        call_name: call_name?,
        from: from?,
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
