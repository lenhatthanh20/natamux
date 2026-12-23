use natamux_git::test_support::TempDir;

use super::*;

fn run(name: &str, script: &str, limit: Duration) -> Ran {
    let folder = TempDir::new("cleanup");
    assert!(cleanup_command(folder.path(), "T-0012").is_none());
    std::fs::write(folder.path().join(name), script).unwrap();
    let command = cleanup_command(folder.path(), "T-0012").unwrap();
    run_script(command, folder.path(), None, limit)
}

#[cfg(unix)]
#[test]
fn gives_the_script_the_id_and_the_ports_of_the_task_but_no_daemon_token() {
    let script = "echo \"$NATAMUX_TASK_ID $PORT $NATAMUX_PORT [$NATAMUX_TOKEN]\"\n";
    let ran = run(CLEANUP_SCRIPT, script, LIMIT);
    assert_eq!(ran.output, "T-0012 20120 20120 []");
    assert_eq!(ran.failure, None);
}

#[cfg(unix)]
#[test]
fn tells_the_exit_code_or_the_time_limit_of_a_script_that_failed() {
    let failed = run(CLEANUP_SCRIPT, "echo no docker >&2; exit 7\n", LIMIT);
    assert_eq!(failed.failure.as_deref(), Some("failed with exit code 7"));
    assert_eq!(failed.output, "no docker");

    let limit = Duration::from_secs(1);
    let slow = run(CLEANUP_SCRIPT, "echo waiting; sleep 30\n", limit);
    assert_eq!(slow.failure.as_deref(), Some("was stopped after 1 s"));
    assert_eq!(slow.output, "waiting");
}

// A link could point somewhere else between the trust check and the run.
#[cfg(unix)]
#[test]
fn never_runs_a_script_that_is_a_link() {
    let folder = TempDir::new("cleanup");
    let target = folder.path().join("real-cleanup");
    std::fs::write(&target, "echo hi\n").unwrap();
    std::os::unix::fs::symlink(&target, folder.path().join(CLEANUP_SCRIPT)).unwrap();
    assert!(cleanup_command(folder.path(), "T-1").is_none());
}

#[cfg(windows)]
#[test]
fn runs_the_power_shell_script_on_windows() {
    let ids = "Write-Output \"$env:NATAMUX_TASK_ID $env:PORT\"";
    let done = run(CLEANUP_SCRIPT_WINDOWS, ids, LIMIT);
    assert_eq!(done.output, "T-0012 20120");
    assert_eq!(done.failure, None);
    let failed = run(CLEANUP_SCRIPT_WINDOWS, "exit 7", LIMIT);
    assert_eq!(failed.failure.as_deref(), Some("failed with exit code 7"));
    let thrown = run(CLEANUP_SCRIPT_WINDOWS, "throw 'no docker'", LIMIT);
    assert_eq!(thrown.failure.as_deref(), Some("failed with exit code 1"));
}

#[test]
fn a_refusal_shows_only_the_last_lines() {
    assert_eq!(last_lines("a\nb\nc", 2), "b\nc");
    assert_eq!(last_lines("a", 2), "a");
    assert_eq!(with_output("Failed.", ""), "Failed.");
    assert_eq!(with_output("Failed.", "a"), "Failed.\na");
}
