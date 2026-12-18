use serde_json::{Value, json};

use super::*;

pub(super) fn make_task(overrides: Value) -> Task {
    let mut base = json!({
        "id": "T-0001", "title": "Example", "state": "running", "workspace": "/work/T-0001",
        "stage": "implement", "stages": ["implement", "review", "release"],
        "createdAt": "2026-10-08T09:00:00.000Z", "updatedAt": "2026-10-08T09:00:00.000Z"
    });
    if let (Some(base), Value::Object(extra)) = (base.as_object_mut(), overrides) {
        base.extend(extra);
    }
    serde_json::from_value(base).unwrap_or_default()
}

fn repos() -> Vec<RepoRef> {
    [("default", "natamux"), ("web", "Web app")]
        .iter()
        .map(|&(id, name)| RepoRef {
            id: id.into(),
            name: name.into(),
        })
        .collect()
}

/// The groups with their tasks by value again, so a test can compare them with the tasks it made.
struct Plain {
    pinned: Vec<Task>,
    groups: Vec<PlainGroup>,
    children: BTreeMap<String, Vec<Task>>,
}

struct PlainGroup {
    repo: RepoRef,
    open: Vec<Task>,
    finished: Vec<Task>,
    nested: Vec<Task>,
}

fn plain(tasks: &[Arc<Task>]) -> Vec<Task> {
    tasks.iter().map(|task| Task::clone(task)).collect()
}

fn plain_groups(result: WorkspaceGroups) -> Plain {
    Plain {
        pinned: plain(&result.pinned),
        groups: result
            .groups
            .iter()
            .map(|group| PlainGroup {
                repo: group.repo.clone(),
                open: plain(&group.open),
                finished: plain(&group.finished),
                nested: plain(&group.nested),
            })
            .collect(),
        children: result
            .children
            .iter()
            .map(|(parent, children)| (parent.clone(), plain(children)))
            .collect(),
    }
}

/// The rule on tasks held by value: the dashboard shares them, a test has plain ones.
fn workspace_groups(
    repos: &[RepoRef],
    tasks: &[Task],
    pinned_ids: &[String],
    held_id: Option<&str>,
) -> Plain {
    sorted_groups(repos, tasks, pinned_ids, held_id, SidebarSort::Newest)
}

fn sorted_groups(
    repos: &[RepoRef],
    tasks: &[Task],
    pinned_ids: &[String],
    held_id: Option<&str>,
    sort: SidebarSort,
) -> Plain {
    let shared: Vec<Arc<Task>> = tasks.iter().cloned().map(Arc::new).collect();
    plain_groups(super::workspace_groups(
        repos, &shared, pinned_ids, held_id, None, sort,
    ))
}

fn ids(tasks: &[Task]) -> Vec<&str> {
    tasks.iter().map(|task| task.id.as_str()).collect()
}

fn pins(list: &[&str]) -> Vec<String> {
    list.iter().map(|id| (*id).to_owned()).collect()
}

#[test]
fn groups_workspaces_by_repository_the_newest_first_and_leaves_out_tasks_without_one() {
    let older = make_task(json!({"id": "T-0001"}));
    let newer = make_task(json!({"id": "T-0002", "createdAt": "2026-10-08T10:00:00.000Z"}));
    let web = make_task(json!({"id": "T-0003", "repo": "web"}));
    let backlog = make_task(json!({"id": "T-0004", "workspace": null}));

    let result = workspace_groups(&repos(), &[older, newer, web, backlog], &[], None);

    let names: Vec<&str> = result.groups.iter().map(|g| g.repo.name.as_str()).collect();
    assert_eq!(names, ["natamux", "Web app"]);
    assert_eq!(ids(&result.groups[0].open), ["T-0002", "T-0001"]);
    assert_eq!(ids(&result.groups[1].open), ["T-0003"]);
}

#[test]
fn moves_pinned_workspaces_to_their_own_list_and_finished_ones_to_the_end() {
    let pinned = make_task(json!({"id": "T-0001"}));
    let done = make_task(json!({"id": "T-0002", "state": "done"}));

    let result = workspace_groups(
        &repos(),
        &[pinned.clone(), done.clone()],
        &pins(&["T-0001"]),
        None,
    );

    assert_eq!(result.pinned, [pinned]);
    assert!(result.groups[0].open.is_empty());
    assert_eq!(result.groups[0].finished, [done]);
}

