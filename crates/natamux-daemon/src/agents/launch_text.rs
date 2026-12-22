//! Reading the output of an agent's terminal: what the shell says when it does not know the
//! agent, the mark of an agent that ended with an error, the agent's own last line, and the bell.

use natamux_core::js::{js_trim, utf16_len};
use natamux_core::privacy::redact::redact_text;

use super::runner::AGENT_FAILED_TITLE;

/// What shells say when they do not know a command: bash, zsh, sh and dash, fish, PowerShell, cmd.
const NOT_FOUND: [&str; 4] = [
    "command not found",
    ": not found",
    "unknown command",
    "is not recognized",
];

/// A line quoted in a reason is cut to this many characters: a full-screen agent may glue its
/// rows into one line.
const QUOTE_CHARS: usize = 200;

/// In the name of the script that starts an agent.
const LAUNCH_SCRIPT: &str = "agent-launch";

/// How much of the output goes with a failure: lines, and UTF-16 units of all of them.
const OUTPUT_LINES: usize = 3;
const OUTPUT_UNITS: usize = 300;

/// The text without colors and cursor moves, which would split the words of a line:
/// `ESC [ params letter`, and `ESC ] ... (BEL | ESC \)`. A cursor move becomes a space: full-screen
/// agents (Claude Code, Codex) put the words of a line apart with moves, not spaces.
pub fn without_escapes(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while at < chars.len() {
        if chars[at] == '\x1b'
            && let Some(end) = escape_end(&chars, at)
        {
            let csi = chars.get(at + 1) == Some(&'[');
            if csi && matches!(chars[end - 1], 'A'..='H' | 'f' | 'd') {
                out.push(' ');
            }
            at = end;
            continue;
        }
        out.push(chars[at]);
        at += 1;
    }
    out
}

/// Where the escape sequence that starts at `start` ends, if one does.
fn escape_end(chars: &[char], start: usize) -> Option<usize> {
    match *chars.get(start + 1)? {
        '[' => {
            let mut at = start + 2;
            while chars
                .get(at)
                .is_some_and(|c| c.is_ascii_digit() || matches!(*c, ';' | '?'))
            {
                at += 1;
            }
            chars
                .get(at)
                .filter(|c| c.is_ascii_alphabetic())
                .map(|_| at + 1)
        }
        ']' => {
            let mut at = start + 2;
            while let Some(c) = chars.get(at) {
                match *c {
                    '\x07' => return Some(at + 1),
                    '\x1b' => {
                        return (chars.get(at + 1) == Some(&'\\')).then_some(at + 2);
                    }
                    _ => at += 1,
                }
            }
            None
        }
        _ => None,
    }
}

/// The shell's line that says it could not find the program, if the text holds one. `plain`:
/// the text `without_escapes`, which the caller has for its other readers too.
pub fn not_found_in(plain: &str, program: &str) -> Option<String> {
    let name = program.rsplit(['\\', '/']).next().unwrap_or(program);
    plain
        .split(['\r', '\n'])
        .map(js_trim)
        .find(|line| {
            // The name first: most lines do not hold it, and the words cost more to look for.
            line.contains(name) && NOT_FOUND.iter().any(|words| holds_lower(line, words))
        })
        .map(String::from)
}

/// `line.to_lowercase().contains(words)` for `words` in lower-case ASCII, with no copy of a line
/// that is ASCII, as nearly every line of a shell is.
fn holds_lower(line: &str, words: &str) -> bool {
    if !line.is_ascii() {
        return line.to_lowercase().contains(words);
    }
    let mut parts = line.as_bytes().windows(words.len());
    parts.any(|part| part.eq_ignore_ascii_case(words.as_bytes()))
}

/// Where the title that the launch line sets on an error starts. The typed line on Windows holds
/// the title's text too, but not the escape before it.
pub fn failed_mark_at(text: &str) -> Option<usize> {
    mark_at(text, AGENT_FAILED_TITLE)
}

