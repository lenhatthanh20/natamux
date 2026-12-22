#![allow(clippy::unwrap_used)]

use super::*;

fn watch_at(terminal: &str, at: i64, restored: bool) -> LaunchWatch {
    let launch = AgentLaunch {
        task_id: "T-1".into(),
        terminal: terminal.into(),
        agent: "claude-code".into(),
        program: "claude".into(),
        session: None,
        restored,
        model: None,
        prompted: !restored,
    };
    LaunchWatch::new(launch, at, false)
}

#[test]
fn a_watch_is_out_of_the_map_while_its_chunk_is_read_and_comes_back_after() {
    let mut launches = Launches::default();
    launches.insert(watch_at("1", 10, false));
    launches.insert(watch_at("2", 20, false));

    let mut taken = launches.take("T-1", "1").unwrap();
    assert!(launches.take("T-1", "1").is_none());
    assert!(launches.take("T-2", "1").is_none());
    assert!(taken.read(b"Starting\r\n").is_none());
    launches.put_back(taken);

    // The text read so far came back with it: a line in two chunks is still one line.
    let mut taken = launches.take("T-1", "1").unwrap();
    assert!(taken.read(b"zsh: command not fo").is_none());
    launches.put_back(taken);
    let mut taken = launches.take("T-1", "1").unwrap();
    let seen = taken.read(b"und: claude\r\n");
    let Some(Some(Job::Failed { task_id, line, .. })) = seen else {
        panic!("the line in two chunks was not seen");
    };
    assert_eq!(task_id, "T-1");
    assert_eq!(line, "zsh: command not found: claude");

    assert_eq!(launches.take("T-1", "2").map(|watch| watch.at), Some(20));
    assert!(launches.0.is_empty());
}

#[test]
fn a_watch_put_back_does_not_replace_the_watch_of_a_start_made_meanwhile() {
    let mut launches = Launches::default();
    launches.insert(watch_at("1", 10, false));
    let old = launches.take("T-1", "1").unwrap();
    launches.insert(watch_at("1", 30, false));

    launches.put_back(old);

    assert_eq!(launches.take("T-1", "1").map(|watch| watch.at), Some(30));
}

#[test]
fn an_agent_that_ended_ends_the_watch_with_its_last_lines() {
    let mark = b"one\r\nError: boom\r\n\x1b]2;natamux-agent-failed\x07";
    for restored in [false, true] {
        let seen = watch_at("1", 10, restored).read(mark);
        let Some(Some(Job::Ended { line, output, .. })) = seen else {
            panic!("the end of the agent was not seen");
        };
        assert_eq!(line.as_deref(), Some("Error: boom"));
        assert_eq!(output.as_deref(), Some("one\nError: boom"));
    }
}

#[test]
fn an_agent_that_crashed_later_leaves_its_last_lines() {
    let mut watch = watch_at("1", 10, false);
    assert!(watch.read_end(&[b'x'; 3 * RECENT_BYTES]).is_none());
    assert!(watch.read_end(b"\r\none\r\ntwo\r\n").is_none());
    assert!(watch.recent.len() <= 2 * RECENT_BYTES);
    assert!(watch.read_end(b"three\r\nfour\r\n\x1b]2;nat").is_none());

    let seen = watch.read_end(b"amux-agent-failed 1\x07$ ");
    let Some(Some(Job::Exited { output, .. })) = seen else {
        panic!("the end of the agent was not seen");
    };
    assert_eq!(output.as_deref(), Some("two\nthree\nfour"));
}

// Regression (T-0515 review 2): each chunk of an agent that is up was copied into a new String.
#[test]
fn an_agent_that_is_up_keeps_no_text_but_the_start_of_a_mark() {
    let mut watch = watch_at("1", 10, false);
    assert!(watch.read(b"Welcome back\r\n").is_none());

    // Plain text, colours and cursor moves: nothing is kept, not even what `read` kept.
    for chunk in [&b"plain text\r\n"[..], &b"\x1b[31mred\x1b[0m\x1b[2;1H"[..]] {
        assert!(watch.read_end(chunk).is_none());
        assert_eq!(watch.text, "");
    }
    // Another title is kept only while it may still be the mark.
    assert!(watch.read_end(b"text \x1b]0;claude\x07 more").is_none());
    assert_eq!(watch.text, "\x1b]0;claude\x07 more");
    let long = [&b"\x1b]0;claude\x07"[..], &[b'x'; MARK_BYTES][..]].concat();
    assert!(watch.read_end(&long).is_none());
    assert_eq!(watch.text, "");

    // The mark in pieces, cut inside its escape and before its end.
    assert!(watch.read_end(b"bye\r\n\x1b").is_none());
    assert_eq!(watch.text, "\x1b");
    assert!(watch.read_end(b"]2;natamux-agent-failed 7").is_none());
    let seen = watch.read_end(b"\x07$ ");
    let Some(Some(Job::Exited { code, .. })) = seen else {
        panic!("the mark in pieces was not seen");
    };
    assert_eq!(code, 7);
}

#[test]
fn a_mark_that_started_before_the_agent_was_up_is_still_read() {
    let mut watch = watch_at("1", 10, false);
    assert!(
        watch
            .read(b"Welcome\r\n\x1b]2;natamux-agent-failed 3")
            .is_none()
    );

    let seen = watch.read_end(b"\x07");
    assert!(matches!(seen, Some(Some(Job::Exited { code: 3, .. }))));
}

#[test]
fn the_watch_of_a_closed_shell_is_dropped() {
    let mut launches = Launches::default();
    launches.insert(watch_at("1", 10, false));
    launches.insert(watch_at("2", 20, false));

    launches.drop_watch("T-1", "1");
    launches.drop_watch("T-1", "9");

    assert!(launches.take("T-1", "1").is_none());
    assert_eq!(launches.take("T-1", "2").map(|watch| watch.at), Some(20));
}
