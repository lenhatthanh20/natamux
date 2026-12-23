use std::sync::mpsc::channel;
use std::time::Duration;

use natamux_pty::{Pty, PtyEvents, Signal, SpawnOptions};

use super::*;
use crate::terminals::session_lifecycle::random_id;
use crate::terminals::types::TerminalClient;

struct StillPty;

impl Pty for StillPty {
    fn start(&mut self, _events: PtyEvents) {}
    fn write(&mut self, _data: &[u8]) {}
    fn resize(&mut self, _cols: u16, _rows: u16) {}
    fn pause(&mut self) {}
    fn resume(&mut self) {}
    fn kill(&mut self, _signal: Signal) {}
}

struct Nobody;

impl TerminalClient for Nobody {
    fn send(&self, _frame: Frame) {}
}

fn spawn(_: SpawnOptions) -> std::io::Result<Box<dyn Pty>> {
    Ok(Box::new(StillPty))
}

fn service() -> TerminalService {
    service_in(None)
}

fn service_in(screens_in: Option<std::path::PathBuf>) -> TerminalService {
    TerminalService::new(TerminalOptions {
        spawn: Arc::new(spawn),
        workspace_of: Arc::new(|task| Ok(format!("/work/{task}").into())),
        env: Default::default(),
        scheduler: Scheduler::manual(),
        on_output: None,
        is_ended: None,
        bus: None,
        on_output_idle: None,
        on_exit: None,
        trace_input: false,
        screens_in,
    })
}

// T-0210: the quiet check of one task locked every session of the daemon, also one a parser
// held, so the flush timers of all shells waited behind it.
#[test]
fn the_quiet_check_of_a_task_never_waits_for_a_session_of_another_task() {
    let service = service();
    let size = Size { cols: 80, rows: 24 };
    let mut detaches = Vec::new();
    for task in ["T-0001", "T-00010", "T-0002"] {
        let client: ClientRef = Arc::new(Nobody);
        let options = AttachOptions::default();
        let detach = service.attach(task, client, size, "1", options).unwrap();
        detaches.push(detach);
    }
    let other = service.inner.get("T-0002", "1").unwrap();
    let (locked, is_locked) = channel();
    let (release, released) = channel::<()>();
    let holder = std::thread::spawn(move || {
        let _guard = lock(&other);
        locked.send(()).unwrap();
        released.recv().ok();
    });
    is_locked.recv().unwrap();

    let (done, finished) = channel();
    let inner = Arc::clone(&service.inner);
    std::thread::spawn(move || {
        inner.note_foreground("T-0001");
        done.send(inner.sessions_of_task("T-0001").len()).ok();
    });
    let found = finished.recv_timeout(Duration::from_secs(5));
    release.send(()).unwrap();
    holder.join().unwrap();
    // Only its own shell: "T-00010" starts with "T-0001" but is another task.
    assert_eq!(found, Ok(1));
}

#[test]
fn a_task_whose_workspace_goes_starts_no_shell_until_that_ended() {
    let service = service();
    let _open = attach_one(&service, "1");
    let size = Size { cols: 80, rows: 24 };
    service.refuse_starts("T-0001", true);

    let refused = service.run("T-0001", "ls", "2", size);
    assert_eq!(refused, Err(TerminalError::Removing("T-0001".into())));
    assert_eq!(service.list("T-0001"), ["1"]);
    // The shells that run and other tasks go on.
    service.run("T-0001", "ls", "1", size).unwrap();
    service.run("T-0002", "ls", "1", size).unwrap();

    service.refuse_starts("T-0001", false);
    service.run("T-0001", "ls", "2", size).unwrap();
}

