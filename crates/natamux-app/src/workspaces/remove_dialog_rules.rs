//! Pure rules of the Remove workspace dialog (`RemoveWorkspaceDialog.tsx`) and the Remove
//! finished workspaces confirm (`ClearFinishedDialog.tsx`): what they say goes and what stays.

use natamux_proto::tasks::task::Task;
use natamux_proto::terminals::list::TerminalList;
use natamux_proto::workspaces::workspace::{ChangeEntry, IgnoredFiles};

use super::finished_rules::{busy_shells, is_agent_shell};
use crate::tasks::task_rules::{state_label, uncommitted_sentence};

/// Files listed in the dialog that asks for a commit first, and ignored files named.
pub const SHOWN_FILES: usize = 5;

pub const NOT_COMMITTED: &str =
    "Commit the changes, or discard them in Changes. Remove anyway deletes them with the folder.";

pub const KEEPS: &str = "Keeps the task, its notes, docs and history.";

pub const REMOVE_ANYWAY: &str = "Remove anyway";

/// What detaching a main checkout task keeps: the daemon never deletes the user's own folder.
pub const KEEPS_CHECKOUT: &str = "Keeps the project folder, its changes and its branch.";

/// The task works in the project folder: removing its workspace only detaches it.
pub fn is_main_checkout(task: &Task) -> bool {
    task.main_checkout == Some(true)
}

/// The Remove workspace action of the menus, the details panel and the wrap-up.
pub fn remove_label(task: &Task) -> &'static str {
    if is_main_checkout(task) {
        "Detach from checkout"
    } else {
        "Remove workspace"
    }
}

pub fn not_committed_title(count: usize) -> String {
    if count == 1 {
        "1 file is not committed".into()
    } else {
        format!("{count} files are not committed")
    }
}

/// The warn row once Remove anyway was picked.
pub fn discards_text(count: usize) -> String {
    if count == 1 {
        "Discards 1 file that is not committed.".into()
    } else {
        format!("Discards {count} files that are not committed.")
    }
}

/// The files shown, and the "and N more" line under them.
pub fn shown_files(files: &[ChangeEntry]) -> (&[ChangeEntry], Option<String>) {
    let shown = &files[..files.len().min(SHOWN_FILES)];
    let more = files.len().saturating_sub(SHOWN_FILES);
    (shown, (more > 0).then(|| format!("and {more} more")))
}

fn ignored_go(shown: &str, more: usize) -> String {
    let more = if more > 0 {
        format!(" and {more} more")
    } else {
        String::new()
    };
    format!("Files that git ignores go too: {shown}{more}.")
}

/// The information line on the ignored files that go with the folder. `read` is None when the
/// daemon could not read them, or not in time. No line when there are none.
pub fn ignored_text(read: Option<&IgnoredFiles>) -> Option<String> {
    let Some(files) = read else {
        return Some("Could not check for files that git ignores.".into());
    };
    let shown = &files.names[..files.names.len().min(SHOWN_FILES)];
    let more = files.total.saturating_sub(shown.len());
    (!shown.is_empty()).then(|| ignored_go(&shown.join(", "), more))
}

/// `ignored_text` for several tasks, as (task id, what was read): `SHOWN_FILES` names over all.
pub fn ignored_sentence(reads: &[(String, Option<IgnoredFiles>)]) -> Option<String> {
    let mut left = SHOWN_FILES;
    let mut total = 0;
    let mut named = Vec::new();
    let mut unread = Vec::new();
    for (id, read) in reads {
        let Some(files) = read else {
            unread.push(id.as_str());
            continue;
        };
        total += files.total;
        let shown = &files.names[..files.names.len().min(left)];
        if !shown.is_empty() {
            left -= shown.len();
            named.push(format!("{id} ({})", shown.join(", ")));
        }
    }
    let mut sentences = Vec::new();
    if !named.is_empty() {
        let more = total.saturating_sub(SHOWN_FILES - left);
        sentences.push(ignored_go(&named.join(", "), more));
    }
    if !unread.is_empty() {
        let ids = unread.join(", ");
        sentences.push(format!("Could not check {ids} for files that git ignores."));
    }
    (!sentences.is_empty()).then(|| sentences.join(" "))
}

fn shell_count(count: usize, other: bool) -> String {
    let word = if other { " other" } else { "" };
    if count == 1 {
        format!("1{word} terminal")
    } else {
        format!("{count}{word} terminals")
    }
}

/// What removing the workspace does to its terminals. An agent shell has its own row, "Stops the
/// agent".
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShellsGone {
    /// (terminal, program) of each terminal where a program that is no agent runs.
    pub busy: Vec<(String, String)>,
    /// "Ends N terminals…", when plain terminals end.
    pub plain: Option<String>,
}

/// `shells` is None while the terminals are read.
pub fn shells_gone(shells: Option<&TerminalList>) -> ShellsGone {
    let Some(shells) = shells else {
        return ShellsGone::default();
    };
    let busy = busy_shells(shells);
    let others = shells
        .terminals
        .iter()
        .filter(|name| !is_agent_shell(shells, name))
        .count();
    let plain = others.saturating_sub(busy.len());
    let text = if busy.is_empty() {
        format!("Ends {}. Nothing runs in them.", shell_count(plain, false))
    } else {
        format!("Ends {}.", shell_count(plain, true))
    };
    ShellsGone {
        plain: (plain > 0).then_some(text),
        busy,
    }
}

