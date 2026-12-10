use natamux_proto::agents::activity::AgentActivity;

use super::tests::{task_at, task_message};
use super::*;

#[test]
fn activity_usage_and_jobs_come_from_their_bodies_and_limits_are_still_read() {
    let mut stale = Stale::default();
    let none = BTreeSet::new();
    stale.note(
        r#"{"kind":"activity.changed","taskId":"T-1","activity":{"1":{"text":"Edit a.ts","at":"t"}}}"#,
        &none,
    );
    stale.note(
        r#"{"kind":"activity.changed","taskId":"T-2","activity":{}}"#,
        &none,
    );
    stale.note(
        r#"{"kind":"usage.changed","taskId":"T-1","usage":{"tokens":3,"costUsd":0.25,"unpricedModels":[],"stages":[]}}"#,
        &none,
    );
    stale.note(
        r#"{"kind":"jobs.changed","jobs":[{"id":"j1","kind":"fetch","label":"Fetch","startedAt":"t"}]}"#,
        &none,
    );
    stale.note(r#"{"kind":"limits.changed","limits":[]}"#, &none);
    assert!(!stale.activity && !stale.usage && !stale.jobs);
    // The daemon's GET leaves out windows that reset; the message body does not.
    assert!(stale.limits);
    let line = AgentActivity {
        text: "Edit a.ts".into(),
        at: "t".into(),
    };
    let usage = TaskUsage {
        tokens: 3,
        cost_usd: Some(0.25),
        ..TaskUsage::default()
    };
    let job = Job {
        id: "j1".into(),
        kind: "fetch".into(),
        label: "Fetch".into(),
        task_id: None,
        started_at: "t".into(),
        progress: None,
    };
    assert_eq!(
        stale.passed,
        [
            DashboardEvent::ActivityOf {
                task_id: "T-1".into(),
                activity: [("1".to_string(), line)].into(),
            },
            DashboardEvent::ActivityOf {
                task_id: "T-2".into(),
                activity: TaskActivity::new(),
            },
            DashboardEvent::UsageOf {
                task_id: "T-1".into(),
                usage,
            },
            DashboardEvent::Jobs(vec![job]),
        ]
    );
}

#[test]
fn a_body_the_feed_cannot_read_marks_its_part_for_a_read() {
    let mut stale = Stale::default();
    let none = BTreeSet::new();
    stale.note(r#"{"kind":"activity.changed","taskId":"T-1"}"#, &none);
    stale.note(r#"{"kind":"usage.changed","usage":{}}"#, &none);
    stale.note(r#"{"kind":"jobs.changed","jobs":[{"id":1}]}"#, &none);
    assert!(stale.activity && stale.usage && stale.jobs);
    assert!(stale.passed.is_empty());
}

/// `live::follow` sends these at once during a round, and `Stale::note` passes the same.
#[test]
fn task_events_give_the_task_then_its_log_line_and_whether_to_read_the_list() {
    let task = task_at("T-1", "One", "a");
    let changed = DashboardEvent::TaskChanged(Box::new(task.clone()));
    let logged = DashboardEvent::TaskLogged {
        task_id: "T-1".into(),
    };
    let (none, logged_only) = (Vec::new(), vec![logged.clone()]);
    let (body_only, with_log) = (vec![changed.clone()], vec![changed, logged]);
    let cases = [
        (task_message("task.created", &task, None), &body_only, false),
        (task_message("task.changed", &task, None), &body_only, false),
        (
            task_message("task.updated", &task, Some(false)),
            &with_log,
            false,
        ),
        (
            task_message("task.updated", &task, Some(true)),
            &with_log,
            true,
        ),
        (
            r#"{"kind":"task.deleted","taskId":"T-1"}"#.into(),
            &none,
            true,
        ),
        (
            r#"{"kind":"task.updated","task":{"id":"T-1"}}"#.into(),
            &logged_only,
            true,
        ),
    ];
    for (message, passed, read) in cases {
        assert_eq!(
            task_events(&message),
            Some((passed.clone(), read)),
            "{message}"
        );
        let mut stale = Stale::default();
        stale.note(&message, &BTreeSet::new());
        assert_eq!((&stale.passed, stale.tasks), (passed, read), "{message}");
    }
    assert_eq!(task_events(r#"{"kind":"repos.changed"}"#), None);
}
