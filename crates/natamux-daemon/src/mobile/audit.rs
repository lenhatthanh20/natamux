//! `<data dir>/mobile/audit.log`: one line per phone event, written whatever `data.auditLog`
//! says. It never holds a reply text, a code or a token.

use std::io::Write;
use std::path::Path;

use natamux_core::js::iso_now;
use natamux_core::workspaces::private_dir::{append_options, private_dir};

use super::settings::folder;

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
    let file = folder(data_dir).join("audit.log");
    let line = line_of(&iso_now(), event);
    let written = private_dir(&folder(data_dir))
        .and_then(|()| append_options().open(&file))
        .and_then(|mut file| file.write_all(format!("{line}\n").as_bytes()));
    if let Err(error) = written {
        eprintln!("The phone audit log could not be written: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
