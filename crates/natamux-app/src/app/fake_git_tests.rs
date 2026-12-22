use futures::channel::mpsc::UnboundedReceiver;

use natamux_proto::workspaces::review_comments::{CommentSide, CommentState, ReviewComment};

use super::*;

const REVIEWED: &str = "T-0143";
const IMAGE: &str = "T-0147";

fn paths(fake: &FakeDaemon, id: &str) -> Vec<String> {
    let data = fake.data();
    data.changed(id)
        .iter()
        .map(|entry| entry.path.clone())
        .collect()
}

fn heard(receiver: &mut UnboundedReceiver<DashboardEvent>) -> Vec<DashboardEvent> {
    let mut events = Vec::new();
    while let Ok(event) = receiver.try_recv() {
        events.push(event);
    }
    events
}

fn code(error: ClientError) -> (u16, String) {
    match error {
        ClientError::Status { status, message } => (status, message),
        other => panic!("not a status error: {other}"),
    }
}

#[test]
fn the_seed_reads() {
    let fake = FakeDaemon::default();
    assert_eq!(
        paths(&fake, REVIEWED),
        ["src/checkout.ts", "test/coupon.test.ts"]
    );
    assert_eq!(paths(&fake, IMAGE), ["public/banner.png"]);
    assert!(paths(&fake, "T-0144").is_empty());
    let data = fake.data();
    let graph = &data.graphs[REVIEWED];
    assert_eq!(graph.commits.len(), 10);
    assert_eq!(
        graph
            .commits
            .iter()
            .filter(|commit| commit.on_branch)
            .count(),
        6
    );
    assert_eq!(graph.commits[0].hash, graph.head);
    assert_eq!(
        graph.commits[0].refs,
        ["natamux/t-0143-rust-migration-phase-1"]
    );
    assert!(graph.commits.iter().any(|commit| commit.refs.len() == 3));
    for commit in &graph.commits {
        assert!(commit.hash.len() >= 7 && commit.hash.chars().all(|c| c.is_ascii_hexdigit()));
        assert!(commit.date.as_str() < NOW);
    }
}

#[test]
fn a_file_diff_has_both_texts_and_two_hunks_worth_of_lines() {
    let fake = FakeDaemon::default();
    let edited = fake.file_diff(REVIEWED, "src/checkout.ts").unwrap();
    assert_eq!(edited.status, ChangeStatus::Modified);
    let original = edited.original.unwrap();
    let modified = edited.modified.unwrap();
    assert!(original.contains("return total(items) - coupon\n"));
    assert!(modified.contains("const amount = total(items) - Math.max(0, coupon)\n"));
    assert!(modified.contains("return Math.max(0, amount)\n"));
    assert_eq!(modified.lines().count(), original.lines().count() + 2);
    let new = fake.file_diff(REVIEWED, "test/coupon.test.ts").unwrap();
    assert_eq!(new.status, ChangeStatus::Untracked);
    assert_eq!(new.original, None);
    assert_eq!(new.modified.unwrap().lines().count(), 5);
}

#[test]
fn a_blame_has_two_commits_and_a_new_file_is_not_tracked() {
    let fake = FakeDaemon::default();
    let blame = fake
        .blame(REVIEWED, "src/checkout.ts", ImageSide::Modified)
        .unwrap();
    assert!(blame.tracked);
    assert_eq!(blame.commits.len(), 2);
    assert_eq!((blame.runs[1].start, blame.runs[1].commit), (3, 1));
    let new = fake
        .blame(REVIEWED, "test/coupon.test.ts", ImageSide::Modified)
        .unwrap();
    assert!(!new.tracked);
    assert!(new.runs.is_empty());
}

#[test]
fn a_diff_of_a_path_that_is_not_changed_is_404() {
    let fake = FakeDaemon::default();
    let missing = fake.file_diff(REVIEWED, "src/none.ts").unwrap_err();
    assert_eq!(code(missing).0, 404);
    assert_eq!(
        code(fake.file_diff("T-0144", "src/checkout.ts").unwrap_err()).0,
        404
    );
}

