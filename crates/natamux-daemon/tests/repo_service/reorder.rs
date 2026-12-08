//! `reorder`: the order of `PUT /repos/order`.

use natamux_daemon::projects::errors::RepoError;
use serde_json::json;

use crate::{Fx, ids, input, open, read_json};

fn three(fx: &Fx) {
    fx.repos.add(&input(&fx.git_folder("a"))).unwrap();
    fx.repos.add(&input(&fx.git_folder("b"))).unwrap();
}

#[test]
fn saves_the_new_order() {
    let fx = Fx::start();
    three(&fx);

    fx.repos
        .reorder(&json!({ "ids": ["b", "default", "a"] }))
        .unwrap();

    assert_eq!(ids(&fx.repos), ["b", "default", "a"]);
    let saved = read_json(&fx.data().join("repos.json"));
    let saved_ids: Vec<&str> = saved
        .as_array()
        .unwrap()
        .iter()
        .map(|repo| repo["id"].as_str().unwrap())
        .collect();
    assert_eq!(saved_ids, ["b", "default", "a"]);
    let reloaded = open(&fx.data(), Some(&fx.dir), None, None);
    assert_eq!(ids(&reloaded), ["b", "default", "a"]);
}

#[test]
fn a_list_that_is_not_the_stored_one_is_a_conflict_and_changes_nothing() {
    let fx = Fx::start();
    three(&fx);
    let before = std::fs::read_to_string(fx.data().join("repos.json")).unwrap();

    for wrong in [
        json!(["b", "a"]),
        json!(["b", "a", "x"]),
        json!(["b", "a", "a"]),
        json!(["b", "a", "default", "x"]),
    ] {
        let answer = fx.repos.reorder(&json!({ "ids": wrong }));
        assert!(
            matches!(answer, Err(RepoError::ListChanged(_))),
            "{wrong}: {answer:?}"
        );
        assert_eq!(answer.unwrap_err().status_and_code(), (409, "conflict"));
    }
    let after = std::fs::read_to_string(fx.data().join("repos.json")).unwrap();
    assert_eq!(after, before);
    assert_eq!(ids(&fx.repos), ["default", "a", "b"]);
}

#[test]
fn a_bad_body_is_invalid() {
    let fx = Fx::start();
    three(&fx);

    for bad in [
        json!(null),
        json!({}),
        json!({ "ids": "a" }),
        json!({ "ids": ["a", 3, "b"] }),
        json!({ "ids": ["default", "a", "B b"] }),
    ] {
        let answer = fx.repos.reorder(&bad);
        assert!(
            matches!(answer, Err(RepoError::Invalid(_))),
            "{bad}: {answer:?}"
        );
    }
    assert_eq!(ids(&fx.repos), ["default", "a", "b"]);
}
