#![cfg(unix)]

use std::process::Command;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use super::{CapturedBytes, capture_bytes, capture_tree, text_of};
use crate::test_support::TempDir;

fn sh(script: &str) -> Command {
    let mut command = Command::new("sh");
    command.args(["-c", script]);
    command
}

fn emit(out: usize, err: usize) -> String {
    format!("head -c {out} /dev/zero; head -c {err} /dev/zero >&2")
}

#[test]
fn limit_counts_each_stream_alone() {
    let ran = capture_bytes(sh(&emit(600, 600)), Duration::from_secs(30), 1000);
    assert!(!ran.overflow);
    assert_eq!(ran.stdout.len(), 600);
    assert_eq!(ran.stderr.len(), 600);
    let ran = capture_bytes(sh(&emit(1100, 0)), Duration::from_secs(30), 1000);
    assert!(ran.overflow);
}

#[test]
fn kills_a_child_that_closes_its_pipes_and_sleeps() {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let ran = capture_bytes(
            sh("exec >&- 2>&-; sleep 30"),
            Duration::from_millis(200),
            1000,
        );
        let _ = sender.send(ran);
    });
    let ran: CapturedBytes = receiver
        .recv_timeout(Duration::from_secs(10))
        .unwrap_or_else(|_| panic!("capture_bytes did not return after the timeout"));
    assert!(ran.timed_out);
}

#[test]
fn the_timeout_of_a_script_ends_the_programs_it_started() {
    let folder = TempDir::new("capture-tree");
    let mark = folder.path().join("mark");
    let script = format!("(sleep 1; echo late > '{}') & wait", mark.display());

    let ran = capture_tree(sh(&script), Duration::from_millis(200), 1000);

    assert!(ran.timed_out);
    thread::sleep(Duration::from_millis(1500));
    assert!(!mark.exists(), "the child of the script went on");
}

#[test]
fn text_of_reads_valid_bytes_as_they_are_and_replaces_broken_ones() {
    assert_eq!(text_of("héllo\n".as_bytes().to_vec()), "héllo\n");
    assert_eq!(text_of(vec![b'a', 0xff, b'b']), "a\u{fffd}b");
}

#[test]
fn gives_the_output_of_a_child_whole() {
    let ran = capture_bytes(
        sh("printf abc; printf xyz >&2"),
        Duration::from_secs(30),
        1000,
    );
    assert_eq!((ran.stdout, ran.stderr.as_str()), (b"abc".to_vec(), "xyz"));
}
