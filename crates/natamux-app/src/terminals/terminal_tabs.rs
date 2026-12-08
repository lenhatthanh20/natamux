//! The order and names of the terminal tabs.

use std::collections::BTreeSet;

use natamux_proto::stages::terminal_lane::free_terminal;
use natamux_proto::terminals::list::TerminalList;

// A name that is no number sorts last, by its text.
fn number_order(name: &str) -> (u64, &str) {
    (name.parse().unwrap_or(u64::MAX), name)
}

/// The terminals to show as tabs: the first one always, the open ones, and the ones just added.
pub fn terminal_names(open: &[String], added: &[String]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for name in std::iter::once(&"1".to_string()).chain(open).chain(added) {
        if !names.contains(name) {
            names.push(name.clone());
        }
    }
    names.sort_by(|a, b| number_order(a).cmp(&number_order(b)));
    names
}

/// The name of a terminal the user adds: free in the grid, and no stage of the task may use it
/// (`list.reserved`). A terminal that still closes keeps its name too, in `list` or in `closing`
/// (closed here, the daemon has not answered): the close would end the new terminal's shell.
pub fn next_terminal_name(
    names: &[String],
    list: Option<&TerminalList>,
    closing: &BTreeSet<String>,
) -> String {
    let listed = list.map(|list| list.closing.as_slice()).unwrap_or_default();
    let taken: Vec<String> = names.iter().chain(listed).chain(closing).cloned().collect();
    let reserved = list
        .map(|list| list.reserved.as_slice())
        .unwrap_or_default();
    free_terminal(&taken, reserved)
}

/// The agent shells that the list of open terminals does not have: the daemon opened them after
/// the list was read, as it does for each stage of a group that starts.
pub fn unlisted_shells(open: &[String], agent_shells: &[String]) -> Vec<String> {
    agent_shells
        .iter()
        .filter(|name| !open.contains(name))
        .cloned()
        .collect()
}

/// The panes of the grid without the shells the daemon closes at their agent's turn end (T-0234).
/// Kept, such a shell put a new stage terminal in its place first, and Claude Code printed its
/// prompt again when the shell closed and the new pane changed width. Terminal 1 always stays.
pub fn without_closing(names: Vec<String>, closing: &[String]) -> Vec<String> {
    names
        .into_iter()
        .filter(|name| name == "1" || !closing.contains(name))
        .collect()
}

/// The shown shells that only the list says are open: not Terminal 1, which starts on attach,
/// not one coming back (`restoring`), which starts on attach too, and with no cached terminal.
/// The list may be older than a close by the daemon, and a new terminal for such a name would
/// start a new shell under it (T-0211).
pub fn unconfirmed_shells(
    list: &TerminalList,
    visible: &[String],
    cached: impl Fn(&str) -> bool,
) -> Vec<String> {
    visible
        .iter()
        .filter(|name| {
            name.as_str() != "1"
                && list.terminals.contains(name)
                && !list.restoring.contains_key(name.as_str())
                && !cached(name)
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn always_has_the_first_terminal_in_number_order_without_repeats() {
        assert_eq!(terminal_names(&[], &[]), ["1"]);
        assert_eq!(
            terminal_names(&names(&["10", "2"]), &names(&["2", "3"])),
            ["1", "2", "3", "10"]
        );
    }

    #[test]
    fn takes_the_lowest_free_number() {
        assert_eq!(
            next_terminal_name(&names(&["1"]), None, &BTreeSet::new()),
            "2"
        );
        assert_eq!(
            next_terminal_name(&names(&["1", "10", "2"]), None, &BTreeSet::new()),
            "3"
        );
    }

    #[test]
    fn does_not_take_a_name_that_a_stage_shell_or_an_added_shell_has() {
        // Shell 3 is a stage shell, Shell 2 was added by hand.
        let all = terminal_names(&names(&["1", "3"]), &names(&["2"]));
        assert_eq!(next_terminal_name(&all, None, &BTreeSet::new()), "4");
    }

    #[test]
    fn does_not_take_a_name_a_stage_may_use_later() {
        // T-0419: ci-cd-watch runs in 13 next; a hand terminal there got its prompt.
        let list = TerminalList {
            reserved: names(&["1", "2", "12", "13"]),
            ..TerminalList::default()
        };
        let open = names(&["1", "12"]);
        assert_eq!(
            next_terminal_name(&open, Some(&list), &BTreeSet::new()),
            "3"
        );
    }

    #[test]
    fn does_not_take_the_name_of_a_terminal_that_still_closes() {
        // T-0421: Terminal 2 closed and New terminal at once gave 2 again; the close in flight
        // then ended the new terminal's shell.
        let list = TerminalList {
            closing: names(&["3"]),
            ..TerminalList::default()
        };
        let closing = BTreeSet::from(["2".to_string()]);
        assert_eq!(
            next_terminal_name(&names(&["1"]), Some(&list), &closing),
            "4"
        );
    }

    #[test]
    fn gives_the_agent_shells_that_the_open_list_does_not_have() {
        assert_eq!(unlisted_shells(&names(&["1"]), &names(&["1", "2"])), ["2"]);
        assert!(unlisted_shells(&names(&["1", "2"]), &names(&["2"])).is_empty());
        assert!(unlisted_shells(&names(&["1"]), &[]).is_empty());
    }

    #[test]
    fn leaves_out_the_shells_that_close_at_the_turn_end_but_never_the_first() {
        // T-0233: Cursor in Terminal 10 ended its stage, Claude Code started in Terminal 11.
        let all = names(&["1", "10", "11"]);
        assert_eq!(without_closing(all.clone(), &names(&["10"])), ["1", "11"]);
        assert_eq!(without_closing(all.clone(), &names(&["1"])), all);
        assert_eq!(without_closing(all.clone(), &[]), all);
    }

    #[test]
    fn a_listed_shell_with_no_cached_terminal_is_unconfirmed() {
        // T-0211: the daemon closed Shell 8 after the list was read. Shell 2 comes back after a
        // restart and Shell 3 was added by hand: both start on attach.
        let list = TerminalList {
            terminals: names(&["1", "2", "8"]),
            restoring: [("2".to_string(), None)].into_iter().collect(),
            ..TerminalList::default()
        };
        let visible = names(&["1", "2", "3", "8"]);
        assert_eq!(unconfirmed_shells(&list, &visible, |_| false), ["8"]);
        assert!(unconfirmed_shells(&list, &visible, |name| name == "8").is_empty());
        assert!(unconfirmed_shells(&list, &names(&["1", "2"]), |_| false).is_empty());
    }
}
