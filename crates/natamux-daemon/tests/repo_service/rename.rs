//! `rename`: the name of `PATCH /repos/:id`. Only the name changes.

use natamux_daemon::projects::errors::RepoError;
use serde_json::json;

use crate::{Fx, ids, input, open, read_json};

#[test]
fn changes_only_the_name_and_keeps_the_place() {
    let fx = Fx::start();
    let added = fx.repos.add(&input(&fx.git_folder("a"))).unwrap();
    fx.repos.add(&input(&fx.git_folder("b"))).unwrap();

    let body = json!({ "name": "  Shop front  " });
    let renamed = fx.repos.rename("a", &body).unwrap();

    assert_eq!(renamed.id, "a");
    assert_eq!(renamed.name, "Shop front");
    assert_eq!(renamed.path, added.path);
    assert_eq!(renamed.worktrees_dir, added.worktrees_dir);
    assert_eq!(ids(&fx.repos), ["default", "a", "b"]);
    let saved = read_json(&fx.data().join("repos.json"));
    assert_eq!(saved[1]["name"], "Shop front");
    let reloaded = open(&fx.data(), Some(&fx.dir), None, None);
    assert_eq!(reloaded.get(Some("a")).unwrap().name, "Shop front");
}

#[test]
fn the_same_name_writes_nothing() {
    let fx = Fx::start();
    let file = fx.data().join("repos.json");
    let before = std::fs::metadata(&file).unwrap().modified().unwrap();
    let name = fx.repos.get(None).unwrap().name;

    let body = json!({ "name": name });
    let same = fx.repos.rename("default", &body).unwrap();

    assert_eq!(same.name, name);
    assert_eq!(
        std::fs::metadata(&file).unwrap().modified().unwrap(),
        before
    );
}

#[test]
fn an_unknown_project_is_not_found() {
    let fx = Fx::start();
    let answer = fx.repos.rename("nope", &json!({ "name": "x" }));
    assert!(matches!(answer, Err(RepoError::NotFound(_))), "{answer:?}");
    assert_eq!(answer.unwrap_err().status_and_code(), (404, "not_found"));
}

#[test]
fn a_bad_name_is_invalid_and_changes_nothing() {
    let fx = Fx::start();
    let before = std::fs::read_to_string(fx.data().join("repos.json")).unwrap();

    for bad in [
        json!(null),
        json!({}),
        json!({ "name": "" }),
        json!({ "name": "   " }),
        json!({ "name": 3 }),
        json!({ "name": "x".repeat(101) }),
    ] {
        let answer = fx.repos.rename("default", &bad);
        assert!(
            matches!(answer, Err(RepoError::Invalid(_))),
            "{bad}: {answer:?}"
        );
    }
    let after = std::fs::read_to_string(fx.data().join("repos.json")).unwrap();
    assert_eq!(after, before);
    let body = json!({ "name": "x".repeat(100) });
    let longest = fx.repos.rename("default", &body).unwrap();
    assert_eq!(longest.name.len(), 100);
}
