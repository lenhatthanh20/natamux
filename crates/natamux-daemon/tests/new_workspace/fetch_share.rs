//! B-W2: creates that start together in one repository run one fetch; a create that starts after
//! a fetch ended runs its own. Each fetch calls the upload-pack of origin, so a wrapper counts
//! them.

#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::{Arc, Barrier};

use natamux_git::test_support::{bare_origin, run_git};
use serde_json::json;

use crate::Fx;

/// Makes `main` track origin, and gives the file that gets one line per fetch.
fn counting_origin(fx: &Fx) -> PathBuf {
    let root = fx.repo.parent().unwrap();
    bare_origin(root);
    run_git(&fx.repo, &["push", "-u", "origin", "main"]);
    let count = root.join("fetch-count");
    let wrapper = root.join("count-upload-pack.sh");
    // The sleep keeps the first fetch running while the other create asks for its own.
    let script = format!(
        "#!/bin/sh\necho fetch >> '{}'\nsleep 1\nexec git upload-pack \"$@\"\n",
        count.display()
    );
    fs::write(&wrapper, script).unwrap();
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o755)).unwrap();
    run_git(
        &fx.repo,
        &[
            "config",
            "remote.origin.uploadpack",
            wrapper.to_str().unwrap(),
        ],
    );
    count
}

fn fetches(count: &PathBuf) -> usize {
    fs::read_to_string(count).map_or(0, |text| text.lines().count())
}

fn create_at_once(fx: &Fx, titles: &[&str]) {
    let ids: Vec<String> = titles
        .iter()
        .map(|title| {
            let input = json!({ "title": title });
            fx.tasks.create_task(Some(&input), &[], true).unwrap().id
        })
        .collect();
    let start = Arc::new(Barrier::new(ids.len()));
    let threads: Vec<_> = ids
        .into_iter()
        .map(|id| {
            let (start, workspaces) = (Arc::clone(&start), Arc::clone(&fx.workspaces));
            std::thread::spawn(move || {
                start.wait();
                workspaces.create(&id, None, None).unwrap();
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
}

#[test]
fn two_creates_at_once_run_one_fetch_and_a_later_create_runs_its_own() {
    let fx = Fx::new();
    let count = counting_origin(&fx);

    create_at_once(&fx, &["One", "Two"]);
    assert_eq!(fetches(&count), 1);

    create_at_once(&fx, &["Three"]);
    assert_eq!(fetches(&count), 2);
    fx.settle();
}
