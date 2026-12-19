//! Input that the app's terminal sends by itself: answers to a program's queries (cursor
//! position, device attributes, colours, text area size, modes) and focus reports. Agents such
//! as Copilot CLI and Codex ask again after a resize, so the Mac pane answers the phone hold's
//! resize at once (T-0496 manual test M3). Such input is not the user typing on the Mac.

const ESC: u8 = 0x1b;
const BEL: u8 = 0x07;

/// Whether `data` is only answers and focus reports, and not empty. A user cannot type OSC or
/// DCS, and no key ends a CSI with `c`, `n`, `t` or `y`. Known overlap: Shift+F3 in the xterm
/// encoding (`CSI 1;2R`) reads as a cursor position.
pub fn only_replies(data: &str) -> bool {
    let bytes = data.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        match reply_len(&bytes[at..]) {
            Some(len) => at += len,
            None => return false,
        }
    }
    at > 0
}

/// The length of the answer at the start of `bytes`, or None when it starts with anything else.
fn reply_len(bytes: &[u8]) -> Option<usize> {
    match bytes {
        [ESC, b'[', rest @ ..] => csi_reply(rest).map(|len| len + 2),
        [ESC, b']' | b'P', rest @ ..] => string_end(rest).map(|len| len + 2),
        _ => None,
    }
}

fn csi_reply(bytes: &[u8]) -> Option<usize> {
    let params = bytes
        .iter()
        .take_while(|b| (0x30..=0x3f).contains(*b))
        .count();
    let middle = bytes[params..]
        .iter()
        .take_while(|b| (0x20..=0x2f).contains(*b))
        .count();
    let end = params + middle;
    let last = *bytes.get(end)?;
    let first = bytes.first().copied();
    let ok = match last {
        // Device attributes.
        b'c' => matches!(first, Some(b'?' | b'>')),
        // Cursor position, status, text area size, mode state.
        b'R' | b'n' | b't' | b'y' => true,
        // Kitty keyboard flags; a key in that protocol has no `?`.
        b'u' => first == Some(b'?'),
        // Focus in and out.
        b'I' | b'O' => end == 0,
        _ => false,
    };
    ok.then_some(end + 1)
}

/// OSC and DCS end with BEL or ST (`ESC \`).
fn string_end(bytes: &[u8]) -> Option<usize> {
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            BEL => return Some(at + 1),
            ESC => return (bytes.get(at + 1) == Some(&b'\\')).then_some(at + 2),
            _ => at += 1,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::only_replies;

    #[test]
    fn answers_and_focus_reports_are_replies() {
        for data in [
            "\x1b[12;40R",
            "\x1b[?6c",
            "\x1b[>0;95;0c",
            "\x1b[0n",
            "\x1b[8;17;75t",
            "\x1b[4;340;600t",
            "\x1b[?2004;1$y",
            "\x1b[?0u",
            "\x1b[I",
            "\x1b[O",
            "\x1b]11;rgb:ffff/ffff/ffff\x07",
            "\x1b]10;rgb:0000/0000/0000\x1b\\",
            "\x1bP>|natamux\x1b\\",
            // Several answers in one write.
            "\x1b]11;rgb:1e1e/1e1e/1e1e\x1b\\\x1b[3;1R\x1b[?62c",
        ] {
            assert!(only_replies(data), "{data:?}");
        }
    }

    #[test]
    fn typing_and_keys_are_not_replies() {
        for data in [
            "",
            "a",
            "\r",
            "\x1b",
            "\x1b[A",
            "\x1b[1;5C",
            "\x1b[3~",
            "\x1b[97;5u",
            "\x1b[200~text\x1b[201~",
            "\x1b[<0;10;5M",
            "\x1b[<0;10;5m",
            "\x1b[5c",
            "\x1b[1I",
            // An answer with typing after it.
            "\x1b[3;1Rx",
            // OSC that never ends.
            "\x1b]11;rgb:ffff",
        ] {
            assert!(!only_replies(data), "{data:?}");
        }
    }
}
