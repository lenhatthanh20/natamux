use super::*;
use natamux_git::test_support::{TempDir, run_git, test_repo};

#[test]
fn accepts_any_plain_file_name() {
    for name in [
        "spec.md",
        "test-spec.md",
        "a.b.md",
        "A_1.md",
        "report.html",
        "notes.txt",
        "shot.png",
        "Makefile",
    ] {
        assert!(check_file_name(name).is_ok(), "{name}");
    }
    for name in [
        ".md",
        ".DS_Store",
        ".env",
        "a..md",
        "../x.md",
        "a/b.md",
        "a/b.txt",
        "a b.md",
        "my notes.txt",
        "spec.md\n",
        "spec.md.tmp",
        "review-comments.json",
        "viewed-files.json",
        "",
    ] {
        assert!(check_file_name(name).is_err(), "{name:?}");
    }
    assert_eq!(
        check_file_name("a b.txt").unwrap_err().0,
        "\"a b.txt\" is not a stage file name. Use letters, digits, \"-\", \"_\" and dots, like \
         spec.md"
    );
}

#[test]
fn lists_reads_and_writes_files_of_any_type() {
    let data = TempDir::new("data");
    let work = TempDir::new("work");
    let workspace = work.path().to_str().unwrap();
    let dir = work.path().join(".natamux-task");
    std::fs::create_dir_all(dir.join("attachments")).unwrap();
    for name in [
        "spec.md",
        "report.html",
        "notes.txt",
        ".DS_Store",
        "my notes.txt",
    ] {
        std::fs::write(dir.join(name), name).unwrap();
    }
    std::fs::write(dir.join("shot.png"), [0x89, b'P', b'N', b'G', 0, 0xff]).unwrap();
    let files = list_stage_files(data.path(), "T-1", Some(workspace));
    let names: Vec<&str> = files.iter().map(|file| file.name.as_str()).collect();
    assert_eq!(names, ["notes.txt", "report.html", "shot.png", "spec.md"]);
    assert_eq!(
        read_stage_file(data.path(), "T-1", Some(workspace), "report.html"),
        Ok(Some("report.html".to_string()))
    );
    assert_eq!(
        read_stage_file_bytes(data.path(), "T-1", Some(workspace), "shot.png"),
        Ok(Some(vec![0x89, b'P', b'N', b'G', 0, 0xff]))
    );
    assert_eq!(
        read_stage_file_bytes(data.path(), "T-1", Some(workspace), "gone.png"),
        Ok(None)
    );
    for bad in ["../x", ".DS_Store", "my notes.txt"] {
        assert!(read_stage_file(data.path(), "T-1", Some(workspace), bad).is_err());
        assert!(read_stage_file_bytes(data.path(), "T-1", Some(workspace), bad).is_err());
    }
    write_stage_file(data.path(), "T-1", Some(workspace), "notes.txt", "new").unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.join("notes.txt")).unwrap(),
        "new"
    );
    assert!(write_stage_file(data.path(), "T-1", Some(workspace), ".env", "x").is_err());
    assert!(write_stage_file(data.path(), "T-1", Some(workspace), "a/b.txt", "x").is_err());
}

#[test]
fn refuses_raw_bytes_over_20_mb() {
    let data = TempDir::new("data");
    let archive = archive_dir(data.path(), "T-1");
    std::fs::create_dir_all(&archive).unwrap();
    let file = std::fs::File::create(archive.join("big.png")).unwrap();
    file.set_len(MAX_STAGE_RAW_BYTES + 1).unwrap();
    assert_eq!(
        read_stage_file_bytes(data.path(), "T-1", None, "big.png")
            .unwrap_err()
            .0,
        "big.png is larger than 20 MB"
    );
}

#[test]
fn never_lists_or_writes_the_review_comments_store() {
    // Regression: the archive folder holds review-comments.json beside the stage file copies.
    let data = TempDir::new("data");
    let archive = archive_dir(data.path(), "T-1");
    std::fs::create_dir_all(&archive).unwrap();
    std::fs::write(archive.join("review-comments.json"), "{}").unwrap();
    std::fs::write(archive.join("spec.md"), "s").unwrap();
    let files = list_stage_files(data.path(), "T-1", None);
    let names: Vec<&str> = files.iter().map(|file| file.name.as_str()).collect();
    assert_eq!(names, ["spec.md"]);
    assert!(write_stage_file(data.path(), "T-1", None, "review-comments.json", "x").is_err());
    assert_eq!(
        std::fs::read_to_string(archive.join("review-comments.json")).unwrap(),
        "{}"
    );
}