#[test]
fn keeps_a_held_task_that_finished_among_the_open_rows_in_its_place() {
    let older = make_task(json!({"id": "T-0001"}));
    let held = make_task(
        json!({"id": "T-0002", "state": "done", "createdAt": "2026-10-08T10:00:00.000Z"}),
    );
    let newer = make_task(json!({"id": "T-0003", "createdAt": "2026-10-08T11:00:00.000Z"}));

    let result = workspace_groups(&repos(), &[older, held, newer], &[], Some("T-0002"));

    assert_eq!(ids(&result.groups[0].open), ["T-0003", "T-0002", "T-0001"]);
    assert!(result.groups[0].finished.is_empty());
}

#[test]
fn drops_a_task_when_its_workspace_is_removed_and_lists_it_again_in_a_new_one() {
    let removed = make_task(json!({"id": "T-0001", "state": "ready", "workspace": null}));
    let result = workspace_groups(
        &repos(),
        std::slice::from_ref(&removed),
        &pins(&["T-0001"]),
        None,
    );
    assert!(result.pinned.is_empty());
    assert_eq!(result.groups.len(), 2);
    assert!(result.groups.iter().all(|group| group.open.is_empty()));

    let again = Task {
        workspace: Some("/work/T-0001".into()),
        ..removed
    };
    let result = workspace_groups(&repos(), std::slice::from_ref(&again), &[], None);
    assert_eq!(result.groups[0].open, [again]);
}

#[test]
fn keeps_an_empty_repository_and_adds_a_group_for_a_repository_it_does_not_know() {
    let stray = make_task(json!({"id": "T-0001", "repo": "api"}));

    let result = workspace_groups(&repos(), &[stray], &[], None);

    let seen: Vec<(&str, usize)> = result
        .groups
        .iter()
        .map(|g| (g.repo.id.as_str(), g.open.len()))
        .collect();
    assert_eq!(seen, [("default", 0), ("web", 0), ("api", 1)]);
}

#[test]
fn has_no_groups_when_there_are_no_repositories_and_no_workspaces() {
    let backlog = make_task(json!({"id": "T-0001", "workspace": null}));
    assert!(
        workspace_groups(&[], &[backlog], &[], None)
            .groups
            .is_empty()
    );
}

fn parent() -> Task {
    make_task(json!({"id": "T-0001"}))
}

fn later() -> Task {
    make_task(
        json!({"id": "T-0003", "parentId": "T-0001", "createdAt": "2026-10-08T11:00:00.000Z"}),
    )
}

fn first() -> Task {
    make_task(
        json!({"id": "T-0002", "parentId": "T-0001", "createdAt": "2026-10-08T10:00:00.000Z"}),
    )
}

#[test]
fn nests_open_subtasks_under_their_parent_the_oldest_first_and_not_at_the_top() {
    let result = workspace_groups(&repos(), &[parent(), later(), first()], &[], None);

    assert_eq!(ids(&result.groups[0].open), ["T-0001"]);
    assert_eq!(ids(&result.children["T-0001"]), ["T-0002", "T-0003"]);
    assert_eq!(ids(&result.groups[0].nested), ["T-0002", "T-0003"]);
}

#[test]
fn nests_under_a_pinned_parent_too() {
    let result = workspace_groups(&repos(), &[parent(), first()], &pins(&["T-0001"]), None);

    assert_eq!(result.pinned, [parent()]);
    assert_eq!(result.children["T-0001"], [first()]);
    assert!(result.groups[0].open.is_empty());
}

#[test]
fn keeps_a_subtask_at_the_top_when_its_parent_is_not_shown_or_is_in_another_repository() {
    let no_workspace = Task {
        workspace: None,
        ..parent()
    };
    let elsewhere = Task {
        repo: Some("web".into()),
        ..parent()
    };
    for shown_parent in [no_workspace, elsewhere] {
        let result = workspace_groups(&repos(), &[shown_parent, first()], &[], None);
        assert_eq!(result.groups[0].open, [first()]);
        assert!(result.children.is_empty());
    }
    assert_eq!(
        workspace_groups(&repos(), &[first()], &[], None).groups[0].open,
        [first()]
    );
}

#[test]
fn keeps_an_open_subtask_of_a_finished_parent_at_the_top_so_it_never_hides() {
    let done = Task {
        state: TaskState::Done,
        ..parent()
    };
    let result = workspace_groups(&repos(), &[done.clone(), first()], &[], None);

    assert_eq!(result.groups[0].open, [first()]);
    assert_eq!(result.groups[0].finished, [done]);
    assert!(result.children.is_empty());
}