pub fn busy_text(terminal: &str, program: &str) -> String {
    format!("Stops {program} in Terminal {terminal}")
}

/// The warn row of a task still at work.
pub fn agent_stops(task: &Task) -> Option<String> {
    (!task.state.is_finished()).then(|| {
        format!(
            "Stops the agent. {} stays {}.",
            task.id,
            state_label(task.state).to_lowercase()
        )
    })
}

pub fn remove_title(task: &Task) -> String {
    if is_main_checkout(task) {
        format!("Detach {} from the main checkout?", task.id)
    } else {
        format!("Remove the workspace of {}?", task.id)
    }
}

/// `confirm_label` of a main checkout task: nothing is discarded.
pub fn detach_label(any_busy: bool, detaching: bool) -> &'static str {
    match (detaching, any_busy) {
        (true, _) => "Detaching…",
        (false, true) => "Stop it and detach",
        (false, false) => "Detach",
    }
}

/// `discard`: Remove anyway was picked, so files that are not committed go too.
pub fn confirm_label(any_busy: bool, removing: bool, discard: bool) -> &'static str {
    match (removing, discard, any_busy) {
        (true, _, _) => "Removing…",
        (false, true, _) => "Discard and remove",
        (false, false, true) => "Stop it and remove",
        (false, false, false) => "Remove workspace",
    }
}

pub fn remove_finished_title(count: usize) -> String {
    if count == 1 {
        "Remove 1 finished workspace?".into()
    } else {
        format!("Remove {count} finished workspaces?")
    }
}

/// `dirty`: the workspaces with files that are not committed, as (task id, file count).
pub fn remove_finished_description(repo_name: &str, dirty: &[(String, usize)]) -> String {
    let files = uncommitted_sentence(dirty).map_or_else(String::new, |text| format!(" {text}"));
    format!(
        "This deletes the worktree folders of these tasks in {repo_name}. A branch stays when it \
         has commits that are not merged. The tasks stay too.{files}"
    )
}

