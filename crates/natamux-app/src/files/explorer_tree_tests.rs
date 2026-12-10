use super::*;

fn entry(name: &str, kind: EntryKind) -> TreeEntry {
    TreeEntry {
        name: name.to_string(),
        kind,
    }
}

fn folders() -> HashMap<String, Vec<TreeEntry>> {
    HashMap::from([
        (
            String::new(),
            vec![
                entry("src", EntryKind::Folder),
                entry("docs", EntryKind::Folder),
                entry("README.md", EntryKind::File),
            ],
        ),
        (
            "src".to_string(),
            vec![
                entry("lib", EntryKind::Folder),
                entry("a.ts", EntryKind::File),
            ],
        ),
        ("src/lib".to_string(), vec![entry("b.ts", EntryKind::File)]),
    ])
}

fn open(paths: &[&str]) -> BTreeSet<String> {
    paths.iter().map(|p| p.to_string()).collect()
}

fn change(path: &str, status: ChangeStatus) -> ChangeEntry {
    ChangeEntry {
        path: path.to_string(),
        status,
        original_path: None,
        added: None,
        removed: None,
    }
}

fn row<'a>(rows: &'a [ExplorerRow], key: &str) -> &'a ExplorerRow {
    rows.iter().find(|r| r.key == key).expect("row")
}

#[test]
fn shows_the_root_and_the_children_of_the_open_folders_that_are_loaded() {
    let rows = explorer_rows(&folders(), &open(&["src", "docs"]));
    let got: Vec<(&str, usize, bool)> = rows
        .iter()
        .map(|r| (r.key.as_str(), r.level, r.expanded))
        .collect();
    assert_eq!(
        got,
        vec![
            ("src", 1, true),
            ("src/lib", 2, false),
            ("src/a.ts", 2, false),
            // Open, but not read yet: no children.
            ("docs", 1, true),
            ("README.md", 1, false),
        ]
    );
}

#[test]
fn gives_each_row_its_parent_and_place_for_the_tree_keys_and_screen_readers() {
    let rows = explorer_rows(&folders(), &open(&["src", "src/lib"]));
    let b = row(&rows, "src/lib/b.ts");
    assert_eq!(b.name, "b.ts");
    assert_eq!(b.kind, EntryKind::File);
    assert_eq!(b.parent.as_deref(), Some("src/lib"));
    assert_eq!((b.level, b.pos_in_set, b.set_size), (3, 1, 1));
    assert!(!b.expandable);
    let readme = row(&rows, "README.md");
    assert_eq!(readme.parent, None);
    assert_eq!((readme.pos_in_set, readme.set_size), (3, 3));
    assert!(row(&rows, "src").expandable);
}

#[test]
fn is_empty_until_the_root_is_read() {
    assert!(explorer_rows(&HashMap::new(), &BTreeSet::new()).is_empty());
}

#[test]
fn marks_changed_files_with_their_status_and_every_folder_above_them() {
    let marks = change_marks(&[
        change("src/lib/b.ts", ChangeStatus::Modified),
        change("new.ts", ChangeStatus::Untracked),
    ]);
    assert_eq!(
        marks.files.get("src/lib/b.ts"),
        Some(&ChangeStatus::Modified)
    );
    assert_eq!(marks.files.get("new.ts"), Some(&ChangeStatus::Untracked));
    let mut folders: Vec<&str> = marks.folders.iter().map(String::as_str).collect();
    folders.sort();
    assert_eq!(folders, vec!["src", "src/lib"]);
}

#[test]
fn is_the_path_and_a_space_a_folder_with_a_slash() {
    assert_eq!(
        drop_text("packages/web/a.ts", EntryKind::File),
        "packages/web/a.ts "
    );
    assert_eq!(
        drop_text("packages/web", EntryKind::Folder),
        "packages/web/ "
    );
    assert_eq!(
        drop_text(".github/@types/a+b-c_d.ts", EntryKind::File),
        ".github/@types/a+b-c_d.ts "
    );
}

#[test]
fn quotes_a_path_that_a_shell_would_split_or_expand() {
    assert_eq!(
        drop_text("my docs/a.md", EntryKind::File),
        "'my docs/a.md' "
    );
    assert_eq!(drop_text("it$s.md", EntryKind::File), "'it$s.md' ");
    assert_eq!(drop_text("it's.md", EntryKind::File), "'it'\\''s.md' ");
}

#[test]
fn removes_control_characters_from_a_dropped_path() {
    assert_eq!(
        drop_text_for("a\rb\x03c\nd\x7fe", EntryKind::File, false),
        "abcde "
    );
    assert_eq!(
        drop_text_for("my\n dir", EntryKind::Folder, false),
        "'my dir/' "
    );
}

#[test]
fn quotes_a_dropped_path_for_powershell_on_windows() {
    assert_eq!(
        drop_text_for("it's a.md", EntryKind::File, true),
        "'it''s a.md' "
    );
}

#[test]
fn names_the_task_in_the_type_in_lower_case_so_a_drop_target_can_check_it_before_the_drop() {
    let drag = DraggedPath {
        task_id: "T-0118".to_string(),
        path: "a.ts".to_string(),
        kind: EntryKind::File,
    };
    assert!(drag.accepts("T-0118"));
    assert!(drag.accepts("t-0118"));
    assert!(!drag.accepts("T-0119"));
}

