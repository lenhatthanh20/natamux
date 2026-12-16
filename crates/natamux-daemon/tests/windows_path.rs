//! Regression (T-0467): on Windows the daemon's PATH variable is named `Path`. The task shell got a
//! second `PATH` with only the Natamux bin folder, so it found either no agent CLI or no `natamux`.

#![cfg(windows)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use natamux_daemon::config::shell_env;
use natamux_pty::{Env, PtyEvents, Signal, SpawnOptions, spawn_shell};

const WAIT: Duration = Duration::from_secs(20);

#[test]
fn a_task_shell_finds_tools_on_the_windows_path_and_the_natamux_bin_folder() {
    let root = std::env::temp_dir().join(format!("natamux-windows-path-{}", std::process::id()));
    let (bin, tools) = (root.join("bin"), root.join("tools"));
    let programs = [(&bin, "natamux"), (&tools, "fake-agent")];
    for (dir, name) in programs {
        std::fs::create_dir_all(dir).unwrap();
        let script = format!("@echo found-{name}\r\n");
        std::fs::write(dir.join(format!("{name}.cmd")), script).unwrap();
    }
    let mut env = Env::new();
    for name in ["SystemRoot", "TEMP", "TMP", "USERPROFILE", "COMSPEC"] {
        if let Ok(value) = std::env::var(name) {
            env.insert(name.into(), value);
        }
    }
    let system32 = format!("{}\\System32", std::env::var("SystemRoot").unwrap());
    let path = format!("{system32};{}", tools.display());
    env.insert("Path".into(), path);
    env.insert("NATAMUX_BIN_DIR".into(), bin.display().to_string());

    let options = SpawnOptions {
        cols: 120,
        rows: 24,
        cwd: root.clone(),
        env: shell_env(&env, "http://127.0.0.1:4317"),
        isolation: None,
    };
    let mut pty = spawn_shell(options).unwrap();
    let output = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&output);
    pty.start(PtyEvents {
        on_data: Box::new(move |data| sink.lock().unwrap().extend(data)),
        on_exit: Box::new(|_| {}),
    });
    // Both in one shell: before the fix only one of the two PATH values was seen.
    pty.write(b"fake-agent; natamux\r");

    let start = Instant::now();
    let text = loop {
        let text = String::from_utf8_lossy(&output.lock().unwrap()).into_owned();
        let both = text.contains("found-fake-agent") && text.contains("found-natamux");
        if both || start.elapsed() > WAIT {
            break text;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    pty.kill(Signal::Kill);
    let _ = std::fs::remove_dir_all(&root);
    assert!(text.contains("found-fake-agent"), "{text:?}");
    assert!(text.contains("found-natamux"), "{text:?}");
}
