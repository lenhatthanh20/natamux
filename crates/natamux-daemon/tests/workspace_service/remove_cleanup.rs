//! The cleanup script of a workspace that is removed: when it runs, and what its failure stops.

use natamux_daemon::workspaces::cleanup_script::{CLEANED_EVENT, CLEANUP_SKIPPED};
use natamux_daemon::workspaces::setup_script::{CLEANUP_SCRIPT, WORKSPACE_WARNING_EVENT};

use super::remove::path_of;
use super::*;

/// Commits `script` as the cleanup script of the project and makes a task with a workspace.
fn with_script(fx: &Fx, script: &str) -> Task {
    fs::write(fx.repo.join(CLEANUP_SCRIPT), script).unwrap();
    run_git(&fx.repo, &["add", CLEANUP_SCRIPT]);
    run_git(&fx.repo, &["commit", "-m", "cleanup"]);
    fx.with_workspace("Fix the bug")
}

fn approve(fx: &Fx) {
    let shown = fx.repos.trust_view("default").unwrap();
    assert_eq!(shown.setup[0].file, CLEANUP_SCRIPT);
    fx.repos.approve("default", &shown.hash).unwrap();
}

/// The messages of the task's events of one kind.
fn messages(fx: &Fx, task_id: &str, kind: &str) -> Vec<String> {
    let events = fx.events(task_id).into_iter();
    events
        .filter(|stored| stored.event.kind == kind)
        .map(|stored| stored.event.payload["message"].as_str().unwrap().into())
        .collect()
}

#[test]
fn runs_the_script_in_the_worktree_after_the_terminals_ended() {
    let fx = Fx::new();
    let out = fx.root.path().join("out.txt");
    let script = format!("pwd > '{}'\necho site stopped\n", out.display());
    let task = with_script(&fx, &script);
    approve(&fx);
    let folder = path_of(&task).canonicalize().unwrap();

    fx.ws.remove(&task.id, true).unwrap();

    let ran_in = fs::read_to_string(&out).unwrap();
    assert_eq!(ran_in.trim_end(), path_text(&folder));
    assert_eq!(fx.closed_ids(), [task.id.as_str()]);
    assert_eq!(messages(&fx, &task.id, CLEANED_EVENT), ["site stopped"]);
    assert!(!path_of(&task).exists());
}

#[test]
fn skips_the_script_of_a_project_that_is_not_approved_and_removes_the_workspace() {
    let fx = Fx::new();
    let out = fx.root.path().join("out.txt");
    let task = with_script(&fx, &format!("echo ran > '{}'\n", out.display()));

    fx.ws.remove(&task.id, true).unwrap();

    assert!(!out.exists());
    let warnings = messages(&fx, &task.id, WORKSPACE_WARNING_EVENT);
    assert_eq!(warnings, [CLEANUP_SKIPPED]);
    assert!(!path_of(&task).exists());
}

#[test]
fn a_failed_script_keeps_the_workspace_once_and_never_for_good() {
    let fx = Fx::new();
    let task = with_script(&fx, "echo no docker\nexit 3\n");
    approve(&fx);
    let changed = fx.tasks.get_task(&task.id).unwrap().updated_at;

    let refused = fx.ws.remove(&task.id, true).unwrap_err();

    assert_eq!(refused.status_and_code(), (409, "conflict"));
    let text = refused.to_string();
    assert!(text.contains("failed with exit code 3"), "{text}");
    assert!(text.ends_with("\nno docker"), "{text}");
    assert!(path_of(&task).exists());
    let kept = fx.tasks.get_task(&task.id).unwrap();
    assert_eq!(kept.workspace, task.workspace);
    // Else the removal of old workspaces would count its days from here.
    assert_eq!(kept.updated_at, changed);
    let lines = fx.log_lines().join("\n");
    assert!(lines.contains("failed with exit code 3"), "{lines}");
    assert!(!lines.contains("no docker"), "{lines}");

    // Another service, as after a restart of the daemon.
    fx.build(|_| {}).remove(&task.id, true).unwrap();

    assert!(!path_of(&task).exists());
    let warnings = messages(&fx, &task.id, WORKSPACE_WARNING_EVENT);
    let warning = "The cleanup script failed with exit code 3\nno docker";
    assert_eq!(warnings, [warning, warning]);

    // The next workspace of the task starts the count again.
    fx.ws.create(&task.id, None, None).unwrap();
    assert!(is_conflict(&fx.ws.remove(&task.id, true)));
}

#[test]
fn a_failed_script_stops_the_delete_of_a_task_once() {
    let fx = Fx::new();
    let task = with_script(&fx, "exit 1\n");
    approve(&fx);

    let refused = fx.ws.delete_task_and_workspace(&task.id, false);
    assert!(is_conflict(&refused));
    assert!(path_of(&task).exists());

    fx.ws.delete_task_and_workspace(&task.id, false).unwrap();
    assert!(!path_of(&task).exists());
    assert!(fx.tasks.get_task(&task.id).is_err());
}

#[test]
fn a_file_the_script_leaves_is_not_lost() {
    let fx = Fx::new();
    let task = with_script(&fx, "echo data > dump.sql\n");
    approve(&fx);

    let refused = fx.ws.remove(&task.id, true).unwrap_err();

    assert!(refused.to_string().contains("not committed"), "{refused}");
    assert!(path_of(&task).join("dump.sql").exists());
}

#[test]
fn a_folder_that_is_gone_gets_no_cleanup() {
    let fx = Fx::new();
    let task = with_script(&fx, "exit 1\n");
    approve(&fx);
    delete_folder(&fx, &path_of(&task), false);

    fx.ws.remove(&task.id, true).unwrap();

    assert_eq!(fx.workspace_of(&task.id), None);
}

/// Regression test: a terminal or a stage could start in the folder while the script ran.
#[test]
fn nothing_may_start_from_before_the_script_until_the_removal_is_over() {
    let fx = Fx::new();
    let task = with_script(&fx, "exit 1\n");
    approve(&fx);
    let holds: Arc<Mutex<Vec<(bool, bool)>>> = Arc::default();
    let (seen, tasks) = (Arc::clone(&holds), fx.tasks.clone());
    let ws = fx.build(|options| {
        options.hold_starts = Arc::new(move |id, hold| {
            let workspace = tasks.get_task(id).unwrap().workspace;
            seen.lock().unwrap().push((hold, workspace.is_some()));
        });
    });

    assert!(is_conflict(&ws.remove(&task.id, true)));
    assert_eq!(*holds.lock().unwrap(), [(true, true), (false, true)]);

    holds.lock().unwrap().clear();
    ws.remove(&task.id, true).unwrap();
    assert_eq!(*holds.lock().unwrap(), [(true, true), (false, false)]);
}