#[test]
fn the_whole_branch_has_the_committed_files_too() {
    let fake = FakeDaemon::default();
    let whole = |task: &str| -> Vec<(String, ChangeStatus)> {
        let list = fake.list_changes_in(task, ChangeScope::Branch).unwrap();
        list.into_iter()
            .map(|entry| (entry.path, entry.status))
            .collect()
    };
    let checkout = ("src/checkout.ts".to_string(), ChangeStatus::Modified);
    let coupon = "test/coupon.test.ts".to_string();
    let cart = ("src/cart.ts".to_string(), ChangeStatus::Modified);
    let before = [
        cart.clone(),
        checkout.clone(),
        (coupon.clone(), ChangeStatus::Untracked),
    ];
    assert_eq!(whole(REVIEWED), before);
    let missing = fake.file_diff(REVIEWED, "src/cart.ts").unwrap_err();
    assert_eq!(code(missing).0, 404);

    fake.commit(REVIEWED, "Clamp the coupon".into()).unwrap();
    assert!(paths(&fake, REVIEWED).is_empty());
    let after = [cart, checkout, (coupon, ChangeStatus::Added)];
    assert_eq!(whole(REVIEWED), after);
    let scope = ChangeScope::Branch;
    let diff = fake.file_diff_in(REVIEWED, scope, "src/checkout.ts");
    assert!(diff.unwrap().modified.is_some());
}

#[test]
fn an_image_is_a_480_by_300_png_and_other_cases_are_refused() {
    let fake = FakeDaemon::default();
    let scope = ChangeScope::Uncommitted;
    let bytes = fake
        .file_image(IMAGE, scope, "public/banner.png", ImageSide::Modified)
        .unwrap();
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(&bytes[12..16], b"IHDR");
    assert_eq!(
        u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]),
        480
    );
    assert_eq!(
        u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]),
        300
    );
    let not_image = fake.file_image(REVIEWED, scope, "src/checkout.ts", ImageSide::Modified);
    assert_eq!(code(not_image.unwrap_err()).0, 400);
    let new_file = fake.file_image(IMAGE, scope, "public/banner.png", ImageSide::Original);
    assert_eq!(code(new_file.unwrap_err()).0, 404);
    let unchanged = fake.file_image(IMAGE, scope, "public/other.png", ImageSide::Modified);
    assert_eq!(code(unchanged.unwrap_err()).0, 404);
}

#[test]
fn a_commit_clears_the_changes_moves_the_branch_and_tells_the_feed() {
    let fake = FakeDaemon::default();
    let (mut feed, _sender) = fake.watch();
    heard(&mut feed);
    let before = fake.data().graphs[REVIEWED].clone();
    let done = fake
        .commit(REVIEWED, "Fix the total\n\nBody".into())
        .unwrap();
    assert!(paths(&fake, REVIEWED).is_empty());
    let data = fake.data();
    let graph = &data.graphs[REVIEWED];
    assert_eq!(graph.head, done.hash);
    assert_eq!(graph.commits.len(), before.commits.len() + 1);
    let top = &graph.commits[0];
    assert_eq!(top.parents, std::slice::from_ref(&before.head));
    assert_eq!(top.subject, "Fix the total");
    assert!(top.on_branch);
    assert_eq!(top.refs, before.commits[0].refs);
    assert!(graph.commits[1].refs.is_empty());
    assert_eq!(graph.ahead, Some(7));
    assert_eq!(
        graph.push,
        Some(PushStatus::Tracked {
            unpushed: 3,
            unpulled: 0
        })
    );
    assert_eq!(done.task.updated_at, NOW);
    assert!(
        data.events[REVIEWED]
            .iter()
            .any(|stored| stored.event.kind == "git.committed")
    );
    drop(data);
    let events = heard(&mut feed);
    assert!(events.iter().any(|event| matches!(
        event,
        DashboardEvent::WorkspaceChanged { task_id } if task_id == REVIEWED
    )));
}

