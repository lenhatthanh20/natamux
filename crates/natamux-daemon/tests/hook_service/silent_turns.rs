//! Codex runs no hook for a turn that fails: its session file tells after a few silent minutes.

use std::time::Duration;

use natamux_daemon::agents::failure_cause::{ResetOf, reset_in};
use natamux_daemon::agents::silent_turns::watch;
use natamux_daemon::agents::usage_service::{UsageOptions, UsageService};
use natamux_daemon::shared::scheduler::Scheduler;

use super::*;

const MINUTE: u64 = 60_000;

struct Silent {
    fx: Fx,
    service: Arc<HookService>,
    scheduler: Arc<Scheduler>,
    file: PathBuf,
    task: String,
}

/// A task whose Codex got a prompt in terminal 1.
fn silent() -> Silent {
    let fx = Fx::new();
    let home = fx.dir.0.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let service = Arc::new(fx.service());
    let usage = Arc::new(UsageService::new(UsageOptions {
        data_dir: fx.dir.0.clone(),
        bus: None,
        home: home.clone(),
        read_delay: Duration::ZERO,
    }));
    let limits = Arc::clone(&usage);
    let reset_of: ResetOf = Arc::new(move |agent: &str| reset_in(&limits.limits(), agent));
    service.read_resets(reset_of);
    let scheduler = Scheduler::manual();
    watch(&scheduler, MINUTE, &service, &usage);
    let task = fx.make("Fix it").id;
    fx.workspace(&task, Some("/work/T-0001"));
    let silent = Silent {
        fx,
        service,
        scheduler,
        file: home.join("rollout.jsonl"),
        task,
    };
    silent.send("UserPromptSubmit");
    silent
}

impl Silent {
    fn send(&self, name: &str) {
        let raw = hook(name, json!({ "transcript_path": self.file }));
        self.service
            .handle("codex", &raw, Some(&self.task), Some("1"))
            .unwrap();
    }

    /// The end of a turn that hit the limit of its plan, as Codex 0.177.4 writes it.
    fn write_failure(&self) {
        let at = 32_503_680_000_u64;
        let window = json!({ "used_percent": 100.0, "window_minutes": 300, "resets_at": at });
        let count = json!({ "type": "token_count", "rate_limits": { "primary": window } });
        let other = json!({ "type": "token_count", "rate_limits": { "primary": null } });
        let error = json!({ "message": "You hit it.", "codex_error_info": "usage_limit_exceeded" });
        let end = json!({ "type": "task_complete", "turn_id": "turn-1", "error": error });
        let mut text = String::new();
        for payload in [count, other, end] {
            let line = json!({ "type": "event_msg", "payload": payload });
            text.push_str(&format!("{line}\n"));
        }
        std::fs::write(&self.file, text).unwrap();
    }

    fn state(&self) -> TaskState {
        self.fx.state(&self.task)
    }
}

/// Regression: a Codex stage at its usage limit stayed running, with no reason.
#[test]
fn a_silent_turn_that_hit_the_limit_fails_with_the_reset_time() {
    let s = silent();
    s.send("PostToolUse");
    s.write_failure();

    s.scheduler.advance(2 * MINUTE);
    assert_eq!(s.state(), TaskState::Running);
    s.scheduler.advance(MINUTE);

    assert_eq!(s.state(), TaskState::Failed);
    let payload = s.fx.last_payload(&s.task);
    let reason = "plan limit, resets 3000-01-01 00:00 UTC";
    assert_eq!(payload["reason"], reason);
    assert_eq!(payload["resetsAt"], "3000-01-01T00:00:00.000Z");
    assert_eq!(payload["stage"], json!(s.fx.task(&s.task).stage));

    // It is told once, and the next prompt runs the stage again.
    let events = s.fx.event_count(&s.task);
    s.scheduler.advance(10 * MINUTE);
    assert_eq!(s.fx.event_count(&s.task), events);
    s.send("UserPromptSubmit");
    assert_eq!(s.state(), TaskState::Running);
}

#[test]
fn a_hook_starts_the_silent_time_again() {
    let s = silent();
    s.write_failure();
    s.scheduler.advance(2 * MINUTE);
    s.send("PreToolUse");
    s.scheduler.advance(2 * MINUTE);
    assert_eq!(s.state(), TaskState::Running);
    s.scheduler.advance(MINUTE);
    assert_eq!(s.state(), TaskState::Failed);
}

#[test]
fn a_silent_turn_with_no_failure_in_its_file_runs_on() {
    let s = silent();
    // No file, then one of an unknown shape.
    s.scheduler.advance(5 * MINUTE);
    std::fs::write(&s.file, "{}\n").unwrap();
    s.send("PreToolUse");
    s.scheduler.advance(5 * MINUTE);
    assert_eq!(s.state(), TaskState::Running);
}

#[test]
fn a_turn_that_ended_waits_or_lost_its_shell_is_not_failed() {
    let ended = silent();
    ended.write_failure();
    ended.send("Stop");
    ended.scheduler.advance(5 * MINUTE);
    assert_eq!(ended.state(), TaskState::Idle);

    let waits = silent();
    waits.write_failure();
    waits.send("PermissionRequest");
    waits.scheduler.advance(5 * MINUTE);
    assert_eq!(waits.state(), TaskState::NeedsInput);

    let closed = silent();
    closed.write_failure();
    closed.service.shell_ended(&closed.task, "1");
    closed.scheduler.advance(5 * MINUTE);
    assert_eq!(closed.state(), TaskState::Running);
}