struct TempDir(std::path::PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn temp_dir() -> TempDir {
    let name = format!("natamux-screens-{}", random_id(8));
    let path = std::env::temp_dir().join(name);
    std::fs::create_dir_all(&path).unwrap();
    TempDir(path)
}

fn attach_one(service: &TerminalService, terminal: &str) -> Detach {
    let client: ClientRef = Arc::new(Nobody);
    let size = Size { cols: 80, rows: 24 };
    let options = AttachOptions::default();
    service
        .attach("T-0001", client, size, terminal, options)
        .unwrap()
}

#[test]
fn a_listed_shell_starts_with_its_saved_screen_and_the_restored_line() {
    use crate::terminals::screen_files::save_screen;
    use crate::terminals::shell_files::{OpenShell, save_open_shells};

    let dir = temp_dir();
    let listed = OpenShell {
        name: "1".into(),
        agent: None,
        session: None,
        paused: false,
    };
    save_open_shells(&dir.0, "T-0001", &[listed]).unwrap();
    save_screen(&dir.0, "T-0001", "1", b"old agent answer\r\n").unwrap();
    save_screen(&dir.0, "T-0001", "2", b"closed shell\r\n").unwrap();
    let service = service_in(Some(dir.0.clone()));
    let _one = attach_one(&service, "1");
    let _two = attach_one(&service, "2");

    let one = service.last_screen("T-0001", "1", 24).unwrap();
    assert!(one.contains("old agent answer"), "{one}");
    assert!(one.contains("Restored after restart"), "{one}");
    // Not in the open-shells list: a stale file is never shown.
    let two = service.last_screen("T-0001", "2", 24).unwrap();
    assert!(!two.contains("closed shell"), "{two}");
}

#[test]
fn a_quiet_moment_saves_the_screen_of_a_shell_that_printed() {
    use crate::terminals::screen_files::screens_dir;

    let dir = temp_dir();
    let service = service_in(Some(dir.0.clone()));
    let _one = attach_one(&service, "1");
    let session = service.inner.get("T-0001", "1").unwrap();
    {
        let mut guard = lock(&session);
        guard.screen.write(b"build done\r\n");
        guard.offset += 12;
    }
    service.inner.save_screens("T-0001", true);

    let file = screens_dir(&dir.0, "T-0001").join("1.ans");
    let saved = std::fs::read(&file).unwrap();
    assert!(String::from_utf8_lossy(&saved).contains("build done"));
    // Nothing printed since: no second write.
    std::fs::remove_file(&file).unwrap();
    service.inner.save_screens("T-0001", true);
    assert!(!file.exists());
}

#[test]
fn a_busy_shell_is_saved_at_most_once_in_a_while() {
    use crate::terminals::screen_files::screens_dir;

    let dir = temp_dir();
    let service = service_in(Some(dir.0.clone()));
    let _one = attach_one(&service, "1");
    let session = service.inner.get("T-0001", "1").unwrap();
    let print = |text: &[u8]| {
        let mut guard = lock(&session);
        guard.screen.write(text);
        guard.offset += text.len() as u64;
    };
    let file = screens_dir(&dir.0, "T-0001").join("1.ans");

    print(b"first\r\n");
    service.inner.save_screens("T-0001", false);
    assert!(file.exists());
    std::fs::remove_file(&file).unwrap();
    // Still printing, saved a moment ago: skipped.
    print(b"second\r\n");
    service.inner.save_screens("T-0001", false);
    assert!(!file.exists());
    // The quiet moment and the shutdown skip the wait.
    service.inner.save_screens("T-0001", true);
    assert!(file.exists());
    std::fs::remove_file(&file).unwrap();
    print(b"third\r\n");
    service.inner.save_all_screens();
    assert!(file.exists());
}

#[derive(Default)]
struct Recorder(std::sync::Mutex<Vec<Frame>>);

impl TerminalClient for Recorder {
    fn send(&self, frame: Frame) {
        self.0.lock().unwrap().push(frame);
    }
}

fn attach_recorder(service: &TerminalService) -> (Arc<Recorder>, Detach) {
    let client = Arc::new(Recorder::default());
    let size = Size { cols: 80, rows: 24 };
    let options = AttachOptions::default();
    let shown: ClientRef = client.clone();
    let detach = service.attach("T-0001", shown, size, "1", options).unwrap();
    (client, detach)
}

/// The binary frames that came after the client's `snapshot` message.
fn snapshot_of(client: &Recorder) -> Vec<Bytes> {
    let frames = client.0.lock().unwrap();
    let start = frames
        .iter()
        .position(|frame| matches!(frame, Frame::Message(ServerMessage::Snapshot { .. })))
        .unwrap();
    frames[start + 1..]
        .iter()
        .map_while(|frame| match frame {
            Frame::Bytes(bytes) => Some(bytes.clone()),
            Frame::Message(_) => None,
        })
        .collect()
}

fn joined(frames: &[Bytes]) -> Vec<u8> {
    frames
        .iter()
        .flat_map(|frame| frame.iter().copied())
        .collect()
}

// Regression (T-0438 B-T9): each attach to an idle shell serialized its whole history again.
#[test]
fn an_idle_shell_shares_its_kept_snapshot_until_output_or_a_resize() {
    use crate::terminals::session_lifecycle::take_output;

    let service = service();
    let (_first, _a) = attach_recorder(&service);
    let session = service.inner.get("T-0001", "1").unwrap();
    take_output(&mut lock(&session), b"hello\r\n");

    let (one, _b) = attach_recorder(&service);
    let (two, _c) = attach_recorder(&service);
    let (one, two) = (snapshot_of(&one), snapshot_of(&two));
    assert_eq!(one, two);
    assert_eq!(one[0].as_ptr(), two[0].as_ptr());
    assert_eq!(joined(&one), lock(&session).screen.snapshot());

    take_output(&mut lock(&session), b"more\r\n");
    assert!(lock(&session).kept_snapshot.is_none());
    let (three, _d) = attach_recorder(&service);
    let three = snapshot_of(&three);
    assert_ne!(three[0].as_ptr(), one[0].as_ptr());
    assert_eq!(joined(&three), lock(&session).screen.snapshot());
    assert!(String::from_utf8_lossy(&joined(&three)).contains("more"));

    assert!(lock(&session).kept_snapshot.is_some());
    set_size(
        &mut lock(&session),
        Size {
            cols: 100,
            rows: 30,
        },
    );
    assert!(lock(&session).kept_snapshot.is_none());
}

// Regression (T-0438 B-T7): the output of a shell nobody looked at set a flush timer on the one
// scheduler thread for every few ms of output.
#[test]
fn output_of_a_shell_with_no_client_goes_to_the_ring_with_no_timer() {
    use crate::terminals::session_lifecycle::take_output;

    let service = service();
    let detach = attach_one(&service, "1");
    let session = service.inner.get("T-0001", "1").unwrap();
    detach.detach();

    take_output(&mut lock(&session), b"hello");
    {
        let guard = lock(&session);
        assert!(guard.flush_timer.is_none());
        assert!(guard.batch.is_empty());
        assert_eq!(guard.offset, 5);
    }

    let _again = attach_one(&service, "1");
    take_output(&mut lock(&session), b"again");
    assert!(lock(&session).flush_timer.is_some());
}

fn big_output(session: &crate::terminals::types::SessionRef) {
    use crate::terminals::session_lifecycle::take_output;

    for _ in 0..4 {
        let mut line = vec![b'x'; 70_000];
        line.extend_from_slice(b"\r\n");
        take_output(&mut lock(session), &line);
    }
}

// T-0438 C-T2: the ring of a shell with no client was kept at 2 MiB for ever.
#[test]
fn a_shell_with_no_client_for_60_s_keeps_only_its_last_frame() {
    let service = service();
    let detach = attach_one(&service, "1");
    let session = service.inner.get("T-0001", "1").unwrap();
    detach.detach();
    big_output(&session);
    assert!(lock(&session).ring.len() > 1);

    service.inner.options.scheduler.advance(59_999);
    assert!(lock(&session).ring.len() > 1);
    service.inner.options.scheduler.advance(1);
    let guard = lock(&session);
    assert_eq!(guard.ring.len(), 1);
    assert_eq!(guard.ring_bytes, guard.ring[0].len());
    assert_eq!(guard.ring_start + guard.ring_bytes as u64, guard.offset);
}

// Regression (T-0438 review): the kept snapshot of a detached idle shell was never dropped.
#[test]
fn the_trim_drops_the_kept_snapshot_of_a_shell_with_no_client() {
    let service = service();
    let detach = attach_one(&service, "1");
    let session = service.inner.get("T-0001", "1").unwrap();
    detach.detach();
    lock(&session).kept_snapshot = Some(Bytes::from_static(b"screen"));

    service.inner.options.scheduler.advance(59_999);
    assert!(lock(&session).kept_snapshot.is_some());
    service.inner.options.scheduler.advance(1);
    assert!(lock(&session).kept_snapshot.is_none());
}

#[test]
fn a_shell_with_a_client_keeps_its_ring() {
    let service = service();
    let _detach = attach_one(&service, "1");
    let session = service.inner.get("T-0001", "1").unwrap();
    big_output(&session);
    // The output for a client waits for its flush timer: let it run before the count.
    service.inner.options.scheduler.advance(1_000);
    let frames = lock(&session).ring.len();
    assert!(frames > 1);

    service.inner.options.scheduler.advance(120_000);
    assert_eq!(lock(&session).ring.len(), frames);
}

#[test]
fn output_of_a_shell_unwatched_for_long_keeps_the_ring_short() {
    let service = service();
    let detach = attach_one(&service, "1");
    let session = service.inner.get("T-0001", "1").unwrap();
    detach.detach();
    service.inner.options.scheduler.advance(61_000);
    big_output(&session);
    assert_eq!(lock(&session).ring.len(), 1);
}

#[test]
fn an_attach_after_a_trim_gets_a_full_snapshot_and_no_resume() {
    let service = service();
    let (first, detach) = attach_recorder(&service);
    let session = service.inner.get("T-0001", "1").unwrap();
    let (shell_id, seen) = {
        let guard = lock(&session);
        (guard.shell_id.clone(), guard.offset)
    };
    drop(first);
    detach.detach();
    big_output(&session);
    service.inner.options.scheduler.advance(60_000);
    assert_eq!(lock(&session).ring.len(), 1);

    let client = Arc::new(Recorder::default());
    let shown: ClientRef = client.clone();
    let options = AttachOptions {
        shell_id: Some(shell_id),
        offset: Some(seen),
        ..AttachOptions::default()
    };
    let size = Size { cols: 80, rows: 24 };
    let _again = service.attach("T-0001", shown, size, "1", options).unwrap();
    let frames = client.0.lock().unwrap();
    let resumed = frames
        .iter()
        .any(|frame| matches!(frame, Frame::Message(ServerMessage::Resume { .. })));
    assert!(!resumed);
    drop(frames);
    assert_eq!(
        joined(&snapshot_of(&client)),
        lock(&session).screen.snapshot()
    );
}

// T-0509: a notice waits for the owner's typing; daemon writes are not the owner's.
#[test]
fn only_a_client_input_counts_as_the_owners_typing() {
    let service = service();
    let _detach = attach_one(&service, "1");
    let size = Size { cols: 80, rows: 24 };
    let scheduler = &service.inner.options.scheduler;
    scheduler.advance(10_000);
    assert!(!service.typed_within("T-0001", "1", 3_000));
    service.run("T-0001", "ls", "1", size).unwrap();
    service.paste("T-0001", "a notice", "1").unwrap();
    write(&mut lock(&service.inner.get("T-0001", "1").unwrap()), "x");
    assert_eq!(service.last_typed_at("T-0001", "1"), None);
    assert!(!service.typed_within("T-0001", "1", 3_000));

    service.input("T-0001", "1", None, "a");
    assert_eq!(service.last_typed_at("T-0001", "1"), Some(10_000));
    scheduler.advance(2_999);
    assert!(service.typed_within("T-0001", "1", 3_000));
    scheduler.advance(1);
    assert!(!service.typed_within("T-0001", "1", 3_000));
    assert!(!service.typed_within("T-0001", "2", 3_000));
}

// T-0510 M6: an unsent draft holds a notice until Enter or Backspace empties the line.
#[test]
fn the_owners_unsent_text_counts_as_a_draft() {
    let service = service();
    let _detach = attach_one(&service, "1");
    assert!(!service.has_draft("T-0001", "1"));
    service.input("T-0001", "1", None, "kk");
    assert!(service.has_draft("T-0001", "1"));
    service.paste("T-0001", "a notice", "1").unwrap();
    assert!(service.has_draft("T-0001", "1"));
    service.input("T-0001", "1", None, "\r");
    assert!(!service.has_draft("T-0001", "1"));
    service.input("T-0001", "1", None, "k\x7f");
    assert!(!service.has_draft("T-0001", "1"));
    assert!(!service.has_draft("T-0001", "2"));
}

// Esc can put the stopped prompt back into the input box of Claude Code, and no key shows it.
#[test]
fn a_prompt_put_back_counts_as_a_draft_until_the_line_is_empty() {
    let service = service();
    let _detach = attach_one(&service, "1");
    for keys in ["\r", "\x03", "\x15"] {
        service.note_text_back("T-0001", "1", true);
        assert!(service.has_draft("T-0001", "1"));
        // An edit, a focus report and a line that Natamux types leave the rest of it there.
        service.input("T-0001", "1", None, "k\x7f\x7f\x1b[I");
        service.paste("T-0001", "a notice", "1").unwrap();
        assert!(service.has_draft("T-0001", "1"));
        service.input("T-0001", "1", None, keys);
        assert!(!service.has_draft("T-0001", "1"), "{keys:?}");
    }
    service.note_text_back("T-0001", "1", true);
    service.input("T-0001", "1", None, "k");
    // The next prompt went out. The owner's own key stays a draft.
    service.note_text_back("T-0001", "1", false);
    assert!(service.has_draft("T-0001", "1"));
    service.input("T-0001", "1", None, "\x7f");
    assert!(!service.has_draft("T-0001", "1"));
}

// T-0510 M9: an agent that starts again in a new shell (a daemon restart) drops keys typed while
// it loads, so typed text waits for the shell's age and quiet output, at most 30 s.
#[test]
fn a_new_shell_is_ready_after_its_start_time_and_quiet_output() {
    use crate::terminals::service_typing::{AGENT_START_MS, READY_LATEST_MS, SETTLE_MS};
    use crate::terminals::session_output::queue_output;

    let service = service();
    let scheduler = &service.inner.options.scheduler;
    scheduler.advance(1_000);
    let _detach = attach_one(&service, "1");
    let started = 1_000;
    assert_eq!(
        service.ready_at("T-0001", "1"),
        Some(started + AGENT_START_MS)
    );
    scheduler.advance(AGENT_START_MS);
    assert_eq!(service.ready_at("T-0001", "1"), None);

    queue_output(&mut lock(&service.inner.get("T-0001", "1").unwrap()), b"x");
    let now = started + AGENT_START_MS;
    assert_eq!(service.ready_at("T-0001", "1"), Some(now + SETTLE_MS));
    scheduler.advance(SETTLE_MS);
    assert_eq!(service.ready_at("T-0001", "1"), None);

    // Output that never stops holds no longer than READY_LATEST_MS after the start.
    scheduler.advance(started + READY_LATEST_MS - scheduler.now());
    queue_output(&mut lock(&service.inner.get("T-0001", "1").unwrap()), b"x");
    assert_eq!(service.ready_at("T-0001", "1"), None);
    assert_eq!(service.ready_at("T-0001", "2"), None);
}