#[test]
fn a_commit_with_nothing_changed_is_409() {
    let fake = FakeDaemon::default();
    let (status, message) = code(fake.commit("T-0144", "x".into()).unwrap_err());
    assert_eq!(status, 409);
    assert_eq!(
        message,
        "There is nothing to commit. The workspace matches its last commit."
    );
    assert_eq!(code(fake.commit_message("T-0144").unwrap_err()).0, 409);
    assert_eq!(code(fake.commit("T-9999", "x".into()).unwrap_err()).0, 404);
}

#[test]
fn a_drafted_message_names_the_title_and_the_files() {
    let fake = FakeDaemon::default();
    let draft = fake.commit_message(REVIEWED).unwrap();
    assert_eq!(draft.source, DraftSource::Agent);
    assert_eq!(draft.agent, "claude-code");
    assert!(draft.message.contains("- src/checkout.ts"));
    assert!(draft.message.contains("- test/coupon.test.ts"));
    assert!(draft.message.lines().next().unwrap().chars().count() <= COMMIT_SUBJECT_MAX);
}

#[test]
fn a_rollback_can_be_undone() {
    let fake = FakeDaemon::default();
    let (mut feed, _sender) = fake.watch();
    heard(&mut feed);
    let done = fake
        .rollback(REVIEWED, vec!["test/coupon.test.ts".into()])
        .unwrap();
    assert_eq!(done.files, 1);
    assert_eq!(paths(&fake, REVIEWED), ["src/checkout.ts"]);
    let events = heard(&mut feed);
    assert!(
        events
            .iter()
            .any(|event| matches!(event, DashboardEvent::WorkspaceChanged { .. }))
    );
    let back = fake.undo_rollback(REVIEWED).unwrap();
    assert_eq!(back.files, 1);
    assert_eq!(
        paths(&fake, REVIEWED),
        ["src/checkout.ts", "test/coupon.test.ts"]
    );
    assert_eq!(
        code(fake.undo_rollback(REVIEWED).unwrap_err()),
        (409, "Nothing to undo.".into())
    );
}

#[test]
fn a_rollback_refuses_a_missing_path_and_a_conflict_and_changes_nothing() {
    let fake = FakeDaemon::default();
    let both = vec!["src/checkout.ts".into(), "src/none.ts".into()];
    assert_eq!(code(fake.rollback(REVIEWED, both).unwrap_err()).0, 404);
    assert_eq!(paths(&fake, REVIEWED).len(), 2);
    fake.data().changes.get_mut(REVIEWED).unwrap()[0].status = ChangeStatus::Conflict;
    let (status, message) = code(
        fake.rollback(REVIEWED, vec!["src/checkout.ts".into()])
            .unwrap_err(),
    );
    assert_eq!(status, 409);
    assert_eq!(message, "src/checkout.ts has a conflict. Resolve it first");
    assert_eq!(paths(&fake, REVIEWED).len(), 2);
}

#[test]
fn a_commit_drops_the_undo() {
    let fake = FakeDaemon::default();
    fake.rollback(REVIEWED, vec!["test/coupon.test.ts".into()])
        .unwrap();
    fake.commit(REVIEWED, "Keep one file".into()).unwrap();
    assert_eq!(code(fake.undo_rollback(REVIEWED).unwrap_err()).0, 409);
    assert!(paths(&fake, REVIEWED).is_empty());
}

#[test]
fn a_comment_needs_an_agent_in_terminal_1() {
    let fake = FakeDaemon::default();
    let task = fake.send_to_agent(REVIEWED, "Add a test".into()).unwrap();
    assert_eq!(task.updated_at, NOW);
    let events = fake.list_events(REVIEWED).unwrap();
    let last = events.last().unwrap();
    assert_eq!(last.event.kind, "review.commented");
    assert_eq!(last.event.payload["text"], "Add a test");
    let (status, message) = code(fake.send_to_agent("T-0139", "Hi".into()).unwrap_err());
    assert_eq!(status, 409);
    assert_eq!(
        message,
        "No agent runs in the terminal of T-0139. Start the agent first"
    );
    assert_eq!(
        code(fake.send_to_agent("T-9999", "Hi".into()).unwrap_err()).0,
        404
    );
}

