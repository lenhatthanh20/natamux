//! Links in terminal text (docs/plan-mit-license.md 6.2.6 and D5): a URL under the pointer is
//! found with a regex on its logical line, and only web and mail links open. A file path is no
//! link: `file_at` finds it, and the view asks its owner to open it in the app's own editor.

use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

/// A URL: one of these schemes, then everything up to a space, a control character, a quote,
/// a backtick, `< > { | } ^` or `⟨ ⟩` (the set of alacritty's default hint regex, plus `'`).
/// Plain paths never match.
static URL: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r#"(?:ipfs:|ipns:|magnet:|mailto:|gemini://|gopher://|https://|http://|news:|file://|git://|ssh:|ftp://|zed://)[^\x00-\x1F\x7F-\x9F\s<>"'`{|}\^⟨⟩]+"#,
    )
    .ok()
});

/// The start of a word as a file position: a path, then `:line` or `:line:column`. More may
/// follow, such as the text of a `grep -n` line.
static FILE: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^([^:]+)(?::(\d+)\b(?::(\d+)\b)?)?").ok());

/// A file named in the output: its path from the root of the worktree, with `/`, and the line
/// and column (1-based) after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilePlace {
    pub path: String,
    pub line: Option<(u32, Option<u32>)>,
}

/// What the view asks its owner, which knows the task: the view itself knows no files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileAsk {
    /// The pointer looks for a link on a text that may be a file: the list of files is wanted.
    List,
    Open(FilePlace),
}

/// The file position of `line` that covers the character at `column` (a char index), with its
/// char range. Only text with a slash or a line number counts: any other word may be a file name.
/// Nothing here says that the file exists.
pub fn file_at(line: &str, column: usize) -> Option<(Range<usize>, FilePlace)> {
    let (at, under) = line.char_indices().nth(column)?;
    if ends_path(under) {
        return None;
    }
    let head = line[..at].rsplit(ends_path).next()?;
    let tail = line[at..].split(ends_path).next()?;
    let found = FILE
        .as_ref()?
        .captures(&line[at - head.len()..at + tail.len()])?;
    let number = |group: usize| {
        let digits = found.get(group)?.as_str();
        digits.parse::<u32>().ok().filter(|number| *number > 0)
    };
    let path = found.get(1)?.as_str();
    let line = number(2).map(|line| (line, number(3)));
    let (shown, path) = match line {
        Some(_) => (found.get(0)?.as_str(), path),
        // The dot that ends a sentence.
        None => (path.trim_end_matches('.'), path.trim_end_matches('.')),
    };
    let path = path.replace('\\', "/");
    if line.is_none() && !path.contains('/') {
        return None;
    }
    let start = column - head.chars().count();
    let range = start..start + shown.chars().count();
    let path = path.strip_prefix("./").unwrap_or(&path).to_owned();
    range
        .contains(&column)
        .then_some((range, FilePlace { path, line }))
}

/// A character around a path in program output, never taken as a part of it.
fn ends_path(c: char) -> bool {
    c.is_whitespace() || c.is_control() || "\"'`<>(){}[]|│,;".contains(c)
}

/// The URL of `line` that covers the character at `column` (a char index), with its char range.
/// Trailing `.` `,` `:` `;` `(` and a `)` with no `(` before it are left out.
pub fn url_at(line: &str, column: usize) -> Option<(Range<usize>, String)> {
    let regex = URL.as_ref()?;
    // Chars before byte `counted`, counted once while the matches go right.
    let (mut counted, mut chars) = (0, 0);
    for found in regex.find_iter(line) {
        chars += line[counted..found.start()].chars().count();
        counted = found.start();
        if chars > column {
            // Matches do not overlap, so no later one covers the column.
            return None;
        }
        let url = trim(found.as_str());
        let range = chars..chars + url.chars().count();
        if range.contains(&column) {
            return Some((range, url.to_owned()));
        }
    }
    None
}

fn trim(mut url: &str) -> &str {
    loop {
        let Some(last) = url.chars().last() else {
            return url;
        };
        let unbalanced = last == ')' && url.matches('(').count() < url.matches(')').count();
        if !(matches!(last, '.' | ',' | ':' | ';' | '(') || unbalanced) {
            return url;
        }
        url = &url[..url.len() - last.len_utf8()];
    }
}

/// The text shown for a link: a `file://` link shows its path.
pub fn shown(url: &str) -> &str {
    url.strip_prefix("file://").unwrap_or(url)
}

