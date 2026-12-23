use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use natamux_proto::tasks::attachments::MAX_ATTACHMENT_SIZE;

use super::{drag_bytes, keep_path};

const NAME: &str = "Screenshot 2026-01-02 at 10.00.00.png";

fn root(name: &str) -> PathBuf {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("natamux-drag-{name}-{unique}"))
}

/// A file laid out as macOS lays out a dragged screenshot thumbnail.
fn thumbnail(root: &Path, drag: &str) -> PathBuf {
    let folder = root.join("TemporaryItems").join(drag);
    fs::create_dir_all(&folder).unwrap();
    let file = folder.join(NAME);
    fs::write(&file, drag).unwrap();
    file
}

#[test]
fn a_dragged_screenshot_is_still_there_after_macos_deletes_it() {
    let root = root("kept");
    let drops = root.join("T-1.drops");
    let first = thumbnail(&root, "NSIRD_screencaptureui_one");
    let second = thumbnail(&root, "NSIRD_screencaptureui_two");
    let copies = [keep_path(&first, &drops), keep_path(&second, &drops)];
    assert_eq!(
        drag_bytes(&first).as_deref(),
        Some(&b"NSIRD_screencaptureui_one"[..])
    );
    fs::remove_file(&first).unwrap();
    fs::remove_file(&second).unwrap();
    // The same name twice: each keeps its own bytes.
    assert_eq!(
        copies[0],
        drops.join("NSIRD_screencaptureui_one").join(NAME)
    );
    assert_eq!(fs::read(&copies[0]).unwrap(), b"NSIRD_screencaptureui_one");
    assert_eq!(fs::read(&copies[1]).unwrap(), b"NSIRD_screencaptureui_two");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn another_file_keeps_its_path_and_is_not_read() {
    let root = root("other");
    let drops = root.join("T-1.drops");
    let folders = ["Desktop", "TemporaryItems", "NSIRD_screencaptureui_one"];
    for folder in folders {
        let folder = root.join(folder);
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join(NAME);
        fs::write(&file, "x").unwrap();
        assert_eq!(keep_path(&file, &drops), file);
        assert_eq!(drag_bytes(&file), None);
    }
    assert!(!drops.exists());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_file_over_the_limit_and_a_gone_file_keep_their_paths() {
    let root = root("over");
    let drops = root.join("T-1.drops");
    let large = thumbnail(&root, "NSIRD_screencaptureui_large");
    File::create(&large)
        .unwrap()
        .set_len(MAX_ATTACHMENT_SIZE + 1)
        .unwrap();
    assert_eq!(keep_path(&large, &drops), large);
    assert_eq!(drag_bytes(&large), None);
    let gone = large.with_file_name("gone.png");
    assert_eq!(keep_path(&gone, &drops), gone);
    assert!(!drops.exists());
    fs::remove_dir_all(root).unwrap();
}