pub fn remove_finished_label(any_dirty: bool) -> &'static str {
    if any_dirty { REMOVE_ANYWAY } else { "Remove" }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use natamux_proto::tasks::task::TaskState;
    use natamux_proto::terminals::list::TerminalLane;

    use super::*;

    fn change(path: &str) -> ChangeEntry {
        ChangeEntry {
            path: path.into(),
            status: "M".into(),
            original_path: None,
            added: None,
            removed: None,
        }
    }

    fn shells(programs: &[(&str, Option<&str>)], agents: &[&str]) -> TerminalList {
        let mut list = TerminalList {
            terminals: programs.iter().map(|(name, _)| name.to_string()).collect(),
            programs: programs
                .iter()
                .map(|(name, program)| (name.to_string(), program.map(str::to_string)))
                .collect::<BTreeMap<_, _>>(),
            ..TerminalList::default()
        };
        for name in agents {
            let lane: TerminalLane = serde_json::from_value(serde_json::json!({
                "stage": "implement",
                "agent": "claude-code"
            }))
            .unwrap();
            list.lanes.insert(name.to_string(), lane);
        }
        list
    }

    #[test]
    fn asks_for_a_commit_and_lists_five_files_then_the_rest_as_a_count() {
        let files: Vec<ChangeEntry> = (0..7).map(|i| change(&format!("f{i}.rs"))).collect();
        let (shown, more) = shown_files(&files);
        assert_eq!(shown.len(), 5);
        assert_eq!(more.as_deref(), Some("and 2 more"));
        assert_eq!(not_committed_title(7), "7 files are not committed");
        assert_eq!(not_committed_title(1), "1 file is not committed");
        assert_eq!(shown_files(&files[..2]).1, None);
    }

    fn ignored(names: &[&str], total: usize) -> IgnoredFiles {
        IgnoredFiles {
            names: names.iter().map(|name| name.to_string()).collect(),
            total,
        }
    }

    #[test]
    fn names_the_ignored_files_that_go_or_says_they_were_not_read() {
        let text = |files: &IgnoredFiles| ignored_text(Some(files));
        assert_eq!(text(&ignored(&[], 0)), None);
        assert_eq!(
            text(&ignored(&[".env", "logs/"], 2)).as_deref(),
            Some("Files that git ignores go too: .env, logs/.")
        );
        assert_eq!(
            text(&ignored(&["a", "b", "c", "d", "e"], 7)).as_deref(),
            Some("Files that git ignores go too: a, b, c, d, e and 2 more.")
        );
        assert_eq!(
            ignored_text(None).as_deref(),
            Some("Could not check for files that git ignores.")
        );
    }

    #[test]
    fn names_five_ignored_files_over_all_finished_workspaces() {
        let read = |id: &str, files: Option<IgnoredFiles>| (id.to_string(), files);
        let clean = read("T-1", Some(ignored(&[], 0)));
        assert_eq!(ignored_sentence(std::slice::from_ref(&clean)), None);
        let reads = [
            clean,
            read("T-2", Some(ignored(&["a", "b", "c"], 3))),
            read("T-3", None),
            read("T-4", Some(ignored(&["d", "e", "f"], 3))),
            read("T-5", Some(ignored(&["g"], 1))),
        ];
        assert_eq!(
            ignored_sentence(&reads).as_deref(),
            Some(
                "Files that git ignores go too: T-2 (a, b, c), T-4 (d, e) and 2 more. \
                 Could not check T-3 for files that git ignores."
            )
        );
    }

    #[test]
    fn says_the_terminals_end_and_nothing_runs_in_them() {
        let list = shells(
            &[("1", Some("claude")), ("2", Some("zsh")), ("3", None)],
            &["1"],
        );
        let gone = shells_gone(Some(&list));
        assert!(gone.busy.is_empty());
        assert_eq!(
            gone.plain.as_deref(),
            Some("Ends 2 terminals. Nothing runs in them.")
        );
    }

    #[test]
    fn names_each_program_that_stops_and_counts_the_other_terminals() {
        let list = shells(&[("2", Some("node")), ("3", Some("zsh"))], &[]);
        let gone = shells_gone(Some(&list));
        assert_eq!(gone.busy, vec![("2".to_string(), "node".to_string())]);
        assert_eq!(gone.plain.as_deref(), Some("Ends 1 other terminal."));
        assert_eq!(busy_text("2", "node"), "Stops node in Terminal 2");
        assert_eq!(confirm_label(true, false, false), "Stop it and remove");
    }

    #[test]
    fn says_nothing_of_terminals_while_they_are_read_or_when_none_end() {
        assert_eq!(shells_gone(None), ShellsGone::default());
        let only_agent = shells(&[("1", Some("claude"))], &["1"]);
        assert_eq!(shells_gone(Some(&only_agent)).plain, None);
    }

    #[test]
    fn says_the_agent_stops_and_the_state_stays_for_a_task_at_work() {
        let mut task: Task = serde_json::from_value(serde_json::json!({
            "id": "T-1",
            "title": "Fix",
            "createdAt": "2026-10-22T09:00:00.000Z",
            "updatedAt": "2026-10-22T09:00:00.000Z"
        }))
        .unwrap();
        task.state = TaskState::Review;
        assert_eq!(
            agent_stops(&task).as_deref(),
            Some("Stops the agent. T-1 stays in review.")
        );
        task.state = TaskState::Done;
        assert_eq!(agent_stops(&task), None);
    }

    #[test]
    fn shows_removing_while_the_daemon_works() {
        assert_eq!(confirm_label(false, false, false), "Remove workspace");
        assert_eq!(confirm_label(true, true, false), "Removing…");
        assert_eq!(confirm_label(false, true, true), "Removing…");
        let task = Task {
            id: "T-1".into(),
            ..Task::default()
        };
        assert_eq!(remove_title(&task), "Remove the workspace of T-1?");
        assert_eq!(remove_label(&task), "Remove workspace");
    }

    #[test]
    fn says_what_remove_anyway_discards() {
        assert_eq!(discards_text(1), "Discards 1 file that is not committed.");
        assert_eq!(discards_text(3), "Discards 3 files that are not committed.");
        assert_eq!(confirm_label(false, false, true), "Discard and remove");
        assert_eq!(confirm_label(true, false, true), "Discard and remove");
    }

    #[test]
    fn counts_the_finished_workspaces_in_the_title() {
        assert_eq!(remove_finished_title(1), "Remove 1 finished workspace?");
        assert_eq!(remove_finished_title(3), "Remove 3 finished workspaces?");
        let clean = remove_finished_description("natamux", &[]);
        assert!(clean.contains("these tasks in natamux."));
        assert!(clean.ends_with("The tasks stay too."));
        assert_eq!(remove_finished_label(false), "Remove");
    }

    #[test]
    fn names_the_workspaces_with_files_that_are_not_committed_and_removes_anyway() {
        let dirty = [("T-0002".to_string(), 3), ("T-0005".to_string(), 1)];
        assert!(remove_finished_description("natamux", &dirty).ends_with(
            "The tasks stay too. 2 of them have files that are not committed: T-0002 (3 \
                 files), T-0005 (1 file). Those files are lost too."
        ));
        assert_eq!(remove_finished_label(true), "Remove anyway");
    }

    #[test]
    fn a_main_checkout_task_is_detached_and_keeps_its_folder() {
        let task = Task {
            id: "T-1".into(),
            main_checkout: Some(true),
            ..Task::default()
        };
        assert_eq!(remove_title(&task), "Detach T-1 from the main checkout?");
        assert_eq!(remove_label(&task), "Detach from checkout");
        assert_eq!(detach_label(false, false), "Detach");
        assert_eq!(detach_label(true, false), "Stop it and detach");
        assert_eq!(detach_label(false, true), "Detaching…");
    }
}