#[test]
fn writes_reads_and_lists_the_files_of_the_worktree() {
    let data = TempDir::new("data");
    let work = TempDir::new("work");
    let workspace = work.path().to_str().unwrap();
    assert!(list_stage_files(data.path(), "T-1", Some(workspace)).is_empty());
    assert_eq!(
        read_stage_file(data.path(), "T-1", Some(workspace), "spec.md"),
        Ok(None)
    );
    write_stage_file(data.path(), "T-1", Some(workspace), "spec.md", "# Spec\n").unwrap();
    write_stage_file(data.path(), "T-1", Some(workspace), "plan.md", "p").unwrap();
    assert_eq!(
        read_stage_file(data.path(), "T-1", Some(workspace), "spec.md"),
        Ok(Some("# Spec\n".to_string()))
    );
    let files = list_stage_files(data.path(), "T-1", Some(workspace));
    let names: Vec<&str> = files.iter().map(|file| file.name.as_str()).collect();
    assert_eq!(names, ["plan.md", "spec.md"]);
    assert_eq!(files[1].size, 7);
    assert!(files[1].modified_at.ends_with('Z'));
    assert!(!work.path().join(".natamux-task/spec.md.tmp").exists());
}

#[test]
fn refuses_a_file_over_1_mb_and_a_bad_name() {
    let data = TempDir::new("data");
    let big = "x".repeat(MAX_STAGE_FILE_BYTES + 1);
    assert_eq!(
        write_stage_file(data.path(), "T-1", None, "a.md", &big)
            .unwrap_err()
            .0,
        "a.md is larger than 1 MB"
    );
    assert!(write_stage_file(data.path(), "T-1", None, "a b.txt", "x").is_err());
    assert!(read_stage_file(data.path(), "T-1", None, "../a.md").is_err());
}

#[test]
fn archives_and_restores_the_stage_files() {
    let data = TempDir::new("data");
    let work = TempDir::new("work");
    let workspace = work.path().to_str().unwrap();
    write_stage_file(data.path(), "T-1", Some(workspace), "spec.md", "s").unwrap();
    let stage = work.path().join(".natamux-task");
    std::fs::write(stage.join("report.html"), "<p>r</p>").unwrap();
    std::fs::write(stage.join("shot.png"), [0x89, 0]).unwrap();
    std::fs::write(stage.join(".hidden"), "no").unwrap();
    archive_stage_files(data.path(), "T-1", Some(workspace)).unwrap();
    assert_eq!(
        read_stage_file(data.path(), "T-1", None, "spec.md"),
        Ok(Some("s".to_string()))
    );
    let archive = archive_dir(data.path(), "T-1");
    assert!(archive.join("report.html").exists());
    assert!(archive.join("shot.png").exists());
    assert!(!archive.join(".hidden").exists());

    let fresh = TempDir::new("fresh");
    let fresh_workspace = fresh.path().to_str().unwrap();
    restore_stage_files(data.path(), "T-1", Some(fresh_workspace)).unwrap();
    assert_eq!(
        read_stage_file(data.path(), "T-1", Some(fresh_workspace), "spec.md"),
        Ok(Some("s".to_string()))
    );
    assert_eq!(
        read_stage_file_bytes(data.path(), "T-1", Some(fresh_workspace), "shot.png"),
        Ok(Some(vec![0x89, 0]))
    );
    assert!(fresh.path().join(".natamux-task/report.html").exists());
    // No workspace and no archive: nothing to do.
    assert!(archive_stage_files(data.path(), "T-1", None).is_ok());
    assert!(restore_stage_files(data.path(), "T-9", Some(fresh_workspace)).is_ok());
}

#[test]
fn names_what_the_archive_leaves_out_and_removes_only_the_rest() {
    let work = TempDir::new("work");
    let stage = work.path().join(".natamux-task");
    assert_eq!(not_archived(work.path()).unwrap(), Vec::<String>::new());
    for folder in ["attachments", "empty", "shots"] {
        std::fs::create_dir_all(stage.join(folder)).unwrap();
    }
    for file in [
        "spec.md",
        ".DS_Store",
        "attachments/login page.png",
        ".env",
        "shot 1.png",
        "\u{1ea3}nh.png",
        "shots/M1.png",
    ] {
        std::fs::write(stage.join(file), "x").unwrap();
    }
    let left = [".env", "shot 1.png", "shots/", "\u{1ea3}nh.png"];
    assert_eq!(not_archived(work.path()).unwrap(), left);

    remove_archived(work.path()).unwrap();

    assert!(!stage.join("spec.md").exists());
    assert!(!stage.join("attachments").exists());
    assert!(stage.join("shots/M1.png").exists());
    assert_eq!(not_archived(work.path()).unwrap(), left);
    // No attachments any more: nothing to do.
    remove_archived(work.path()).unwrap();
}

#[test]
fn adds_the_stage_folder_to_the_ignore_list_once() {
    let (_root, repo) = test_repo();
    exclude_stage_dir(&repo).unwrap();
    exclude_stage_dir(&repo).unwrap();
    let text = std::fs::read_to_string(repo.join(".git/info/exclude")).unwrap();
    assert_eq!(text.matches("/.natamux-task/\n").count(), 1);
    run_git(&repo, &["status"]);
    let dir = TempDir::new("nogit");
    assert!(exclude_stage_dir(dir.path()).is_err());
}

#[test]
fn starts_a_new_line_when_the_ignore_list_has_no_line_end() {
    let (_root, repo) = test_repo();
    std::fs::create_dir_all(repo.join(".git/info")).unwrap();
    std::fs::write(repo.join(".git/info/exclude"), "*.log").unwrap();
    exclude_stage_dir(&repo).unwrap();
    assert_eq!(
        std::fs::read_to_string(repo.join(".git/info/exclude")).unwrap(),
        "*.log\n/.natamux-task/\n"
    );
}