#[test]
fn a_held_parent_that_finished_still_holds_its_subtasks() {
    let held = Task {
        state: TaskState::Done,
        ..parent()
    };
    let (held, first_child) = (Arc::new(held), Arc::new(first()));
    let shared = [&held, &first_child];
    let result = plain_groups(workspace_groups_of(
        &repos(),
        &shared,
        &[],
        Some("T-0001"),
        None,
        SidebarSort::Newest,
    ));
    assert_eq!(ids(&result.groups[0].open), ["T-0001"]);
    assert_eq!(result.children["T-0001"], [first()]);
}

#[test]
fn nests_one_level_only_and_never_under_itself() {
    let grandchild = make_task(json!({"id": "T-0004", "parentId": "T-0002"}));
    let own = make_task(json!({"id": "T-0005", "parentId": "T-0005"}));
    let result = workspace_groups(&repos(), &[parent(), first(), grandchild, own], &[], None);

    assert_eq!(result.children.len(), 1);
    assert_eq!(result.children["T-0001"], [first()]);
    let mut open: Vec<&str> = ids(&result.groups[0].open);
    open.sort_unstable();
    assert_eq!(open, ["T-0001", "T-0004", "T-0005"]);
}

#[test]
fn orders_children_by_creation_then_by_id_and_keeps_the_order_on_live_updates() {
    let twin =
        make_task(json!({"id": "T-0006", "parentId": "T-0001", "createdAt": first().created_at}));
    let order = |tasks: &[Task]| -> Vec<String> {
        let result = workspace_groups(&repos(), tasks, &[], None);
        result.children["T-0001"]
            .iter()
            .map(|task| task.id.clone())
            .collect()
    };

    assert_eq!(
        order(&[parent(), later(), twin.clone(), first()]),
        ["T-0002", "T-0006", "T-0003"]
    );
    let updated = Task {
        state: TaskState::NeedsInput,
        updated_at: "2026-10-09T09:00:00.000Z".into(),
        ..first()
    };
    assert_eq!(
        order(&[parent(), later(), twin, updated]),
        ["T-0002", "T-0006", "T-0003"]
    );
}

#[test]
fn keeps_the_order_of_top_level_rows_when_one_of_them_changes() {
    let a = make_task(json!({"id": "T-0007", "createdAt": "2026-10-08T12:00:00.000Z"}));
    let b = make_task(json!({"id": "T-0008", "createdAt": "2026-10-08T13:00:00.000Z"}));
    let order = |tasks: &[Task]| -> Vec<String> {
        let result = workspace_groups(&repos(), tasks, &[], None);
        result.groups[0]
            .open
            .iter()
            .map(|task| task.id.clone())
            .collect()
    };

    assert_eq!(
        order(&[a.clone(), b.clone(), parent()]),
        ["T-0008", "T-0007", "T-0001"]
    );
    let touched = Task {
        title: "Renamed".into(),
        updated_at: "2026-10-09T09:00:00.000Z".into(),
        ..a
    };
    assert_eq!(
        order(&[touched, b, parent()]),
        ["T-0008", "T-0007", "T-0001"]
    );
}

#[test]
fn keeps_finished_and_pinned_subtasks_where_they_were() {
    let done = Task {
        state: TaskState::Done,
        ..first()
    };
    let result = workspace_groups(
        &repos(),
        &[parent(), done.clone(), later()],
        &pins(&["T-0003"]),
        None,
    );

    assert_eq!(result.groups[0].finished, [done]);
    assert_eq!(result.pinned, [later()]);
    assert!(result.children.is_empty());
}

#[test]
fn adds_the_repositories_that_only_tasks_name_default_for_tasks_without_one() {
    let tasks = [
        make_task(json!({"id": "T-0001"})),
        make_task(json!({"id": "T-0002", "repo": "api"})),
    ];
    let web = RepoRef {
        id: "web".into(),
        name: "Web app".into(),
    };

    let known = known_repos(std::slice::from_ref(&web), &tasks);

    let pair = |id: &str, name: &str| RepoRef {
        id: id.into(),
        name: name.into(),
    };
    assert_eq!(known, [web, pair("default", "default"), pair("api", "api")]);
    assert!(known_repos::<Task>(&[], &[]).is_empty());
}

