use super::*;

#[test]
fn reply_text_rules() {
    let ok = |text: &str| reply_text(Some(&json!({ "text": text }))).is_some();
    assert!(ok("1"));
    assert!(ok("a\nb"));
    assert!(!ok(""));
    assert!(!ok("   "));
    assert!(!ok("a\u{1b}[31m"));
    assert!(!ok("tab\there"));
    assert!(!ok(&"x".repeat(4001)));
    assert!(ok(&"x".repeat(4000)));
    assert!(reply_text(None).is_none());
    // A terminal name next to the text changes nothing here: `terminal_name` checks it.
    assert!(reply_text(Some(&json!({ "text": "1", "terminal": "2" }))).is_some());
}

#[test]
fn cuts_at_a_character_border() {
    assert_eq!(cut("aéb".into(), 2), "a");
    assert_eq!(cut("abc".into(), 10), "abc");
}

/// Regression (M292): the phone cut a big file and did not say so.
#[test]
fn a_cut_file_says_it_is_cut() {
    let whole = file_body("a.md", "x".repeat(MAX_FILE_BYTES));
    assert_eq!(whole["truncated"], false);
    let cut = file_body("a.md", "x".repeat(MAX_FILE_BYTES + 1));
    assert_eq!(cut["truncated"], true);
    assert_eq!(cut["text"].as_str().map(str::len), Some(MAX_FILE_BYTES));
}
