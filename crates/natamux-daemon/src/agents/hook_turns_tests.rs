use serde_json::{Map, json};

use super::*;

fn hook(signal: Signal, details: Value) -> NormalizedHook {
    let details: Map<String, Value> = match details {
        Value::Object(map) => map,
        _ => Map::new(),
    };
    NormalizedHook {
        signal,
        cwd: None,
        details,
        summary: None,
        tool: None,
        transcript: None,
    }
}

/// Notes the hook in shell "1" of T-1; gives the signal for the idle pause and the details.
fn note(turns: &mut Turns, signal: Signal, details: Value) -> (Signal, Map<String, Value>) {
    note_of("claude-code", turns, signal, details)
}

fn note_of(
    agent: &str,
    turns: &mut Turns,
    signal: Signal,
    details: Value,
) -> (Signal, Map<String, Value>) {
    let mut hook = hook(signal, details);
    let pause = turns.note("T-1", "1", agent, &mut hook);
    (pause, hook.details)
}

fn marked(details: &Map<String, Value>) -> bool {
    details.get(BACKGROUND_RESULT_KEY) == Some(&Value::Bool(true))
}

fn paused(turns: &mut Turns) -> Map<String, Value> {
    note(turns, Signal::TurnPaused, json!({})).1
}

#[test]
fn marks_a_paused_turn_that_no_prompt_started() {
    let mut turns = Turns::default();
    assert!(!marked(&paused(&mut turns)));
    note(&mut turns, Signal::Activity, json!({}));

    assert!(marked(&paused(&mut turns)));
}

#[test]
fn marks_a_turn_that_a_prompt_of_background_work_started() {
    let mut turns = Turns::default();
    paused(&mut turns);
    note(&mut turns, Signal::Prompt, json!({ WAKE_KEY: BACKGROUND }));

    assert!(marked(&paused(&mut turns)));
}

#[test]
fn does_not_mark_a_turn_that_the_user_started() {
    let mut turns = Turns::default();
    paused(&mut turns);
    note(
        &mut turns,
        Signal::Prompt,
        json!({ PROMPT_HEAD_KEY: "fix the test" }),
    );

    assert!(!marked(&paused(&mut turns)));
}

#[test]
fn does_not_mark_the_first_turn_end_it_hears_of() {
    let mut turns = Turns::default();
    assert!(!marked(&paused(&mut turns)));
}

#[test]
fn does_not_mark_a_turn_after_a_plain_turn_end() {
    let mut turns = Turns::default();
    note(&mut turns, Signal::TurnEnded, json!({}));

    assert!(!marked(&paused(&mut turns)));
}

#[test]
fn does_not_mark_the_last_turn_that_leaves_nothing() {
    let mut turns = Turns::default();
    paused(&mut turns);

    let (pause, details) = note(&mut turns, Signal::TurnEnded, json!({}));

    assert!(!marked(&details));
    assert_eq!(pause, Signal::TurnEnded);
}

#[test]
fn does_not_mark_a_question() {
    let mut turns = Turns::default();
    paused(&mut turns);

    let (_, details) = note(&mut turns, Signal::TurnAsked, json!({}));

    assert!(!marked(&details));
}

#[test]
fn tells_a_scheduled_prompt_from_a_prompt_of_the_user() {
    let mut turns = Turns::default();
    let crons = json!({ SCHEDULED_KEY: ["check CI"] });
    let (pause, details) = note(&mut turns, Signal::TurnEnded, crons.clone());
    assert_eq!(pause, Signal::TurnPaused);
    assert!(!marked(&details));

    let (_, prompt) = note(
        &mut turns,
        Signal::Prompt,
        json!({ PROMPT_HEAD_KEY: "check CI" }),
    );
    assert!(prompt.get(PROMPT_HEAD_KEY).is_none());
    let (pause, details) = note(&mut turns, Signal::TurnEnded, crons.clone());
    assert_eq!(pause, Signal::TurnPaused);
    assert!(marked(&details));

    note(
        &mut turns,
        Signal::Prompt,
        json!({ PROMPT_HEAD_KEY: "and now?" }),
    );
    let (_, details) = note(&mut turns, Signal::TurnEnded, crons);
    assert!(!marked(&details));
}