fn add(fake: &FakeDaemon, path: &str, lines: (u32, u32), body: &str) -> ReviewComment {
    fake.add_review_comment(REVIEWED, path, CommentSide::New, lines, body.into())
        .unwrap()
}

#[test]
fn a_review_comment_is_a_draft_with_its_quote_and_the_next_id() {
    let fake = FakeDaemon::default();
    let (mut feed, _sender) = fake.watch();
    heard(&mut feed);
    let first = add(&fake, "src/checkout.ts", (5, 6), "  Rename it  ");
    assert_eq!(
        (first.id.as_str(), first.state),
        ("c1", CommentState::Draft)
    );
    assert_eq!(first.body, "Rename it");
    assert_eq!(
        first.quote,
        "  const amount = total(items) - Math.max(0, coupon)\n  return Math.max(0, amount)"
    );
    let whole = add(&fake, "src/checkout.ts", (0, 0), "Split the file");
    assert_eq!((whole.id.as_str(), whole.quote.as_str()), ("c2", ""));
    fake.delete_review_comment(REVIEWED, "c2").unwrap();
    assert_eq!(add(&fake, "src/checkout.ts", (1, 1), "x").id, "c3");
    assert!(heard(&mut feed).iter().any(|event| matches!(
        event,
        DashboardEvent::ReviewCommentsChanged { task_id } if task_id == REVIEWED
    )));
}

#[test]
fn the_list_is_sorted_by_file_then_line() {
    let fake = FakeDaemon::default();
    add(&fake, "test/coupon.test.ts", (2, 2), "b");
    add(&fake, "src/checkout.ts", (6, 6), "c");
    add(&fake, "src/checkout.ts", (1, 1), "a");
    let ids: Vec<String> = fake
        .review_comments(REVIEWED)
        .unwrap()
        .into_iter()
        .map(|comment| comment.id)
        .collect();
    assert_eq!(ids, ["c3", "c2", "c1"]);
}

#[test]
fn a_bad_comment_is_400_and_an_unknown_task_or_comment_is_404() {
    let fake = FakeDaemon::default();
    let bad = |lines: (u32, u32), body: &str| {
        let answer = fake.add_review_comment(
            REVIEWED,
            "src/checkout.ts",
            CommentSide::New,
            lines,
            body.into(),
        );
        code(answer.unwrap_err()).0
    };
    assert_eq!(bad((1, 1), "   "), 400);
    assert_eq!(bad((3, 2), "x"), 400);
    assert_eq!(bad((0, 2), "x"), 400);
    assert_eq!(bad((8, 40), "x"), 400);
    assert_eq!(bad((1, 1), &"x".repeat(5_001)), 400);
    let none = fake.review_comments("T-9999");
    assert_eq!(code(none.unwrap_err()).0, 404);
    assert_eq!(
        code(fake.delete_review_comment(REVIEWED, "c9").unwrap_err()).0,
        404
    );
    let patch = fake.update_review_comment(REVIEWED, "c9", Some("x".into()), None);
    assert_eq!(code(patch.unwrap_err()).0, 404);
}

