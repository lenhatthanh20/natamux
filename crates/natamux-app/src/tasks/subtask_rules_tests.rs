use super::*;

fn task(id: &str, parent: Option<&str>, state: TaskState) -> Task {
    Task {
        id: id.into(),
        parent_id: parent.map(str::to_owned),
        state,
        stage: "implement".into(),
        ..Task::default()
    }
}

fn asks(mut task: Task, questions: &[(&str, &str)]) -> Task {
    let open = questions.iter().map(|(id, at)| OpenQuestion {
        id: (*id).into(),
        message: "Keep it?".into(),
        at: (*at).into(),
    });
    task.questions = open.collect();
    task
}

#[test]
fn counts_the_open_questions_of_each_parent_and_finds_the_oldest() {
    let at = |minute: u32| format!("2026-10-22T09:{minute:02}:00.000Z");
    let (early, late) = (at(5), at(20));
    let own = [("T-1/q1", early.as_str())];
    let tasks = [
        task("T-1", None, TaskState::Running),
        asks(
            task("T-10", Some("T-1"), TaskState::Idle),
            &[("T-10/q1", late.as_str())],
        ),
        asks(
            task("T-3", Some("T-1"), TaskState::Idle),
            &[("T-3/q1", late.as_str()), ("T-3/q2", early.as_str())],
        ),
        // A finished subtask waits for nothing, and a task with no parent asks none.
        asks(task("T-4", Some("T-1"), TaskState::Done), &own),
        asks(task("T-5", None, TaskState::Idle), &own),
    ];
    assert_eq!(question_counts(&tasks), [("T-1".to_owned(), 3)].into());
    assert_eq!(oldest_question("T-1", &tasks).as_deref(), Some("T-3/q2"));
    assert_eq!(oldest_question("T-3", &tasks), None);
    let ids: Vec<&str> = subtasks_of("T-1", &tasks)
        .iter()
        .map(|task| task.id.as_str())
        .collect();
    assert_eq!(ids, ["T-3", "T-4", "T-10"]);
    // The subtask's own Details show its own questions.
    assert_eq!(questions_about(&tasks[2], &tasks).len(), 2);
    assert_eq!(questions_about(&tasks[0], &tasks).len(), 3);
}

#[test]
fn says_who_waits_and_who_was_first() {
    assert_eq!(ask_count(1), "1 question");
    assert_eq!(ask_count(2), "2 questions");
    let now = crate::tasks::task_time::parse_iso_ms("2026-10-22T09:31:00.000Z").unwrap();
    let asked = asks_text("2026-10-22T09:19:00.000Z", now);
    assert_eq!(asked, "Asks the parent · 12m");
    assert_eq!(
        late_answer("parent", "T-1"),
        "Too late, nothing was sent. T-1 answered."
    );
    assert!(late_answer("terminal", "T-1").ends_with("in the terminal."));
    assert!(late_answer("owner", "T-1").ends_with("You answered already."));
}

#[test]
fn the_second_line_has_the_stage_the_pull_request_and_the_summary() {
    let mut done = task("T-2", Some("T-1"), TaskState::Done);
    done.pr = Some("https://github.com/o/r/pull/851".into());
    done.summary = Some("\nThe new format has 14 columns.\nMore.".into());
    let line = subtask_line(&done, &[], None);
    assert_eq!(line.stage, None);
    let pull_request = line.pull_request.unwrap();
    assert_eq!(pull_request.0, "PR #851 open");
    assert_eq!(line.note.as_deref(), Some("The new format has 14 columns."));

    let ready = task("T-3", Some("T-1"), TaskState::Ready);
    let line = subtask_line(&ready, &["T-2".into()], None);
    assert_eq!(line.stage.as_deref(), Some("Implement"));
    assert_eq!(line.note.as_deref(), Some("Waits for T-2 to be done"));
    let mut held = ready;
    held.workspace = Some("/w".into());
    held.slot_stages = vec!["implement".into()];
    let line = subtask_line(&held, &[], None);
    assert_eq!(line.note.as_deref(), Some("Waits for a free agent slot"));

    let running = task("T-4", Some("T-1"), TaskState::Running);
    assert_eq!(subtask_line(&running, &[], None).note, None);
    let failed = task("T-5", Some("T-1"), TaskState::Failed);
    let line = subtask_line(&failed, &[], None);
    assert_eq!(line.note.as_deref(), Some("The agent failed."));
}

#[test]
fn a_cancel_names_the_subtasks_that_keep_working() {
    let mut tasks = vec![
        task("T-1", None, TaskState::Running),
        task("T-4", Some("T-1"), TaskState::Done),
        task("T-5", Some("T-1"), TaskState::Cancelled),
        task("T-6", Some("T-2"), TaskState::Running),
    ];
    assert_eq!(keeps_working_text("T-1", &tasks), None);
    tasks.push(task("T-10", Some("T-1"), TaskState::Idle));
    assert_eq!(
        keeps_working_text("T-1", &tasks).as_deref(),
        Some("Its subtask T-10 keeps working.")
    );
    tasks.push(task("T-3", Some("T-1"), TaskState::Running));
    assert_eq!(
        keeps_working_text("T-1", &tasks).as_deref(),
        Some("Its subtasks T-3 and T-10 keep working.")
    );
    tasks.push(task("T-12", Some("T-1"), TaskState::Failed));
    assert_eq!(
        keeps_working_text("T-1", &tasks).as_deref(),
        Some("Its subtasks T-3, T-10 and T-12 keep working.")
    );
}
