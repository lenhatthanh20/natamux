//! The open file limit a shell sees. A test binary of its own: it changes the limit of the
//! process.

#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use natamux_pty::{Env, PtyEvents, SpawnOptions, raise_fd_limit, spawn_shell};

// rlim_t is u32 on some targets and u64 on others.
#[allow(clippy::unnecessary_cast)]
fn soft_limit() -> u64 {
    let mut limit = nix::libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: getrlimit writes one rlimit into `limit`, which lives for the call.
    assert_eq!(
        unsafe { nix::libc::getrlimit(nix::libc::RLIMIT_NOFILE, &mut limit) },
        0
    );
    limit.rlim_cur as u64
}

// Regression (T-0438 review): a shell inherited the raised limit (256 to 10,240 on macOS).
#[test]
fn a_shell_sees_the_limit_from_before_the_raise() {
    let before = soft_limit();
    raise_fd_limit().unwrap();
    let home = std::env::temp_dir().join(format!("natamux-pty-limit-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let mut env = Env::new();
    env.insert("PATH".into(), "/usr/bin:/bin".into());
    env.insert("SHELL".into(), "/bin/sh".into());
    env.insert("HOME".into(), home.display().to_string());
    let mut pty = spawn_shell(SpawnOptions {
        cols: 80,
        rows: 24,
        cwd: home.clone(),
        env,
        isolation: None,
    })
    .unwrap();
    let out = Arc::new(Mutex::new(String::new()));
    let sink = Arc::clone(&out);
    pty.start(PtyEvents {
        on_data: Box::new(move |data| {
            let text = String::from_utf8_lossy(&data).into_owned();
            sink.lock().unwrap().push_str(&text);
        }),
        on_exit: Box::new(|_| {}),
    });
    pty.write(b"echo LIMIT=$(ulimit -Sn)=END\n");
    let want = format!("LIMIT={before}=END");
    let deadline = Instant::now() + Duration::from_secs(10);
    // The typed line is echoed with `$(`, so only the answer has the number.
    while !out.lock().unwrap().contains(&want) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    let seen = out.lock().unwrap().clone();
    pty.kill(natamux_pty::Signal::Kill);
    let _ = std::fs::remove_dir_all(&home);
    assert!(seen.contains(&want), "{seen}");
}
