//! `GET /tasks/:id/changes` of the phone: the files the task's whole branch changed, committed or
//! not, with their line counts. Names and numbers only: no line of code goes out here.

use std::sync::Arc;

use hyper::StatusCode;
use natamux_git::changes::change_json;
use natamux_proto::workspaces::changes::ChangeScope;
use natamux_proto::workspaces::workspace::ChangeEntry;
use serde_json::{Value, json};

use super::routes::known_task;
use crate::http::errors::{Answer, internal_error, json_answer, workspace_error};
use crate::http::server::AppState;

/// The page draws every row it gets, so a huge branch sends only its first files. The totals count
/// all of them.
const MAX_CHANGES: usize = 500;

fn changes_body(entries: &[ChangeEntry]) -> Value {
    let added: u64 = entries.iter().filter_map(|entry| entry.added).sum();
    let removed: u64 = entries.iter().filter_map(|entry| entry.removed).sum();
    let shown = entries.iter().take(MAX_CHANGES);
    let changes: Vec<Value> = shown.map(|entry| change_json(entry, true)).collect();
    json!({ "files": entries.len(), "added": added, "removed": removed, "changes": changes })
}

pub(super) async fn changes(state: Arc<AppState>, id: String) -> Answer {
    let read = tokio::task::spawn_blocking(move || {
        let task = known_task(&state, &id)?;
        // The same kept list as the desktop's Whole branch, so a phone adds no git run beside it.
        let list = state
            .workspaces
            .change_list(&task.id, ChangeScope::Branch, false)
            .map_err(|error| Box::new(workspace_error(&error)))?;
        Ok::<_, Box<Answer>>(changes_body(&list.entries))
    })
    .await;
    match read {
        Ok(Ok(body)) => json_answer(StatusCode::OK, &body),
        Ok(Err(answer)) => *answer,
        Err(_) => internal_error(),
    }
}

#[cfg(test)]
mod tests {
    use natamux_proto::workspaces::changes::ChangeStatus;

    use super::*;

    fn entry(path: &str, counts: Option<(u64, u64)>) -> ChangeEntry {
        ChangeEntry {
            path: path.to_string(),
            status: ChangeStatus::Modified,
            original_path: None,
            added: counts.map(|(added, _)| added),
            removed: counts.map(|(_, removed)| removed),
        }
    }

    #[test]
    fn a_file_without_line_counts_counts_as_a_file() {
        let body = changes_body(&[entry("a.rs", Some((3, 1))), entry("logo.png", None)]);
        let totals = (&body["files"], &body["added"], &body["removed"]);
        assert_eq!(totals, (&json!(2), &json!(3), &json!(1)));
        assert_eq!(body["changes"][1]["added"], Value::Null);
    }

    #[test]
    fn the_totals_count_the_files_that_are_not_sent() {
        let entries = vec![entry("a.rs", Some((2, 1))); MAX_CHANGES + 1];
        let body = changes_body(&entries);
        assert_eq!(body["changes"].as_array().map(Vec::len), Some(MAX_CHANGES));
        assert_eq!(body["files"], json!(MAX_CHANGES + 1));
        assert_eq!(body["added"], json!(2 * (MAX_CHANGES + 1)));
    }
}
