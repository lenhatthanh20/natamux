//! T-0438 B-E1: the file lists of a large repository are read as a stream, so a list over the
//! 10 MB cap of one git output comes back whole, and a cut stream is an error.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use natamux_git::exec::{MAX_OUTPUT_BYTES, git_stream_records, read_records};
use natamux_git::tracked::{list_files, staged_blobs};

const FILES: usize = 50_000;

fn git(cwd: &Path, args: &[&str], input: Option<&[u8]>) -> String {
    let mut child = Command::new("git")
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(input.unwrap_or_default()).unwrap();
    drop(stdin);
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "git {args:?}");
    String::from_utf8(out.stdout).unwrap()
}

/// A repository whose index holds `FILES` entries with long names, and no file on disk: the
/// `ls-files -s -z` output is about 13 MB.
fn big_index(label: &str) -> PathBuf {
    let name = format!("natamux-lists-{label}-{}", std::process::id());
    let dir = std::env::temp_dir().join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    git(&dir, &["init", "-q"], None);
    let oid = git(&dir, &["hash-object", "-w", "--stdin"], Some(b"x"));
    let oid = oid.trim();
    let long = "d".repeat(200);
    let mut lines = String::new();
    for n in 0..FILES {
        lines.push_str(&format!("100644 {oid}\t{long}/f{n:06}.rs\n"));
    }
    git(
        &dir,
        &["update-index", "--index-info"],
        Some(lines.as_bytes()),
    );
    dir
}

#[test]
fn a_file_list_over_ten_mb_is_read_in_full() {
    let dir = big_index("full");
    let mut bytes = 0;
    git_stream_records(&dir, &["ls-files", "-s", "-z"], &mut |record: &[u8]| {
        bytes += record.len() + 1;
    })
    .unwrap();
    assert!(bytes > MAX_OUTPUT_BYTES, "{bytes} bytes");

    let (blobs, truncated) = staged_blobs(&dir, 200_000).unwrap();
    assert_eq!(blobs.len(), FILES);
    assert!(!truncated);
    assert!(
        blobs[FILES - 1]
            .0
            .ends_with(&format!("f{:06}.rs", FILES - 1))
    );
    let (blobs, truncated) = staged_blobs(&dir, 10).unwrap();
    assert_eq!(blobs.len(), 10);
    assert!(truncated);

    let (names, truncated) = list_files(&dir, 200_000).unwrap();
    assert_eq!(names.len(), FILES);
    assert!(!truncated);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_cut_stream_is_an_error_not_a_short_list() {
    let mut seen: Vec<Vec<u8>> = Vec::new();
    let mut keep = |record: &[u8]| seen.push(record.to_vec());
    read_records(&b"a\0\0b\0"[..], &mut keep).unwrap();
    assert_eq!(seen, [b"a".to_vec(), b"b".to_vec()]);

    let mut count = 0;
    let cut = read_records(&b"a\0b"[..], &mut |_: &[u8]| count += 1);
    assert!(cut.is_err());
    assert_eq!(count, 1);
}

#[test]
fn a_failed_git_is_an_error() {
    let name = format!("natamux-lists-none-{}", std::process::id());
    let dir = std::env::temp_dir().join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let mut count = 0;
    let failed = git_stream_records(&dir, &["ls-files", "-z"], &mut |_: &[u8]| count += 1);
    // The temp folder may sit inside a repository on some machines; only outside one it fails.
    if git_outside_repo(&dir) {
        let error = failed.unwrap_err();
        assert!(error.0.starts_with("git ls-files failed:"), "{error}");
        assert_eq!(count, 0);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

fn git_outside_repo(dir: &Path) -> bool {
    !Command::new("git")
        .args(["rev-parse", "--git-dir"])
        .current_dir(dir)
        .stderr(Stdio::null())
        .stdout(Stdio::null())
        .status()
        .unwrap()
        .success()
}