/// Only web and mail links open (D5); any other scheme does nothing. No case counts.
pub fn may_open(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    ["http://", "https://", "mailto:"]
        .iter()
        .any(|scheme| lower.starts_with(scheme))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trims_the_end_and_keeps_a_balanced_bracket() {
        let url = |line: &str, column| url_at(line, column).map(|(_, url)| url);
        assert_eq!(
            url("see https://example.com/a). and more", 8).as_deref(),
            Some("https://example.com/a")
        );
        assert_eq!(
            url("paren http://example.com/(p) end", 10).as_deref(),
            Some("http://example.com/(p)")
        );
        assert_eq!(url("path src/main.rs:12 no link", 6), None);
        // The trimmed dot is not part of the link.
        assert_eq!(url("a http://x.y. b", 12), None);
        // Quotes, brackets and braces end a link.
        for line in [
            r#""url":"https://x.y/z","#,
            "<https://x.y/z>",
            "`https://x.y/z`",
            "'https://x.y/z'",
            "{https://x.y/z|^}",
            "⟨https://x.y/z⟩",
        ] {
            assert_eq!(url(line, 9).as_deref(), Some("https://x.y/z"), "{line}");
        }
    }

    #[test]
    fn finds_a_path_with_a_slash_or_a_line_number() {
        let file = |line: &str, column| {
            file_at(line, column).map(|(range, file)| (range, file.path, file.line))
        };
        let found = |range: Range<usize>, path: &str, line: Option<(u32, Option<u32>)>| {
            Some((range, path.to_owned(), line))
        };
        let at = |line: u32, column: Option<u32>| Some((line, column));
        // Every character of the position finds it, and none beside it.
        let line = "é at src/main.rs:12:5: error";
        for column in 5..21 {
            let expected = found(5..21, "src/main.rs", at(12, Some(5)));
            assert_eq!(file(line, column), expected, "{column}");
        }
        for column in [0, 4, 21, 22, 27, 28, 99] {
            assert_eq!(file(line, column), None, "{column}");
        }
        for (line, expected) in [
            ("src/a.rs", found(0..8, "src/a.rs", None)),
            ("src/a.rs.", found(0..8, "src/a.rs", None)),
            ("src/a.rs: no", found(0..8, "src/a.rs", None)),
            ("./src/a.rs:7", found(0..12, "src/a.rs", at(7, None))),
            ("src\\a.rs:7", found(0..10, "src/a.rs", at(7, None))),
            ("a.rs:7", found(0..6, "a.rs", at(7, None))),
            // `grep -n`, and a range of lines.
            ("a.rs:7:use b;", found(0..6, "a.rs", at(7, None))),
            ("a.rs:7-9", found(0..6, "a.rs", at(7, None))),
            // No line 0, and none past a u32: the path alone, which needs a slash.
            ("s/a.rs:0", found(0..6, "s/a.rs", None)),
            ("a.rs:0", None),
            ("a.rs:99999999999", None),
            ("a.rs:7b", None),
            // Bare names, and words that end in a colon.
            ("a.rs", None),
            ("a.rs:", None),
            ("error: x", None),
        ] {
            assert_eq!(file(line, 1), expected, "{line}");
        }
        for line in [
            "(src/a.rs:7)",
            "\"src/a.rs:7\"",
            "`src/a.rs:7`,",
            "[src/a.rs:7]",
        ] {
            let expected = found(1..11, "src/a.rs", at(7, None));
            assert_eq!(file(line, 3), expected, "{line}");
        }
    }

    /// The old quadratic scan, kept to check that `url_at` gives the same results.
    fn url_at_slow(line: &str, column: usize) -> Option<(Range<usize>, String)> {
        let regex = URL.as_ref()?;
        let char_of = |byte: usize| line[..byte].chars().count();
        regex.find_iter(line).find_map(|found| {
            let url = trim(found.as_str());
            let start = char_of(found.start());
            let range = start..start + url.chars().count();
            range.contains(&column).then(|| (range, url.to_owned()))
        })
    }

    #[test]
    fn url_at_matches_the_plain_scan_on_every_column() {
        let line = "é https://a.b/x. ü http://c.d/(p) ⟨https://e.f⟩ end";
        for column in 0..line.chars().count() + 2 {
            assert_eq!(url_at(line, column), url_at_slow(line, column), "{column}");
        }
    }

    #[test]
    fn url_at_finds_the_last_of_many_links() {
        let line: String = (0..20_000).map(|n| format!("https://x.y/{n} ")).collect();
        let last = "https://x.y/19999";
        let start = line.chars().count() - last.len() - 1;
        assert_eq!(
            url_at(&line, start),
            Some((start..start + last.len(), last.to_owned()))
        );
        assert_eq!(url_at(&line, start + last.len()), None);
    }

    #[test]
    fn opens_only_web_and_mail_links() {
        assert!(may_open("HTTPS://EXAMPLE.COM/UP"));
        assert!(may_open("mailto:me@example.com"));
        assert!(!may_open("file:///etc/passwd"));
        assert!(!may_open("ssh://host"));
        assert_eq!(shown("file:///etc/hosts"), "/etc/hosts");
    }
}
