//! `<data dir>/mobile/audit.log`: one line per phone event, written whatever `data.auditLog`
//! says. It never holds a reply text, a code or a token.

use std::io::Write;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use natamux_core::js::iso_now;
use natamux_core::workspaces::private_dir::{append_options, private_dir};

use super::settings::folder;

/// The log moves to `audit.log.1` (replacing the older one) when it passes this size.
pub const MAX_BYTES: u64 = 1024 * 1024;

/// One writer at a time in this process: two writers could rotate twice.
static WRITING: Mutex<()> = Mutex::new(());

/// What happened, and to whom. `None` prints as `-`.
pub struct Event<'a> {
    pub name: &'a str,
    pub device: Option<&'a str>,
    pub task: Option<&'a str>,
    pub len: Option<usize>,
    pub result: &'a str,
}

fn word(value: Option<&str>) -> String {
    // The ids are ours, but a stray space or line break must never split a line.
    let clean: String = value
        .unwrap_or("-")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        .take(40)
        .collect();
    if clean.is_empty() { "-".into() } else { clean }
}

pub fn line_of(time: &str, event: &Event) -> String {
    let len = event.len.map_or("-".to_string(), |len| len.to_string());
    format!(
        "{time} {} device={} task={} len={len} result={}",
        word(Some(event.name)),
        word(event.device),
        word(event.task),
        word(Some(event.result)),
    )
}

pub fn write(data_dir: &Path, event: &Event) {
    write_capped(data_dir, event, MAX_BYTES);
}

fn write_capped(data_dir: &Path, event: &Event, max: u64) {
    let _writing = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
    let file = folder(data_dir).join("audit.log");
    let line = line_of(&iso_now(), event);
    let written = private_dir(&folder(data_dir))
        .and_then(|()| append_options().open(&file))
        .and_then(|mut file| file.write_all(format!("{line}\n").as_bytes()));
    if let Err(error) = written {
        eprintln!("The phone audit log could not be written: {error}");
        return;
    }
    // A rename, not a trim: the newest old lines stay. The next write starts a new file.
    let over = std::fs::metadata(&file).is_ok_and(|meta| meta.len() > max);
    if over && let Err(error) = std::fs::rename(&file, folder(data_dir).join("audit.log.1")) {
        eprintln!("The phone audit log could not be rotated: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_is_capped_and_one_old_file_is_kept() {
        let dir = std::env::temp_dir().join(format!("natamux-mobile-audit-{}", std::process::id()));
        let event = Event {
            name: "reply",
            device: Some("d1"),
            task: Some("T-0001"),
            len: Some(17),
            result: "ok",
        };
        for _ in 0..20_000 {
            write(&dir, &event);
        }
        let log = folder(&dir).join("audit.log");
        let size = std::fs::metadata(&log).map_or(0, |meta| meta.len());
        assert!(size <= MAX_BYTES, "{size}");
        assert!(folder(&dir).join("audit.log.1").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_line_has_the_fixed_shape_and_no_free_text() {
        let event = Event {
            name: "reply",
            device: Some("d1"),
            task: Some("T-0001"),
            len: Some(17),
            result: "ok",
        };
        let line = line_of("2026-12-15T10:00:00.000Z", &event);
        assert_eq!(
            line,
            "2026-12-15T10:00:00.000Z reply device=d1 task=T-0001 len=17 result=ok"
        );
        let odd = Event {
            name: "pair-failed",
            device: None,
            task: Some("a b\nc"),
            len: None,
            result: "refused",
        };
        let line = line_of("t", &odd);
        assert_eq!(line.lines().count(), 1);
        assert!(line.contains("device=- task=abc len=- result=refused"));
    }
}