#[test]
fn only_a_draft_changes_its_body_and_only_a_sent_one_resolves() {
    let fake = FakeDaemon::default();
    add(&fake, "src/checkout.ts", (1, 1), "One");
    let edited = fake
        .update_review_comment(REVIEWED, "c1", Some("Two".into()), None)
        .unwrap();
    assert_eq!(edited.body, "Two");
    let early = fake.update_review_comment(REVIEWED, "c1", None, Some(CommentState::Resolved));
    assert_eq!(code(early.unwrap_err()).0, 409);
    fake.send_review_comments(REVIEWED).unwrap();
    let late = fake.update_review_comment(REVIEWED, "c1", Some("Three".into()), None);
    assert_eq!(code(late.unwrap_err()).0, 409);
    let resolved = fake
        .update_review_comment(REVIEWED, "c1", None, Some(CommentState::Resolved))
        .unwrap();
    assert_eq!(resolved.resolved_at.as_deref(), Some(NOW));
    let again = fake
        .update_review_comment(REVIEWED, "c1", None, Some(CommentState::Sent))
        .unwrap();
    assert_eq!((again.state, again.resolved_at), (CommentState::Sent, None));
}

#[test]
fn a_send_marks_every_draft_sent_and_records_the_ids() {
    let fake = FakeDaemon::default();
    add(&fake, "src/checkout.ts", (1, 1), "One");
    add(&fake, "src/checkout.ts", (2, 2), "Two");
    let answer = fake.send_review_comments(REVIEWED).unwrap();
    assert!(
        answer
            .comments
            .iter()
            .all(|c| c.state == CommentState::Sent)
    );
    assert!(
        answer
            .comments
            .iter()
            .all(|c| c.sent_at.as_deref() == Some(NOW))
    );
    let events = fake.list_events(REVIEWED).unwrap();
    let last = events.last().unwrap();
    assert_eq!(last.event.kind, "review.commented");
    assert_eq!(last.event.payload["comments"], json!(["c1", "c2"]));
    let again = fake.send_review_comments(REVIEWED).unwrap_err();
    assert_eq!(code(again).0, 409);
}

#[test]
fn a_send_with_no_agent_leaves_the_drafts_as_drafts() {
    let fake = FakeDaemon::default();
    let draft = fake
        .add_review_comment("T-0139", "src/a.ts", CommentSide::New, (0, 0), "Hi".into())
        .unwrap();
    let (status, message) = code(fake.send_review_comments("T-0139").unwrap_err());
    assert_eq!(status, 409);
    assert!(message.starts_with("No agent runs in the terminal of T-0139"));
    assert_eq!(fake.review_comments("T-0139").unwrap()[0], draft);
}

#[test]
fn the_shot_state_has_3_comments_on_2_files_and_one_is_outdated() {
    let fake = FakeDaemon::default();
    assert!(fake.review_comments(REVIEWED).unwrap().is_empty());
    fake.show_review_comments(REVIEWED);
    let list = fake.review_comments(REVIEWED).unwrap();
    assert_eq!(list.len(), 3);
    assert_eq!(list.iter().filter(|c| c.outdated).count(), 1);
    assert_eq!(
        list.iter()
            .filter(|c| c.state == CommentState::Sent)
            .count(),
        1
    );
    let mut files: Vec<&str> = list.iter().map(|c| c.path.as_str()).collect();
    files.dedup();
    assert_eq!(files.len(), 2);
    assert_eq!(add(&fake, "src/checkout.ts", (1, 1), "x").id, "c4");
}

#[test]
fn the_vast_changes_are_listed_with_their_texts_in_200_folders() {
    let fake = FakeDaemon::default();
    let before = paths(&fake, REVIEWED).len();
    fake.put_vast_changes(REVIEWED, 1_000);
    let list = paths(&fake, REVIEWED);
    assert_eq!(list.len(), before + 1_000);
    let folders: std::collections::BTreeSet<&str> = list
        .iter()
        .filter(|path| path.starts_with("bench/vast/"))
        .filter_map(|path| path.rsplit_once('/').map(|(folder, _)| folder))
        .collect();
    assert_eq!(folders.len(), 200);
    let diff = fake
        .file_diff(REVIEWED, "bench/vast/d007/file7.ts")
        .unwrap();
    assert_eq!(diff.original.as_deref(), Some("export const a7 = 1;\n"));
    assert_eq!(diff.modified.as_deref(), Some("export const a7 = 2;\n"));
}
