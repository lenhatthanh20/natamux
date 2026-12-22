//! Reads one pull request of an answer of gh into its stored status.

use natamux_proto::tasks::task::PullRequestStatus;
use serde_json::Value;

/// One of the checks of a pull request: `statusCheckRollup` mixes check runs (`status` and
/// `conclusion`) and commit statuses (`state`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CheckItem {
    pub status: Option<String>,
    pub conclusion: Option<String>,
    pub state: Option<String>,
}

const FAILED_CONCLUSIONS: [&str; 5] = [
    "FAILURE",
    "TIMED_OUT",
    "CANCELLED",
    "ACTION_REQUIRED",
    "STARTUP_FAILURE",
];

/// One word for all checks of a pull request: none, failing, pending or passing.
pub fn summarize_checks(items: &[CheckItem]) -> &'static str {
    if items.is_empty() {
        return "none";
    }
    let failed = items.iter().any(|item| {
        item.conclusion
            .as_deref()
            .is_some_and(|conclusion| FAILED_CONCLUSIONS.contains(&conclusion))
            || matches!(item.state.as_deref(), Some("FAILURE" | "ERROR"))
    });
    if failed {
        return "failing";
    }
    let waiting = items.iter().any(|item| match item.state.as_deref() {
        None => item.status.as_deref() != Some("COMPLETED"),
        Some(state) => state == "PENDING" || state == "EXPECTED",
    });
    if waiting { "pending" } else { "passing" }
}

/// The status of a pull request in an answer of gh: `gh pr view` and the batched query name its
/// fields the same.
pub(crate) fn status_of(data: &Value, checks: &[CheckItem]) -> PullRequestStatus {
    let is_draft = data.get("isDraft") == Some(&Value::Bool(true));
    let state = match data.get("state").and_then(Value::as_str) {
        Some("MERGED") => "merged",
        Some("CLOSED") => "closed",
        _ if is_draft => "draft",
        _ => "open",
    };
    let filled = |name: &str| text_field(data, name).filter(|text| !text.is_empty());
    PullRequestStatus {
        state: state.into(),
        checks: summarize_checks(checks).into(),
        // GitHub says UNKNOWN while it still works the merge out: that is no answer.
        mergeable: filled("mergeable")
            .filter(|word| word != "UNKNOWN")
            .map(|word| word.to_lowercase()),
        review: filled("reviewDecision").map(|word| word.to_lowercase().replace('_', "-")),
        head: filled("headRefOid"),
    }
}

pub(crate) fn text_field(value: &Value, name: &str) -> Option<String> {
    value.get(name).and_then(Value::as_str).map(str::to_string)
}

pub(crate) fn check_items(value: Option<&Value>) -> Result<Vec<CheckItem>, String> {
    match value {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => Ok(items
            .iter()
            .map(|item| CheckItem {
                status: text_field(item, "status"),
                conclusion: text_field(item, "conclusion"),
                state: text_field(item, "state"),
            })
            .collect()),
        Some(_) => Err("the checks are not a list".into()),
    }
}
