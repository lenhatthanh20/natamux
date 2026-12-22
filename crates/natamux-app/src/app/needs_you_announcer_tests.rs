use natamux_proto::tasks::task::TaskState;

use super::*;

fn waiting(id: &str, title: &str) -> Task {
    Task {
        id: id.into(),
        title: title.into(),
        state: TaskState::NeedsInput,
        ..Task::default()
    }
}

fn first() -> Task {
    waiting("T-0001", "Fix the token refresh race in the login flow")
}

#[test]
fn says_nothing_for_the_tasks_that_wait_when_the_page_opens() {
    let mut announcer = NeedsYouAnnouncer::default();
    announcer.update(&[first()], true);
    assert_eq!(announcer.text(), "");
}

#[test]
fn says_nothing_for_the_tasks_that_wait_when_the_task_list_first_loads() {
    let mut announcer = NeedsYouAnnouncer::default();
    announcer.update::<Task>(&[], false);
    announcer.update(&[first()], true);
    assert_eq!(announcer.text(), "");
}

#[test]
fn names_a_task_that_starts_to_wait_politely() {
    let mut announcer = NeedsYouAnnouncer::default();
    announcer.update(&[first()], true);
    announcer.update(&[first(), waiting("T-0002", "Add CSV export")], true);
    assert_eq!(announcer.text(), "Add CSV export needs you");
}

#[test]
fn names_every_task_that_starts_to_wait_at_once() {
    let mut announcer = NeedsYouAnnouncer::default();
    announcer.update(&[first()], true);
    announcer.update(
        &[
            first(),
            waiting("T-0002", "Add CSV export"),
            waiting("T-0003", "Fix login"),
        ],
        true,
    );
    assert_eq!(
        announcer.text(),
        "Add CSV export needs you. Fix login needs you"
    );
}

#[test]
fn says_nothing_new_when_a_task_stops_waiting() {
    let mut announcer = NeedsYouAnnouncer::default();
    announcer.update(&[first(), waiting("T-0002", "Add CSV export")], true);
    announcer.update(&[first()], true);
    assert_eq!(announcer.text(), "");
}

#[test]
fn names_a_task_again_when_it_stops_waiting_and_then_waits_again() {
    let mut announcer = NeedsYouAnnouncer::default();
    let later = waiting("T-0002", "Ship docs");
    let other = waiting("T-0003", "Fix login");
    announcer.update(&[first()], true);
    announcer.update(&[first(), later.clone()], true);
    announcer.update(&[first(), other.clone()], true);
    assert_eq!(announcer.text(), "Fix login needs you");
    announcer.update(&[first(), other, later], true);
    assert_eq!(announcer.text(), "Ship docs needs you");
}
