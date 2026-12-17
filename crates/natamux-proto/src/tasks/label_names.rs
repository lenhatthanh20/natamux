//! The normal form of a task label. Down here so the stage rules and the task rules share it.

/// The most characters of one label.
pub const MAX_LABEL_CHARS: usize = 24;

/// One label in its normal form: trimmed, lower case, one space between words.
pub fn normalise_label(raw: &str) -> String {
    raw.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spaces_and_case_go() {
        assert_eq!(normalise_label(" Manual   Test "), "manual test");
        assert_eq!(normalise_label("  "), "");
    }
}