#[cfg(unix)]
mod links {
    use super::*;
    use std::os::unix::fs::symlink;

    fn outside_is_empty(outside: &TempDir) -> bool {
        std::fs::read_dir(outside.path()).unwrap().next().is_none()
    }

    #[test]
    fn write_stage_file_refuses_a_link_as_the_folder_the_file_or_a_dangling_one() {
        let data = TempDir::new("data");
        let outside = TempDir::new("outside");
        let folder_link = TempDir::new("work");
        symlink(outside.path(), folder_link.path().join(".natamux-task")).unwrap();
        let workspace = folder_link.path().to_str().unwrap();
        let error = write_stage_file(data.path(), "T-1", Some(workspace), "spec.md", "x");
        assert!(error.unwrap_err().0.contains(".natamux-task"));

        let file_link = TempDir::new("work");
        std::fs::create_dir(file_link.path().join(".natamux-task")).unwrap();
        std::fs::write(outside.path().join("secret"), "keep").unwrap();
        symlink(
            outside.path().join("secret"),
            file_link.path().join(".natamux-task/spec.md"),
        )
        .unwrap();
        let workspace = file_link.path().to_str().unwrap();
        assert!(write_stage_file(data.path(), "T-1", Some(workspace), "spec.md", "x").is_err());
        assert_eq!(
            std::fs::read_to_string(outside.path().join("secret")).unwrap(),
            "keep"
        );

        let dangling = TempDir::new("work");
        std::fs::create_dir(dangling.path().join(".natamux-task")).unwrap();
        symlink(
            outside.path().join("new"),
            dangling.path().join(".natamux-task/plan.md"),
        )
        .unwrap();
        let workspace = dangling.path().to_str().unwrap();
        assert!(write_stage_file(data.path(), "T-1", Some(workspace), "plan.md", "x").is_err());
        assert!(!outside.path().join("new").exists());
    }

    #[test]
    fn copy_and_restore_refuse_a_link_in_the_worktree() {
        let data = TempDir::new("data");
        let outside = TempDir::new("outside");
        let source = TempDir::new("source");
        let source_workspace = source.path().to_str().unwrap();
        write_stage_file(data.path(), "T-1", Some(source_workspace), "spec.md", "s").unwrap();
        archive_stage_files(data.path(), "T-1", Some(source_workspace)).unwrap();

        let work = TempDir::new("work");
        symlink(outside.path(), work.path().join(".natamux-task")).unwrap();
        let workspace = work.path().to_str().unwrap();
        assert!(restore_stage_files(data.path(), "T-1", Some(workspace)).is_err());

        // Copy out of a worktree whose archive folder is a link is not a risk (the archive is
        // ours), but a link as the target file in a worktree is.
        let target = TempDir::new("target");
        std::fs::create_dir(target.path().join(".natamux-task")).unwrap();
        symlink(
            outside.path().join("spec.md"),
            target.path().join(".natamux-task/spec.md"),
        )
        .unwrap();
        let from = archive_dir(data.path(), "T-1");
        let copied = copy_stage_files(&from, target.path(), Path::new(STAGE_DIR));
        assert!(copied.is_err());
        assert!(outside_is_empty(&outside));
    }
}

#[cfg(unix)]
#[test]
fn ignores_a_linked_stage_file_or_folder_and_refuses_a_file_over_1_mb() {
    use std::os::unix::fs::symlink;
    let data = TempDir::new("data");
    let work = TempDir::new("work");
    let workspace = work.path().to_str().unwrap();
    let secret = work.path().join("secret.txt");
    std::fs::write(&secret, "secret").unwrap();
    let dir = work.path().join(".natamux-task");
    std::fs::create_dir(&dir).unwrap();
    symlink(&secret, dir.join("spec.md")).unwrap();
    std::fs::write(dir.join("plan.md"), "p").unwrap();
    assert_eq!(
        read_stage_file(data.path(), "T-1", Some(workspace), "spec.md"),
        Ok(None)
    );
    let files = list_stage_files(data.path(), "T-1", Some(workspace));
    assert_eq!(files.len(), 1);
    archive_stage_files(data.path(), "T-1", Some(workspace)).unwrap();
    assert!(!archive_dir(data.path(), "T-1").join("spec.md").exists());
    assert!(archive_dir(data.path(), "T-1").join("plan.md").exists());

    std::fs::write(dir.join("big.md"), "x".repeat(MAX_STAGE_FILE_BYTES + 1)).unwrap();
    assert!(read_stage_file(data.path(), "T-1", Some(workspace), "big.md").is_err());

    let other = TempDir::new("other");
    let other_workspace = other.path().to_str().unwrap();
    symlink(&dir, other.path().join(".natamux-task")).unwrap();
    assert_eq!(
        read_stage_file(data.path(), "T-1", Some(other_workspace), "plan.md"),
        Ok(None)
    );
    assert!(list_stage_files(data.path(), "T-1", Some(other_workspace)).is_empty());
}