/// Where the first terminal title that begins with `mark` starts.
pub fn mark_at(text: &str, mark: &str) -> Option<usize> {
    // Looked for in place, with no pattern built: this runs for every chunk.
    let is_mark = |title: &str| {
        let name = title.strip_prefix("0;");
        let name = name.or_else(|| title.strip_prefix("2;"));
        name.is_some_and(|name| name.starts_with(mark))
    };
    let mut starts = text.match_indices("\x1b]").map(|(at, _)| at);
    starts.find(|at| is_mark(&text[at + 2..]))
}

/// The exit code at the end of the title that starts at `mark`. None while the end of the title is
/// still to come, Some(None) when the shell named no code.
pub fn failed_code(text: &str, mark: usize) -> Option<Option<i64>> {
    let title = &text[mark + 2..];
    let end = title.find(['\x07', '\x1b'])?;
    let code = title[..end].rsplit(' ').next();
    Some(code.and_then(|code| code.parse().ok()))
}

const BELL: u8 = 0x07;
const ESC: u8 = 0x1b;

/// Where a stream of output stands in an OSC sequence (`ESC ] ... BEL`, such as a window title).
/// Its BEL ends the sequence and rings nothing. Kept across chunks: a sequence can come in two.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BellScan {
    #[default]
    Text,
    Escape,
    Osc,
    OscEscape,
}

impl BellScan {
    /// Whether the chunk rings the terminal bell outside OSC sequences.
    pub fn rings(&mut self, data: &[u8]) -> bool {
        if *self == BellScan::Text && !data.contains(&ESC) {
            return data.contains(&BELL);
        }
        let mut rang = false;
        for &byte in data {
            *self = match (*self, byte) {
                (BellScan::Osc, BELL) => BellScan::Text,
                (BellScan::Osc, ESC) => BellScan::OscEscape,
                (BellScan::Osc, _) => BellScan::Osc,
                // `ESC \` ends the sequence; another ESC starts a new one.
                (BellScan::OscEscape, b'\\') => BellScan::Text,
                (BellScan::Escape | BellScan::OscEscape, b']') => BellScan::Osc,
                (_, ESC) => BellScan::Escape,
                (_, BELL) => {
                    rang = true;
                    BellScan::Text
                }
                _ => BellScan::Text,
            };
        }
        rang
    }
}

/// The text after the line that started the agent. What comes before is the shell's: its prompt,
/// and the launch line that it echoes. The echo has the name of the launch script and the quote
/// that ends it, with line breaks in it where the terminal wraps.
fn after_launch(plain: &str) -> &str {
    let (mut compact, mut ends) = (String::new(), Vec::new());
    for (at, c) in plain.char_indices().filter(|(_, c)| !c.is_whitespace()) {
        compact.push(c);
        ends.resize(compact.len(), at + c.len_utf8());
    }
    let echo = compact.rmatch_indices(LAUNCH_SCRIPT).find_map(|(at, _)| {
        let end = at + compact[at..].find(['\'', ':'])?;
        compact[at..=end].ends_with(".sh'").then_some(end)
    });
    echo.map_or(plain, |end| &plain[ends[end]..])
}

/// The last line of the agent with words in it, without escapes and cut for a reason.
pub fn last_line(text: &str) -> Option<String> {
    after_launch(&without_escapes(text))
        .split(['\r', '\n'])
        .map(js_trim)
        .rfind(|line| !line.is_empty())
        .map(quoted)
}

/// The last lines with words in them, for the cause of a failure: no escapes, no secrets Natamux
/// knows, and not the line that started the agent.
pub fn last_output(text: &str) -> Option<String> {
    let plain = without_escapes(text);
    let lines: Vec<&str> = after_launch(&plain)
        .split(['\r', '\n'])
        .map(js_trim)
        .filter(|line| !line.is_empty() && !line.contains(LAUNCH_SCRIPT))
        .collect();
    let last = lines[lines.len().saturating_sub(OUTPUT_LINES)..].join("\n");
    let clean = redact_text(&last).replace(|c: char| c.is_control() && c != '\n', "");
    (!clean.is_empty()).then(|| tail(clean, OUTPUT_UNITS))
}