#[test]
fn reads_the_root_first_and_a_folder_only_when_it_opens() {
    assert_eq!(shown_folders(&open(&[])), vec![""]);
    assert_eq!(shown_folders(&open(&["src"])), vec!["", "src"]);
    // An open folder inside a closed one waits.
    assert_eq!(shown_folders(&open(&["src/lib"])), vec![""]);
    assert_eq!(
        shown_folders(&open(&["src", "src/lib"])),
        vec!["", "src", "src/lib"]
    );
}

#[test]
fn opens_the_folders_around_the_open_file() {
    assert_eq!(folders_above("src/lib/b.ts"), vec!["src", "src/lib"]);
    assert!(folders_above("README.md").is_empty());
}

#[test]
fn moves_and_opens_with_the_keys_of_a_tree() {
    let rows = explorer_rows(&folders(), &open(&["src"]));
    // Right on a closed folder opens it; on an open one it goes to the first child.
    assert!(row(&rows, "src").expandable && row(&rows, "src").expanded);
    assert_eq!(first_child_key(&rows, "src").as_deref(), Some("src/lib"));
    // A file has no child.
    assert_eq!(first_child_key(&rows, "README.md"), None);
    // Left goes to the parent; a root row has none.
    assert_eq!(parent_key(&rows, "src/lib").as_deref(), Some("src"));
    assert_eq!(parent_key(&rows, "src"), None);
    assert_eq!(parent_key(&rows, "missing"), None);
}

/// The full path, as the platform joins `parts` onto `folder`.
fn joined(folder: &str, parts: &[&str]) -> Option<String> {
    let path = parts
        .iter()
        .fold(std::path::PathBuf::from(folder), |path, part| {
            path.join(part)
        });
    Some(path.to_string_lossy().into_owned())
}

#[test]
fn a_file_row_copies_its_full_and_its_worktree_path() {
    assert_eq!(
        copy_paths(Some("/work/t-1"), "src/lib/b.ts"),
        (
            joined("/work/t-1", &["src", "lib", "b.ts"]),
            "src/lib/b.ts".to_string()
        )
    );
}

#[test]
fn a_folder_row_copies_without_a_trailing_slash() {
    assert_eq!(
        copy_paths(Some("/work/t-1"), "src/lib/"),
        (joined("/work/t-1", &["src", "lib"]), "src/lib".to_string())
    );
    assert_eq!(
        copy_paths(Some("/work/t-1/"), ""),
        (Some("/work/t-1".to_string()), String::new()),
        "the worktree root is the folder itself"
    );
}

#[test]
fn a_task_folder_with_a_trailing_slash_gives_no_double_slash() {
    let full = copy_paths(Some("/ws/"), "a.ts").0.unwrap_or_default();
    assert!(full.starts_with("/ws") && full.ends_with("a.ts"), "{full}");
    assert!(!full.contains("//"), "{full}");
    #[cfg(unix)]
    assert_eq!(full, "/ws/a.ts");
}

#[test]
fn no_task_folder_gives_no_full_path() {
    assert_eq!(copy_paths(None, "a.ts"), (None, "a.ts".to_string()));
    assert_eq!(copy_paths(Some(""), "a.ts"), (None, "a.ts".to_string()));
}

#[test]
fn a_root_row_comes_first_and_puts_every_other_row_one_level_down() {
    let rows = rooted_rows(&folders(), &open(&["src"]), "T-0433", true);
    let got: Vec<(&str, &str, usize, Option<&str>)> = rows
        .iter()
        .map(|r| {
            (
                r.key.as_str(),
                r.name.as_str(),
                r.level,
                r.parent.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        got,
        vec![
            ("", "T-0433", 1, None),
            ("src", "src", 2, Some("")),
            ("src/lib", "lib", 3, Some("src")),
            ("src/a.ts", "a.ts", 3, Some("src")),
            ("docs", "docs", 2, Some("")),
            ("README.md", "README.md", 2, Some("")),
        ]
    );
    let root = &rows[0];
    assert!(root.expandable && root.expanded && root.kind == EntryKind::Folder);
}

#[test]
fn a_folded_root_shows_only_its_row_and_an_unread_root_shows_nothing() {
    let rows = rooted_rows(&folders(), &open(&["src"]), "T-0433", false);
    assert_eq!(rows.len(), 1);
    assert!(!rows[0].expanded);
    assert!(rooted_rows(&HashMap::new(), &BTreeSet::new(), "T-0433", true).is_empty());
}

#[test]
fn left_from_a_top_row_goes_to_the_root_and_right_from_the_root_to_its_first_child() {
    let rows = rooted_rows(&folders(), &BTreeSet::new(), "T-0433", true);
    assert_eq!(parent_key(&rows, "README.md").as_deref(), Some(""));
    assert_eq!(first_child_key(&rows, "").as_deref(), Some("src"));
    assert_eq!(parent_key(&rows, ""), None);
}

#[test]
fn names_the_root_after_the_task_folder_else_the_task_id() {
    assert_eq!(root_label(Some("/w/natamux/T-0433"), "T-1"), "T-0433");
    assert_eq!(root_label(Some("/w/natamux/T-0433/"), "T-1"), "T-0433");
    assert_eq!(root_label(Some(r"C:\w\T-0433"), "T-1"), "T-0433");
    assert_eq!(root_label(Some(""), "T-1"), "T-1");
    assert_eq!(root_label(Some("/"), "T-1"), "T-1");
    assert_eq!(root_label(None, "T-1"), "T-1");
}