#[test]
fn drops_the_part_that_names_the_task() {
    let branch = |id: &str, branch: Option<&str>| {
        short_branch(&Task {
            id: id.into(),
            branch: branch.map(Into::into),
            ..Task::default()
        })
    };
    assert_eq!(
        branch("T-0012", Some("natamux/t-0012-fix-login")),
        "fix-login"
    );
    assert_eq!(
        branch("T-0012", Some("my-app/t-0012-fix-login")),
        "fix-login"
    );
    assert_eq!(branch("T-0012", Some("my-app/T-0012")), "my-app/T-0012");
    assert_eq!(branch("T-0012", Some("feature/x")), "feature/x");
    assert_eq!(branch("T-0012", None), "");
}

#[test]
fn the_groups_hold_the_tasks_they_were_given_not_copies() {
    let pinned = make_task(json!({"id": "T-0009", "state": "done"}));
    let shared = [parent(), first(), pinned].map(Arc::new);
    let result = super::workspace_groups(
        &repos(),
        &shared,
        &pins(&["T-0009"]),
        None,
        None,
        SidebarSort::Newest,
    );
    assert!(Arc::ptr_eq(&result.groups[0].open[0], &shared[0]));
    assert!(Arc::ptr_eq(&result.children["T-0001"][0], &shared[1]));
    assert!(Arc::ptr_eq(&result.groups[0].nested[0], &shared[1]));
    assert!(Arc::ptr_eq(&result.pinned[0], &shared[2]));
}

fn at_hour(id: &str, hour: u32, extra: Value) -> Task {
    let mut fields = json!({"id": id, "createdAt": format!("2026-10-08T{hour:02}:00:00.000Z")});
    if let (Some(fields), Value::Object(extra)) = (fields.as_object_mut(), extra) {
        fields.extend(extra);
    }
    make_task(fields)
}

#[test]
fn oldest_first_sorts_the_open_rows_but_finished_rows_stay_newest_first() {
    let tasks = [
        at_hour("T-0001", 9, json!({})),
        at_hour("T-0002", 10, json!({"state": "done"})),
        at_hour("T-0003", 11, json!({})),
        at_hour("T-0004", 12, json!({"state": "cancelled"})),
        at_hour("T-0005", 13, json!({"repo": "web"})),
        at_hour("T-0006", 14, json!({"repo": "web"})),
    ];
    let result = sorted_groups(&repos(), &tasks, &[], None, SidebarSort::Oldest);
    assert_eq!(ids(&result.groups[0].open), ["T-0001", "T-0003"]);
    assert_eq!(ids(&result.groups[0].finished), ["T-0004", "T-0002"]);
    assert_eq!(ids(&result.groups[1].open), ["T-0005", "T-0006"]);
}

#[test]
fn a_sort_leaves_pins_subtasks_finished_rows_and_the_held_task_alone() {
    let tasks = [
        at_hour("T-0001", 9, json!({"title": "zeta"})),
        at_hour(
            "T-0002",
            10,
            json!({"title": "b child", "parentId": "T-0001"}),
        ),
        at_hour(
            "T-0003",
            11,
            json!({"title": "a child", "parentId": "T-0001"}),
        ),
        at_hour("T-0004", 12, json!({"title": "c pin"})),
        at_hour("T-0005", 13, json!({"title": "a pin"})),
        at_hour("T-0006", 14, json!({"title": "b done", "state": "done"})),
        at_hour("T-0007", 15, json!({"title": "a done", "state": "done"})),
        at_hour("T-0008", 16, json!({"title": "held", "state": "done"})),
        at_hour("T-0009", 17, json!({"title": "alpha"})),
    ];
    let pinned = pins(&["T-0004", "T-0005"]);
    for sort in SidebarSort::ALL {
        let result = sorted_groups(&repos(), &tasks, &pinned, Some("T-0008"), sort);
        assert_eq!(ids(&result.pinned), ["T-0004", "T-0005"], "{sort:?}");
        assert_eq!(ids(&result.children["T-0001"]), ["T-0002", "T-0003"]);
        assert_eq!(ids(&result.groups[0].finished), ["T-0007", "T-0006"]);
        assert!(ids(&result.groups[0].open).contains(&"T-0008"), "{sort:?}");
    }
    let by_title = sorted_groups(&repos(), &tasks, &[], None, SidebarSort::Title);
    assert_eq!(
        ids(&by_title.groups[0].open),
        ["T-0005", "T-0009", "T-0004", "T-0001"]
    );
}
