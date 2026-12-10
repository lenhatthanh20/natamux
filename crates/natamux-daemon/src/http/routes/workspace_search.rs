//! Search and replace in files (T-0432): `POST /tasks/:id/search` and `POST /tasks/:id/replace`.
//! The checks here keep a request small and its regex valid before a file is read. The work
//! runs on a blocking thread, as every file route does.

use std::sync::Arc;

use hyper::StatusCode;
use natamux_core::tasks::inputs::task_id_param;
use natamux_core::workspaces::text_find::is_valid;
use natamux_proto::workspaces::search::{ReplaceRequest, SearchQuery};
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::http::errors::{Answer, error_answer, zod_answer};
use crate::http::routes::workspaces::answer;
use crate::http::server::AppState;
use crate::workspaces::search::{is_plain_path, options_of};

const MAX_TERM_CHARS: usize = 1000;
const MAX_MASK_CHARS: usize = 1000;
const MAX_REPLACE_FILES: usize = 1000;

fn to_value<T: serde::Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

fn invalid(message: &str) -> Box<Answer> {
    Box::new(error_answer(
        StatusCode::BAD_REQUEST,
        "invalid_request",
        message,
    ))
}

fn param(id: &str) -> Result<String, Box<Answer>> {
    task_id_param(id).map_err(|error| Box::new(zod_answer(&error)))
}

fn body_of<T: DeserializeOwned>(body: Option<Value>) -> Result<T, Box<Answer>> {
    let Some(body) = body else {
        return Err(invalid("The body is missing"));
    };
    serde_json::from_value(body).map_err(|error| invalid(&error.to_string()))
}

/// The search fields: a term of 1 to 1000 chars that parses, a mask of 1000 chars at most.
fn check(query: &SearchQuery) -> Result<(), Box<Answer>> {
    if query.term.is_empty() {
        return Err(invalid("term: The search text is empty"));
    }
    if query.term.chars().count() > MAX_TERM_CHARS {
        return Err(invalid("term: The search text is over 1000 characters"));
    }
    if query.mask.chars().count() > MAX_MASK_CHARS {
        return Err(invalid("mask: The file mask is over 1000 characters"));
    }
    if !is_valid(&query.term, options_of(query)) {
        return Err(Box::new(error_answer(
            StatusCode::BAD_REQUEST,
            "bad_regex",
            "term: The regex is not valid",
        )));
    }
    Ok(())
}

pub async fn search(state: Arc<AppState>, id: String, body: Option<Value>) -> Answer {
    let id = match param(&id) {
        Ok(id) => id,
        Err(answer) => return *answer,
    };
    let query: SearchQuery = match body_of(body) {
        Ok(query) => query,
        Err(answer) => return *answer,
    };
    if let Err(answer) = check(&query) {
        return *answer;
    }
    answer(StatusCode::OK, move || {
        Ok(to_value(&state.workspaces.search(&id, &query)?))
    })
    .await
}

pub async fn replace(state: Arc<AppState>, id: String, body: Option<Value>) -> Answer {
    let id = match param(&id) {
        Ok(id) => id,
        Err(answer) => return *answer,
    };
    let request: ReplaceRequest = match body_of(body) {
        Ok(request) => request,
        Err(answer) => return *answer,
    };
    if let Err(answer) = check(&request.query) {
        return *answer;
    }
    if request.files.is_empty() || request.files.len() > MAX_REPLACE_FILES {
        return *invalid("files: 1 to 1000 files");
    }
    let bad_path = |path: &str| path.is_empty() || !is_plain_path(path);
    if request.files.iter().any(|file| bad_path(&file.path)) {
        return *invalid("files: A path is not a file of the workspace");
    }
    answer(StatusCode::OK, move || {
        Ok(to_value(&state.workspaces.replace(&id, &request)?))
    })
    .await
}
