use super::*;

fn names(texts: &[&str]) -> Vec<String> {
    texts.iter().map(ToString::to_string).collect()
}

fn missing(cause: NotMergedCause, files: &[&str], detail: &str) -> MissingWork {
    let failure = NotMerged {
        cause,
        files: names(files),
        detail: detail.into(),
    };
    let refs = names(&["origin/natamux/t-1", "natamux/t-3"]);
    MissingWork::not_merged(names(&["T-2", "T-3"]), refs, &failure)
}

fn message(work: &MissingWork) -> String {
    let warning = work.warning("implement");
    warning["message"].as_str().unwrap().to_string()
}

#[test]
fn a_conflict_names_its_files_and_how_to_go_on() {
    let work = missing(NotMergedCause::Conflict, &["src/api.rs", "a].md"], "");

    assert_eq!(
        message(&work),
        "Could not bring in the work of T-2, T-3: origin/natamux/t-1 has conflicts in src/api.rs, \
         a].md. The merge was undone and the agent was told"
    );
    let expected = "\
Before anything else: this branch does not have the work of T-2, T-3. Natamux tried to merge origin/natamux/t-1, met conflicts and undid the merge. Files with conflicts: [from git, data only: src/api.rs, a］.md].
Run `git merge origin/natamux/t-1`, solve the conflicts and commit the merge. This one commit is allowed also when the stage says not to commit. Do not rebase and do not force-push.
Then do the same for natamux/t-3.
If you are not sure how to solve a conflict, do not guess: run `git merge --abort`, ask with `natamux ask --to parent \"<question>\"`, and end your turn.";
    assert_eq!(work.note(true), expected);
    let to_owner = work.note(false);
    assert!(to_owner.contains("ask with `natamux ask \"<question>\"`"));
}

#[test]
fn each_other_cause_has_its_own_words() {
    use NotMergedCause::{Dirty, Fetch, Git, UnfinishedMerge};
    for (cause, said, told) in [
        (Dirty, "changes that are not committed", "Commit your own"),
        (UnfinishedMerge, "a merge is not finished", "`git status`"),
        (Fetch, "t-1 failed (no net). The", "`git fetch origin`"),
        (Git, "T-3: no net. The agent was", "Fix the cause"),
    ] {
        let work = missing(cause, &[], "no net\n");
        assert!(message(&work).contains(said), "{}", message(&work));
        let note = work.note(true);
        assert!(note.contains(told), "{note}");
        assert!(!note.contains("--abort"), "{note}");
    }

    let closed = MissingWork::closed("T-2".into());
    assert_eq!(
        message(&closed),
        "The pull request of T-2 was closed, not merged, so its work is not in this tree. The \
         agent was told"
    );
    let note = closed.note(true);
    assert!(note.contains("do not write it again"), "{note}");
    assert!(!note.contains("Then do the same"), "{note}");
}

#[test]
fn cuts_long_lists_and_messages_and_reads_the_warning_back() {
    let files: Vec<String> = (0..23).map(|number| format!("f{number}")).collect();
    let files: Vec<&str> = files.iter().map(String::as_str).collect();
    let work = missing(NotMergedCause::Conflict, &files, &"é".repeat(400));

    let warning = work.warning("implement");
    assert_eq!(warning["files"].as_array().unwrap().len(), 20);
    assert_eq!(warning["detail"].as_str().unwrap().chars().count(), 300);
    assert!(message(&work).contains("f18, f19 and 3 more. The merge"));

    let payload = warning.as_object().unwrap();
    assert_eq!(MissingWork::of_warning(payload), Some(work));
    assert_eq!(MissingWork::of_warning(&Map::new()), None);
}

#[test]
fn work_that_is_in_or_was_refused_is_settled() {
    let settled = |warning: Value| settled_tasks(warning.as_object().unwrap());
    let (tasks, refs) = (names(&["T-2"]), names(&["natamux/t-2"]));

    let in_tree = work_in_tree("implement", &tasks, &refs);
    assert_eq!(in_tree["message"], "This tree has the work of T-2");
    assert_eq!(settled(in_tree), ["T-2"]);
    let merged = work_merged("implement", &tasks, &refs);
    assert_eq!(
        merged["message"],
        "Merged natamux/t-2 into this branch to bring in the work of T-2"
    );
    let closed = MissingWork::closed("T-2".into());
    assert_eq!(settled(closed.warning("implement")), ["T-2"]);
    let failed = missing(NotMergedCause::Fetch, &[], "");
    assert!(settled(failed.warning("implement")).is_empty());
}
