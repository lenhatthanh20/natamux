//! The search of the text of every task (`GET /search`): a scan of the task and its stage files,
//! with no index. It reads files, so it runs on a blocking thread and with no store lock.

use std::path::Path;
use std::time::Instant;

use natamux_core::workspaces::text_find::Matcher;
use natamux_proto::tasks::search::{TaskHit, TaskSearch};
use natamux_proto::tasks::task::Task;
use natamux_stages::files::{list_stage_files, read_stage_file};

use crate::workspaces::search::line_matches;

/// The first match in each place of each task, in the order of `tasks`, `limit` at most.
pub fn search_tasks(
    data_dir: &Path,
    tasks: &[Task],
    matcher: &Matcher,
    limit: usize,
    until: Instant,
) -> TaskSearch {
    let mut found = TaskSearch::default();
    for task in tasks {
        if Instant::now() >= until {
            found.more = true;
            return found;
        }
        for (place, text) in texts_of(data_dir, task) {
            let (rows, _) = line_matches(&text, &matcher.find_ranges(&text), 1);
            let Some(row) = rows.into_iter().next() else {
                continue;
            };
            if found.hits.len() >= limit {
                found.more = true;
                return found;
            }
            // An agent wrote the file: an escape sequence must not reach the user's terminal.
            let line_text = row.line_text.replace(char::is_control, " ");
            found.hits.push(TaskHit {
                id: task.id.clone(),
                title: task.title.clone(),
                place,
                line: row.line,
                text: line_text.trim().to_string(),
            });
        }
    }
    found
}

/// The texts of a task with the name of their place. A binary file has none.
fn texts_of(data_dir: &Path, task: &Task) -> Vec<(String, String)> {
    let mut files: Vec<(String, String)> = Vec::new();
    // The worktree has the newer files. The copies cover a worktree folder deleted by hand.
    for folder in [task.workspace.as_deref(), None] {
        for file in list_stage_files(data_dir, &task.id, folder) {
            if files.iter().any(|(name, _)| *name == file.name) {
                continue;
            }
            if let Ok(Some(text)) = read_stage_file(data_dir, &task.id, folder, &file.name)
                && !text.contains('\0')
            {
                files.push((file.name, text));
            }
        }
    }
    let summary = task.summary.clone().unwrap_or_default();
    let mut texts = vec![
        ("title".to_string(), task.title.clone()),
        ("notes".to_string(), task.description.clone()),
        ("summary".to_string(), summary),
    ];
    texts.extend(files);
    texts
}

#[cfg(test)]
mod tests {
    use natamux_core::workspaces::text_find::FindOptions;

    use super::*;

    #[test]
    fn stops_when_the_time_is_over_and_says_so() {
        let task = Task {
            id: "T-0001".into(),
            title: "Daemon restart".into(),
            ..Task::default()
        };
        let matcher = Matcher::new("restart", FindOptions::default())
            .unwrap()
            .unwrap();

        let no_folder = Path::new("/no-such-data-folder");
        let found = search_tasks(no_folder, &[task], &matcher, 20, Instant::now());

        assert!(found.hits.is_empty() && found.more, "{found:?}");
    }
}