/// A line cut for a reason.
pub fn quoted(line: &str) -> String {
    line.chars().take(QUOTE_CHARS).collect()
}

/// The last `units` UTF-16 units of the text.
pub fn tail(text: String, units: usize) -> String {
    if utf16_len(&text) <= units {
        return text;
    }
    let mut used = 0;
    let mut start = text.len();
    for (index, c) in text.char_indices().rev() {
        used += c.len_utf16();
        if used > units {
            break;
        }
        start = index;
    }
    text[start..].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_failed_mark_but_not_its_typed_text() {
        let typed = "$Host.UI.RawUI.WindowTitle = 'natamux-agent-failed'";
        assert_eq!(failed_mark_at(typed), None);
        assert_eq!(failed_mark_at("ab\x1b]2;natamux-agent-failed\x07"), Some(2));
        assert_eq!(failed_mark_at("\x1b]0;natamux-agent-failed\x07"), Some(0));
        assert_eq!(failed_mark_at("\x1b]2;natamux-agent-exited\x07"), None);
    }

    #[test]
    fn finds_the_first_failed_mark_among_other_titles() {
        let other = "\x1b]2;zsh\x07é\x1b]1;natamux-agent-failed\x07";
        let mark = "\x1b]0;natamux-agent-failed\x07";
        let text = format!("{other}{mark}\x1b]2;natamux-agent-failed");
        assert_eq!(failed_mark_at(&text), Some(other.len()));
        assert_eq!(failed_mark_at("\x1b]"), None);
        assert_eq!(failed_mark_at("\x1b]2;natamux-agent-fail"), None);
    }

    #[test]
    fn the_last_output_is_three_lines_with_no_escapes_and_no_secrets() {
        let text = ". '/d/agent-launch-T-1.sh'\r\none\r\n\x1b[31mtwo\x1b[0m\r\n\r\n\
                    three ghp_0123456789abcdef\r\nfour\x07\r\n";
        let found = last_output(text).unwrap();
        assert!(found.starts_with("two\nthree "), "{found}");
        assert!(found.ends_with("\nfour"), "{found}");
        assert!(!found.contains("0123456789"), "{found}");

        assert_eq!(last_output(". '/d/agent-launch-T-1.sh'\r\n"), None);
        assert_eq!(last_line("me ~ % . '/d/agent-launch-T-1.sh'\r\n"), None);
        let long = last_output(&"x".repeat(1000)).unwrap();
        assert_eq!(long.len(), OUTPUT_UNITS);
    }

    /// Regression test: the cause of an agent that ended at once had the shell's prompt and the
    /// launch line in it. zsh wraps a long line with a space and a carriage return.
    #[test]
    fn the_last_output_has_no_prompt_and_no_launch_line() {
        for echo in [
            ". '/d/agent-launch-T-1.sh'",
            ". '/d/agent-launch-T-1.sh'\r\nme ~/work\r\n% . '/d/agent-launch-T-1.sh'",
            ". '/d/agent-l \raunch-T-1-2.s\r\nh'",
        ] {
            let text = format!("me ~/work\r\n% {echo}\r\nError: no login\r\n");
            let found = last_output(&text);
            assert_eq!(found.as_deref(), Some("Error: no login"), "{echo}");
            assert_eq!(last_line(&text), found, "{echo}");
        }
        // The shell names the script in an error too: the lines before it are the agent's.
        let text = ". '/d/agent-launch-T-1.sh'\r\none\r\n/d/agent-launch-T-1.sh:1: it's bad\r\n";
        assert_eq!(last_output(text).as_deref(), Some("one"));
    }

    #[test]
    fn reads_the_exit_code_only_from_a_whole_title() {
        for (text, code) in [
            ("\x1b]2;natamux-agent-failed 7\x07$ ", Some(Some(7))),
            ("\x1b]0;natamux-agent-failed -10\x07", Some(Some(-10))),
            ("\x1b]2;natamux-agent-failed 130\x1b\\", Some(Some(130))),
            ("\x1b]2;natamux-agent-failed \x07", Some(None)),
            ("\x1b]2;natamux-agent-failed\x07", Some(None)),
            ("\x1b]2;natamux-agent-failed 1", None),
        ] {
            assert_eq!(failed_code(text, 0), code, "{text:?}");
        }
    }

    /// `not_found_in` as it was: a lower-case copy of each line.
    fn not_found_by_copy(plain: &str, program: &str) -> Option<String> {
        let name = program.rsplit(['\\', '/']).next().unwrap_or(program);
        let mut lines = plain.split(['\r', '\n']).map(js_trim);
        let found = lines.find(|line| {
            let lower = line.to_lowercase();
            NOT_FOUND.iter().any(|words| lower.contains(words)) && line.contains(name)
        });
        found.map(String::from)
    }

    #[test]
    fn finds_the_not_found_line_in_any_case_as_a_lower_case_copy_does() {
        for (text, found) in [
            ("zsh: command not found: claude\r\n$ ", true),
            ("  bash: claude: Command Not Found  \r\n", true),
            ("'claude' IS NOT RECOGNIZED as a command\r\n", true),
            ("sh: 1: claude: not found", true),
            ("fish: Unknown command: claude\r\n", true),
            // Not ASCII: the Kelvin sign is a `k` in lower case, and the line is found as before.
            ("fish: Un\u{212a}nown command: claude → ?\r\n", true),
            ("é: command not found: claude", true),
            ("zsh: command not found: codex\r\n", false),
            ("claude\r\ncommand not found\r\n", false),
            ("claude: not foun", false),
            ("", false),
        ] {
            let line = not_found_in(text, "/usr/local/bin/claude");
            assert_eq!(line, not_found_by_copy(text, "/usr/local/bin/claude"));
            assert_eq!(line.is_some(), found, "{text}");
        }
    }

    // Bytes of Claude Code 2.1.319's first screen and Codex 0.167.0's sign-in screen.
    #[test]
    fn keeps_the_words_that_cursor_moves_put_apart() {
        let claude = "\x1b[2G\x1b[1mChoose\x1b[9Gthe\x1b[13Gtext\x1b[18Gstyle\x1b[22m";
        assert_eq!(without_escapes(claude), " Choose the text style");
        let codex =
            "\x1b[3;26Huse\x1b[3;30HCodex.\x1b[5;1H\x1b[2m> 1. \x1b[22mSign in with ChatGPT";
        assert_eq!(
            without_escapes(codex),
            " use Codex. > 1. Sign in with ChatGPT"
        );
    }

    #[test]
    fn gives_the_last_line_with_words_without_colors() {
        let text = "\x1b[31mError: not authenticated\x1b[0m\r\n  \r\n";
        assert_eq!(last_line(text).as_deref(), Some("Error: not authenticated"));
        assert_eq!(last_line("\r\n \r\n"), None);
        assert_eq!(
            last_line(&"x".repeat(500)).map(|line| line.len()),
            Some(200)
        );
    }

    #[test]
    fn rings_for_a_bell_but_not_for_the_end_of_a_title() {
        let rings = |chunks: &[&str]| {
            let mut scan = BellScan::default();
            chunks.iter().any(|chunk| scan.rings(chunk.as_bytes()))
        };
        assert!(rings(&["Allow? \x07"]));
        assert!(!rings(&["\x1b]2;natamux-agent-failed\x07"]));
        assert!(!rings(&["\x1b]2;natamux-agent-", "failed\x07"]));
        assert!(!rings(&["\x1b", "]0;title\x07"]));
        assert!(!rings(&["\x1b]0;title\x1b\\"]));
        assert!(rings(&["\x1b]0;title\x07", "\x07"]));
        assert!(rings(&["\x1b[31mred\x07"]));
    }
}
