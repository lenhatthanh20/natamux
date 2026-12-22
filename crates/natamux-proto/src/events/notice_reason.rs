//! Why a line of the typing queue was not typed, or waits (docs/design-delegation.md, 3.8): the
//! `reason` of `notice.held` and of a `notice.typed` with `how: "none"`. A receiver whose state
//! holds the line gives the name of that state.

pub const LOADING: &str = "loading";
pub const TYPING: &str = "typing";
pub const UNSENT_TEXT: &str = "unsent-text";
pub const CONFIRMING: &str = "confirming";
pub const NOT_TAKEN: &str = "not-taken";
pub const FINISHED: &str = "finished";
pub const NO_AGENT: &str = "no-agent";
pub const UNKNOWN_PROGRAM: &str = "unknown-program";

/// Whether the line goes to the activity list only, so it is never typed later.
pub fn is_only_recorded(reason: &str) -> bool {
    [FINISHED, NO_AGENT, UNKNOWN_PROGRAM].contains(&reason)
}

/// The reason in words, for the activity list and the receipt of `natamux ask --to parent`.
pub fn reason_text(reason: &str) -> &'static str {
    match reason {
        LOADING => "the agent is starting",
        TYPING => "the owner is typing in the terminal",
        UNSENT_TEXT => "the terminal holds text that the owner did not send",
        CONFIRMING => "the line before it is not confirmed yet",
        NOT_TAKEN => "the terminal did not take it",
        FINISHED => "the task is finished",
        NO_AGENT => "no agent runs in the terminal",
        UNKNOWN_PROGRAM => "the program in the terminal is not a known agent",
        "running" => "the agent is working",
        "needs-input" => "the task waits for the owner",
        _ => "the agent is not at work in a stage",
    }
}
