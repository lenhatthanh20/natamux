//! The open files of a shell. A test binary of its own, so no other test opens files while this
//! one counts them.

#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use natamux_pty::{Env, PtyEvents, Signal, SpawnOptions, raise_fd_limit, spawn_shell};

fn open_fds() -> usize {
    std::fs::read_dir("/dev/fd").unwrap().count()
}

// Regression (T-0438 B-T4): a shell held three fds of its pty (reader, writer, resize), so 300
// shells passed the default limit of open files.
#[test]
fn a_shell_holds_one_fd_for_reading_writing_and_resizing() {
    let home = std::env::temp_dir().join(format!("natamux-pty-fds-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let mut env = Env::new();
    env.insert("PATH".into(), "/usr/bin:/bin".into());
    env.insert("SHELL".into(), "/bin/sh".into());
    env.insert("HOME".into(), home.display().to_string());
    let before = open_fds();
    let mut pty = spawn_shell(SpawnOptions {
        cols: 80,
        rows: 24,
        cwd: home.clone(),
        env,
        isolation: None,
    })
    .unwrap();
    pty.start(PtyEvents {
        on_data: Box::new(|_| {}),
        on_exit: Box::new(|_| {}),
    });
    pty.write(b"echo hi\n");
    pty.resize(100, 30);
    let after = open_fds();
    pty.kill(Signal::Kill);
    let _ = std::fs::remove_dir_all(&home);
    assert_eq!(after, before + 1);
}

#[test]
fn the_raised_fd_limit_holds_and_a_second_call_keeps_it() {
    let first = raise_fd_limit().unwrap();
    assert!(first >= 256, "{first}");
    assert_eq!(raise_fd_limit(), Some(first));
}
