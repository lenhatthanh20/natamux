//! What the sidebar says about the pull request of a task (`lib/pull-request.ts`).

use natamux_proto::tasks::task::PullRequestStatus;

/// "https://github.com/o/r/pull/12" becomes "#12" (`pullRequestNumber`).
pub fn pull_request_number(url: &str) -> String {
    url.split("/pull/")
        .nth(1)
        .map(|rest| {
            rest.chars()
                .take_while(char::is_ascii_digit)
                .collect::<String>()
        })
        .filter(|digits| !digits.is_empty())
        .map_or_else(|| "Pull request".to_owned(), |digits| format!("#{digits}"))
}

/// "open, checks fail", or None when GitHub was not asked yet (`pullRequestSummary`).
pub fn pull_request_summary(status: Option<&PullRequestStatus>) -> Option<String> {
    let status = status?;
    let checks = match status.checks.as_str() {
        "passing" => Some("checks pass"),
        "failing" => Some("checks fail"),
        "pending" => Some("checks running"),
        _ => None,
    };
    let parts: Vec<&str> = std::iter::once(status.state.as_str())
        .chain(checks)
        .collect();
    Some(parts.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    // lib/__tests__/pull-request.test.ts

    #[test]
    fn reads_the_number_from_the_address() {
        assert_eq!(pull_request_number("https://github.com/o/r/pull/12"), "#12");
        assert_eq!(pull_request_number("https://example.com/x"), "Pull request");
    }

    #[test]
    fn says_the_state_and_the_checks() {
        let status = |state: &str, checks: &str| PullRequestStatus {
            state: state.into(),
            checks: checks.into(),
        };
        assert_eq!(pull_request_summary(None), None);
        assert_eq!(
            pull_request_summary(Some(&status("open", "failing"))).as_deref(),
            Some("open, checks fail")
        );
        assert_eq!(
            pull_request_summary(Some(&status("merged", "none"))).as_deref(),
            Some("merged")
        );
    }
}
