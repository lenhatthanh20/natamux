//! The code index requests (T-0434): the error answers, the failure message and the extensions
//! a project remembers for its background builds.

use natamux_proto::workspaces::symbols::{DefinitionQuery, UsageQuery};

use super::*;

fn query() -> DefinitionQuery {
    DefinitionQuery {
        name: "Foo".into(),
        want: "class".into(),
        ..DefinitionQuery::default()
    }
}

fn usage_query() -> UsageQuery {
    UsageQuery {
        name: "target".into(),
        kind: "function".into(),
        path: "a.rs".into(),
        column: 3,
        ..UsageQuery::default()
    }
}

fn status<T>(result: Result<T, WorkspaceError>) -> (u16, &'static str) {
    match result {
        Ok(_) => panic!("the call must fail"),
        Err(error) => error.status_and_code(),
    }
}

/// The four index calls of a task, as (definitions, symbols, state, usages).
fn answers(ws: &WorkspaceService, id: &str) -> [(u16, &'static str); 4] {
    [
        status(ws.symbol_definitions(id, &query())),
        status(ws.symbol_search(id, "Foo", "")),
        status(ws.symbol_state(id)),
        status(ws.symbol_usages(id, &usage_query())),
    ]
}

#[test]
fn an_unknown_task_is_not_found_on_every_index_call() {
    let fx = Fx::new();
    assert_eq!(answers(&fx.ws, "T-9999"), [(404, "not_found"); 4]);
}

#[test]
fn a_worktree_that_is_gone_is_a_conflict_on_every_index_call() {
    let fx = Fx::new();
    let task = fx.with_workspace("Fix the bug");
    let workspace = fx.workspace_of(&task.id).unwrap();
    fs::remove_dir_all(workspace).unwrap();
    assert_eq!(answers(&fx.ws, &task.id), [(409, "conflict"); 4]);
}

#[test]
fn a_task_without_a_workspace_is_a_conflict_on_every_index_call() {
    let fx = Fx::new();
    let task = fx.task("No workspace");
    assert_eq!(answers(&fx.ws, &task.id), [(409, "conflict"); 4]);
}

#[test]
fn a_failed_build_tells_the_project_and_the_reason() {
    let fx = Fx::new();
    let task = fx.with_workspace("Fix the bug");
    let workspace = PathBuf::from(fx.workspace_of(&task.id).unwrap());
    // Without its `.git` file the folder is no repository any more.
    fs::remove_file(workspace.join(".git")).unwrap();
    assert!(is_conflict(&fx.ws.symbol_search(&task.id, "x", "")));
    let sent = fx.sent.lock().unwrap();
    let failed: Vec<_> = sent
        .iter()
        .filter_map(|message| match message {
            DaemonMessage::IndexFailed { repo, reason } => Some((repo.clone(), reason.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(failed.len(), 1, "{failed:?}");
    assert_eq!(failed[0].0, "default");
    assert!(!failed[0].1.is_empty());
}

#[test]
fn a_background_build_uses_the_extensions_of_the_last_request() {
    let fx = Fx::new();
    fs::write(
        fx.repo.join("a.phpx"),
        "<?php\nclass Foo { function save() {} }\n",
    )
    .unwrap();
    fs::write(
        fx.repo.join("b.php"),
        "<?php\nclass Bar { function save() {} }\n",
    )
    .unwrap();
    run_git(&fx.repo, &["add", "--all"]);
    run_git(&fx.repo, &["commit", "-m", "php"]);
    let ws = fx.build(|options| options.index_in_background = true);
    let first = fx.made_by(&ws, "One");
    let hits = ws.symbol_search(&first.id, "Foo", "phpx:PHP").unwrap();
    assert_eq!(hits.hits.len(), 1);
    // Kept next to the blobs, so a new daemon has it too.
    let saved = fs::read_to_string(fx.data.join("symbols/default.2.types")).unwrap();
    assert_eq!(saved, "phpx:PHP");

    // The build of the new worktree is not asked for any extension.
    let second = fx.made_by(&ws, "Two");
    wait_for("the background build", || {
        ws.symbol_state(&second.id)
            .is_ok_and(|state| state.state == "ready")
    });
    assert_eq!(ws.symbol_state(&second.id).unwrap().files, 2);
}

/// The first index of a project knew no custom extension, so the first lookup in a `.phpx` file
/// waited for a second build. The app now sends its extensions when it connects.
#[test]
fn the_apps_extensions_build_the_index_again_before_a_lookup() {
    let fx = Fx::new();
    fs::write(fx.repo.join("a.phpx"), "<?php\nclass Foo {}\n").unwrap();
    run_git(&fx.repo, &["add", "--all"]);
    run_git(&fx.repo, &["commit", "-m", "php"]);
    let ws = fx.build(|options| options.index_in_background = true);
    let task = fx.made_by(&ws, "One");
    wait_for("the first build", || {
        ws.symbol_state(&task.id)
            .is_ok_and(|state| state.state == "ready")
    });
    let before = ws.symbol_state(&task.id).unwrap().files;

    ws.set_symbol_types("phpx:PHP");

    wait_for("the build with the extensions", || {
        ws.symbol_state(&task.id)
            .is_ok_and(|state| state.state == "ready" && state.files == before + 1)
    });
    let saved = fs::read_to_string(fx.data.join("symbols/default.2.types")).unwrap();
    assert_eq!(saved, "phpx:PHP");
}

#[test]
fn a_removed_project_takes_its_code_index_with_it() {
    let fx = Fx::new();
    fs::write(fx.repo.join("a.phpx"), "<?php\nclass Foo {}\n").unwrap();
    run_git(&fx.repo, &["add", "--all"]);
    run_git(&fx.repo, &["commit", "-m", "php"]);
    let ws = fx.build(|_| {});
    let task = fx.made_by(&ws, "One");
    assert_eq!(
        ws.symbol_search(&task.id, "Foo", "phpx:PHP")
            .unwrap()
            .hits
            .len(),
        1
    );
    let blobs = fx.data.join("symbols/default.2.jsonl");
    let types = fx.data.join("symbols/default.2.types");
    assert!(blobs.is_file() && types.is_file());

    ws.forget_repo_index("default");
    assert!(!blobs.exists());
    assert!(!types.exists());
    // The index in memory went too: a new request reads the files again and finds no types.
    let again = ws.symbol_search(&task.id, "Foo", "").unwrap();
    assert!(again.hits.is_empty());
}

/// T-0441: only Delete task dropped the index of a worktree. After Remove workspace it stayed in
/// memory and kept its blobs live.
#[test]
fn a_removed_workspace_takes_its_code_index_with_it() {
    let fx = Fx::new();
    let ws = fx.build(|_| {});
    let task = fx.made_by(&ws, "One");
    ws.symbol_search(&task.id, "Foo", "").unwrap();
    let before = ws.indexed_worktrees();
    assert!(before > 0);

    ws.remove(&task.id, false).unwrap();

    assert_eq!(ws.indexed_worktrees(), before - 1);
}

/// T-0443: 60 usages in each of three files; a page ends after the file that reaches 100.
#[test]
fn usages_come_in_pages_that_end_at_a_file() {
    let fx = Fx::new();
    let calls = "    target();\n".repeat(60);
    fs::write(fx.repo.join("a.rs"), "fn target() {}\n").unwrap();
    for name in ["b.rs", "c.rs", "d.rs"] {
        fs::write(fx.repo.join(name), format!("fn run() {{\n{calls}}}\n")).unwrap();
    }
    run_git(&fx.repo, &["add", "--all"]);
    run_git(&fx.repo, &["commit", "-m", "usages"]);
    let ws = fx.build(|_| {});
    let task = fx.made_by(&ws, "One");

    let mut query = usage_query();
    let first = ws.symbol_usages(&task.id, &query).unwrap();
    assert_eq!(first.usages.len(), 120);
    assert_eq!(first.usages[0].path, "b.rs");
    assert_eq!(first.next.as_deref(), Some("c.rs"));
    query.after = "c.rs".into();
    let last = ws.symbol_usages(&task.id, &query).unwrap();
    assert_eq!(last.usages.len(), 60);
    assert_eq!((last.next, last.truncated), (None, None));
}

/// T-0443: the index file has a new name; the old one is deleted when the index is opened and
/// when the project is removed.
#[test]
fn the_old_index_file_goes_when_the_index_is_opened_and_when_the_project_is_removed() {
    let fx = Fx::new();
    let ws = fx.build(|_| {});
    let task = fx.made_by(&ws, "One");
    let folder = fx.data.join("symbols");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("default.jsonl"), "old\n").unwrap();
    ws.symbol_search(&task.id, "Foo", "").unwrap();
    assert!(!folder.join("default.jsonl").exists());

    fs::write(folder.join("default.jsonl"), "old\n").unwrap();
    ws.forget_repo_index("default");
    assert!(!folder.join("default.jsonl").exists());
}