#[test]
fn keeps_shells_apart_and_forgets_an_ended_one() {
    let mut turns = Turns::default();
    paused(&mut turns);
    let mut other = hook(Signal::TurnPaused, json!({}));
    turns.note("T-1", "2", "claude-code", &mut other);
    assert!(!marked(&other.details));

    turns.forget("T-1", "1");

    assert!(!marked(&paused(&mut turns)));
}

#[test]
fn a_failure_ends_what_it_knew() {
    let mut turns = Turns::default();
    paused(&mut turns);
    note(&mut turns, Signal::Failed, json!({}));

    assert!(!marked(&paused(&mut turns)));
}

/// Esc tells no background work: the pause must not end the shell, and what an earlier turn left
/// still counts.
#[test]
fn an_interrupt_of_claude_code_ends_the_turn_and_keeps_the_shell() {
    let mut turns = Turns::default();
    paused(&mut turns);
    let prompt = json!({ PROMPT_HEAD_KEY: "stop there" });
    note(&mut turns, Signal::Prompt, prompt);

    let interrupt = json!({ "hook": "Interrupt" });
    let (pause, details) = note(&mut turns, Signal::TurnEnded, interrupt.clone());

    assert_eq!(pause, Signal::TurnPaused);
    assert!(!marked(&details));
    assert!(marked(&paused(&mut turns)));
    // The same hook of Codex lets its shell pause, as before.
    let (pause, _) = note_of("codex", &mut turns, Signal::TurnEnded, interrupt);
    assert_eq!(pause, Signal::TurnEnded);
}

/// Only a prompt that the user sent empties the input box that Esc filled again.
#[test]
fn tells_when_a_stopped_prompt_is_back_in_the_input_box() {
    let mut turns = Turns::default();
    let mut after = |agent: &str, signal: Signal, details: Value| {
        let mut hook = hook(signal, details);
        turns.note("T-1", "1", agent, &mut hook);
        turns.text_back("T-1", "1", agent, &hook)
    };
    let claude = "claude-code";
    let interrupt = json!({ "hook": "Interrupt" });
    let prompt = json!({ PROMPT_HEAD_KEY: "go on" });

    assert_eq!(after(claude, Signal::Prompt, prompt.clone()), Some(false));
    let subagent = json!({ "agentId": "a1" });
    assert_eq!(after(claude, Signal::Activity, subagent), None);
    let stopped = after(claude, Signal::TurnEnded, interrupt.clone());
    assert_eq!(stopped, Some(true));
    let woken = json!({ WAKE_KEY: BACKGROUND });
    assert_eq!(after(claude, Signal::Prompt, woken), None);
    assert_eq!(after(claude, Signal::TurnEnded, json!({})), None);
    assert_eq!(after(claude, Signal::Prompt, prompt), Some(false));
    assert_eq!(after("codex", Signal::TurnEnded, interrupt), None);
}

/// Regression test: the box counted as full after each Esc, so no notice was typed any more.
#[test]
fn the_input_box_stays_empty_when_esc_comes_after_a_tool_or_at_a_permission() {
    for signal in [Signal::Activity, Signal::Asking] {
        let mut turns = Turns::default();
        let mut after = |signal: Signal, details: Value| {
            let mut hook = hook(signal, details);
            turns.note("T-1", "1", "claude-code", &mut hook);
            turns.text_back("T-1", "1", "claude-code", &hook)
        };
        let interrupt = json!({ "hook": "Interrupt" });
        let prompt = json!({ PROMPT_HEAD_KEY: "go on" });
        after(Signal::Prompt, prompt.clone());
        assert_eq!(after(signal, json!({})), None);
        assert_eq!(after(Signal::TurnEnded, interrupt.clone()), None);

        // The next prompt is stopped before any answer.
        assert_eq!(after(Signal::Prompt, prompt), Some(false));
        assert_eq!(after(Signal::TurnEnded, interrupt), Some(true));
    }
}
