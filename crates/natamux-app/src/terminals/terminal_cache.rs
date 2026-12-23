//! Live terminals kept off screen, so showing one again needs no new socket and no history
//! replay (`features/terminals/terminal-cache.ts`). The workspace and the Agents grid share them:
//! Terminal 1 of a task is the same terminal in both. Each hidden terminal keeps its socket and
//! screen, so they are capped.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use gpui::{App, AppContext, Entity, Global, ModifiersChangedEvent, Window};
use natamux_client::TerminalStatus;

use super::remote_terminal::{RemoteTerminal, Target};
use super::terminal_find::TerminalFind;
use crate::app::source::Source;

/// `KEEP_ALIVE_TERMINALS` was 8. A hidden terminal is parked by the daemon, so it costs memory,
/// not parsing or frames: keep as many as 30 agents (T-0210).
pub const KEEP_ALIVE_TERMINALS: usize = 30;
/// `HIDDEN_TERMINAL_TTL_MS`: an idle hidden terminal is freed too.
pub const HIDDEN_TTL_MS: u64 = 20 * 60_000;

/// The views that show cached terminals.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Owner {
    Workspace,
    Agents,
}

/// `terminalKey`.
pub fn terminal_key(task_id: &str, terminal: &str) -> String {
    format!("{task_id}/{terminal}")
}

fn task_of(key: &str) -> &str {
    key.split_once('/').map_or(key, |(task, _)| task)
}

/// What the eviction rule needs of one entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryState {
    pub key: String,
    pub shown: bool,
    /// When it left the screen, in ms.
    pub hidden_at: u64,
    /// Its task is gone, finished or has no workspace: its shell ends once no client is left.
    pub task_ends: bool,
    /// Shown at the last settle.
    pub was_shown: bool,
    /// The daemon closed its shell: it ended with no exit code.
    pub closed: bool,
}

/// The hidden entries to free: those of tasks whose shells end, those hidden longer than the
/// TTL, then the oldest beyond the cap. A shown entry always stays.
pub fn evictions(entries: &[EntryState], now: u64) -> Vec<String> {
    let mut hidden: Vec<&EntryState> = entries.iter().filter(|entry| !entry.shown).collect();
    hidden.sort_by_key(|entry| entry.hidden_at);
    let mut out: Vec<String> = hidden
        .iter()
        .filter(|entry| entry.task_ends || now.saturating_sub(entry.hidden_at) >= HIDDEN_TTL_MS)
        .map(|entry| entry.key.clone())
        .collect();
    let kept: Vec<&&EntryState> = hidden
        .iter()
        .filter(|entry| !out.contains(&entry.key))
        .collect();
    let over = kept.len().saturating_sub(KEEP_ALIVE_TERMINALS);
    out.extend(kept.iter().take(over).map(|entry| entry.key.clone()));
    out
}

/// The entries to free as a view shows them again: the daemon closed their shell, so the name
/// now belongs to a new shell, which a new terminal attaches to (T-0191) once a new list read
/// still has it (T-0211). A shell that ended with an exit code keeps its last screen, and one that
/// stayed on screen waits for `replaced_shells`.
pub fn reshown_closed(entries: &[EntryState]) -> Vec<String> {
    entries
        .iter()
        .filter(|entry| entry.closed && entry.shown && !entry.was_shown)
        .map(|entry| entry.key.clone())
        .collect()
}

/// The names whose ended terminal (no exit code) showed a shell that the daemon's new list gives
/// another id: a new shell took the name while the pane stayed on screen (T-0309). A terminal
/// with no known id, or a name the list lacks, stays: a new socket there would start a shell.
pub fn replaced_shells(
    ended: &[(String, Option<String>)],
    shells: &BTreeMap<String, String>,
) -> Vec<String> {
    ended
        .iter()
        .filter(|(name, shell_id)| {
            let listed = shells.get(name);
            shell_id.is_some() && listed.is_some() && listed != shell_id.as_ref()
        })
        .map(|(name, _)| name.clone())
        .collect()
}

struct Entry {
    terminal: Entity<RemoteTerminal>,
    find: Option<Entity<TerminalFind>>,
    hidden_at: u64,
    shown: bool,
}

#[derive(Default)]
pub struct TerminalCache {
    entries: BTreeMap<String, Entry>,
    claims: BTreeMap<Owner, BTreeSet<String>>,
    /// The tasks whose shells live: listed, not finished, with a workspace (`shellsEnd`).
    live: BTreeSet<String>,
}

impl Global for TerminalCache {}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

impl TerminalCache {
    fn global(cx: &mut App) -> &mut TerminalCache {
        cx.default_global::<TerminalCache>()
    }

    /// The terminal of `key`, made and connected on first use.
    pub fn terminal(
        source: &Arc<Source>,
        task_id: &str,
        name: &str,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<RemoteTerminal> {
        let key = terminal_key(task_id, name);
        if let Some(entry) = Self::global(cx).entries.get(&key) {
            return entry.terminal.clone();
        }
        let target = Target {
            task_id: task_id.into(),
            terminal: name.into(),
        };
        let source = source.clone();
        let terminal = cx.new(|cx| RemoteTerminal::new(source, target, window, cx));
        Self::global(cx).entries.insert(
            key,
            Entry {
                terminal: terminal.clone(),
                find: None,
                hidden_at: now_ms(),
                // Made for a view that shows it.
                shown: true,
            },
        );
        terminal
    }

    /// A modifier key went down or up: the terminals on screen show or drop the link under the
    /// pointer, whatever has the focus.
    pub fn modifiers_changed(event: &ModifiersChangedEvent, window: &mut Window, cx: &mut App) {
        let entries = &Self::global(cx).entries;
        let shown = entries.values().filter(|entry| entry.shown);
        let shown: Vec<Entity<RemoteTerminal>> = shown.map(|it| it.terminal.clone()).collect();
        for terminal in shown {
            let view = terminal.read(cx).view.clone();
            view.update(cx, |view, cx| view.modifiers_changed(event, window, cx));
        }
    }

    /// A cached terminal, if it is on screen or kept.
    pub fn cached(key: &str, cx: &App) -> Option<Entity<RemoteTerminal>> {
        let entry = cx.try_global::<TerminalCache>()?.entries.get(key)?;
        Some(entry.terminal.clone())
    }

    /// The connection state of a cached terminal, if it is cached.
    pub fn status(key: &str, cx: &App) -> Option<TerminalStatus> {
        let entry = cx.try_global::<TerminalCache>()?.entries.get(key)?;
        Some(entry.terminal.read(cx).status().clone())
    }

    pub fn find(key: &str, cx: &App) -> Option<Entity<TerminalFind>> {
        cx.try_global::<TerminalCache>()?
            .entries
            .get(key)?
            .find
            .clone()
    }

    pub fn set_find(key: &str, find: Option<Entity<TerminalFind>>, cx: &mut App) {
        if let Some(entry) = Self::global(cx).entries.get_mut(key) {
            entry.find = find;
        }
    }

    /// The terminals one view shows now. The others leave the screen, give up the shell's
    /// size, and are freed by the rule above.
    pub fn claim(owner: Owner, keys: BTreeSet<String>, cx: &mut App) {
        let cache = Self::global(cx);
        if cache.claims.get(&owner) == Some(&keys) {
            return;
        }
        cache.claims.insert(owner, keys);
        Self::settle(cx);
    }

    /// The terminals `owner` shows now.
    pub fn claimed(owner: Owner, cx: &App) -> BTreeSet<String> {
        cx.try_global::<TerminalCache>()
            .and_then(|cache| cache.claims.get(&owner).cloned())
            .unwrap_or_default()
    }

    /// The task list changed: the terminals of tasks that are gone, finished or have no
    /// workspace are freed once hidden.
    pub fn set_live(live: BTreeSet<String>, cx: &mut App) {
        let cache = Self::global(cx);
        if cache.live == live {
            return;
        }
        cache.live = live;
        Self::settle(cx);
    }

    /// A new list of a task's shells: free its closed terminals whose name a new shell took, so
    /// the next render attaches to that shell.
    pub fn set_shells(task_id: &str, shells: &BTreeMap<String, String>, cx: &mut App) {
        let Some(cache) = cx.try_global::<TerminalCache>() else {
            return;
        };
        let prefix = terminal_key(task_id, "");
        let ended: Vec<(String, Option<String>)> = cache
            .entries
            .iter()
            .filter_map(|(key, entry)| {
                let name = key.strip_prefix(&prefix)?;
                let terminal = entry.terminal.read(cx);
                matches!(terminal.status(), TerminalStatus::Ended { code: None })
                    .then(|| (name.to_string(), terminal.shell_id()))
            })
            .collect();
        for name in replaced_shells(&ended, shells) {
            Self::global(cx)
                .entries
                .remove(&terminal_key(task_id, &name));
        }
    }

    /// A terminal the user closed: its socket goes now.
    pub fn forget(key: &str, cx: &mut App) {
        Self::global(cx).entries.remove(key);
    }

    fn settle(cx: &mut App) {
        let now = now_ms();
        let terminals: Vec<(String, Entity<RemoteTerminal>)> = Self::global(cx)
            .entries
            .iter()
            .map(|(key, entry)| (key.clone(), entry.terminal.clone()))
            .collect();
        let closed: BTreeSet<String> = terminals
            .iter()
            .filter(|(_, terminal)| {
                matches!(
                    terminal.read(cx).status(),
                    TerminalStatus::Ended { code: None }
                )
            })
            .map(|(key, _)| key.clone())
            .collect();
        let cache = Self::global(cx);
        let shown: BTreeSet<String> = cache.claims.values().flatten().cloned().collect();
        // A shown terminal leaves the screen at the last time it was shown.
        for (key, entry) in &mut cache.entries {
            if shown.contains(key) {
                entry.hidden_at = now;
            }
        }
        let states: Vec<EntryState> = cache
            .entries
            .iter()
            .map(|(key, entry)| EntryState {
                key: key.clone(),
                shown: shown.contains(key),
                hidden_at: entry.hidden_at,
                task_ends: !cache.live.contains(task_of(key)),
                was_shown: entry.shown,
                closed: closed.contains(key),
            })
            .collect();
        for (key, entry) in &mut cache.entries {
            entry.shown = shown.contains(key);
        }
        for key in reshown_closed(&states)
            .into_iter()
            .chain(evictions(&states, now))
        {
            cache.entries.remove(&key);
        }
        let terminals: Vec<(Entity<RemoteTerminal>, bool)> = cache
            .entries
            .iter()
            .map(|(key, entry)| (entry.terminal.clone(), shown.contains(key)))
            .collect();
        for (terminal, visible) in terminals {
            terminal.update(cx, |terminal, cx| terminal.set_visible(visible, cx));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(key: &str, shown: bool, hidden_at: u64, task_ends: bool) -> EntryState {
        EntryState {
            key: key.into(),
            shown,
            hidden_at,
            task_ends,
            was_shown: shown,
            closed: false,
        }
    }

    fn reshown(key: &str, was_shown: bool, closed: bool) -> EntryState {
        EntryState {
            was_shown,
            closed,
            ..entry(key, true, 0, false)
        }
    }

    /// T-0191: a stage ran again in a terminal the daemon closed while it was off screen.
    #[test]
    fn frees_a_closed_terminal_that_comes_back_on_screen() {
        let entries = [
            reshown("T-1/10", false, true),
            reshown("T-1/11", true, true),
            reshown("T-1/12", false, false),
            EntryState {
                shown: false,
                ..reshown("T-1/13", false, true)
            },
        ];
        assert_eq!(reshown_closed(&entries), ["T-1/10"]);
    }

    #[test]
    fn keeps_the_newest_30_hidden_terminals() {
        let mut entries: Vec<EntryState> = (0..32)
            .map(|at| entry(&format!("T-{at}/1"), false, at, false))
            .collect();
        entries.push(entry("T-shown/1", true, 0, false));
        assert_eq!(evictions(&entries, 100), ["T-0/1", "T-1/1"]);
    }

    #[test]
    fn frees_a_terminal_hidden_longer_than_20_minutes() {
        let entries = [
            entry("T-1/1", false, 0, false),
            entry("T-2/1", false, HIDDEN_TTL_MS, false),
        ];
        assert_eq!(evictions(&entries, HIDDEN_TTL_MS), ["T-1/1"]);
    }

    #[test]
    fn frees_the_hidden_terminals_of_a_task_whose_shells_end() {
        let entries = [
            entry("T-1/1", false, 50, true),
            entry("T-1/2", true, 50, true),
            entry("T-2/1", false, 50, false),
        ];
        assert_eq!(evictions(&entries, 60), ["T-1/1"]);
    }

    /// T-0185: the wrap-up of a finished task drops the workspace claim, so its ended Terminal 1
    /// goes and Reopen agent gets a new terminal, not the ended one.
    #[gpui::test]
    fn a_dropped_claim_frees_the_terminal_of_a_finished_task(cx: &mut gpui::TestAppContext) {
        crate::app::test_views::init(cx);
        let source = Arc::new(Source::FakeDaemon);
        let window = cx.add_empty_window();
        let first = window.update(|window, cx| {
            let terminal = TerminalCache::terminal(&source, "T-1", "1", window, cx);
            TerminalCache::claim(Owner::Workspace, BTreeSet::from(["T-1/1".to_owned()]), cx);
            TerminalCache::set_live(BTreeSet::new(), cx);
            terminal
        });
        let kept = window.update(|_, cx| TerminalCache::cached("T-1/1", cx).is_some());
        assert!(kept, "a claimed terminal stays");
        window.update(|_, cx| TerminalCache::claim(Owner::Workspace, BTreeSet::new(), cx));
        let freed = window.update(|_, cx| TerminalCache::cached("T-1/1", cx).is_none());
        assert!(freed, "the hidden terminal of a finished task goes");
        let second =
            window.update(|window, cx| TerminalCache::terminal(&source, "T-1", "1", window, cx));
        assert_ne!(first.entity_id(), second.entity_id());
    }

    /// T-0191: Review closed Terminal 10 at its agent's turn end and ran again in a new
    /// Terminal 10. The pane showed the old one, ended, while the new agent worked.
    #[gpui::test]
    fn a_closed_terminal_that_comes_back_is_a_new_one(cx: &mut gpui::TestAppContext) {
        crate::app::test_views::init(cx);
        let source = Arc::new(Source::FakeDaemon);
        let window = cx.add_empty_window();
        let ten = || BTreeSet::from(["T-1/10".to_owned()]);
        let first = window.update(|window, cx| {
            TerminalCache::set_live(BTreeSet::from(["T-1".to_owned()]), cx);
            TerminalCache::claim(Owner::Workspace, ten(), cx);
            TerminalCache::terminal(&source, "T-1", "10", window, cx)
        });
        // The list drops the closed shell before its socket says how it ended.
        window.update(|_, cx| {
            TerminalCache::claim(Owner::Workspace, BTreeSet::new(), cx);
            first.update(cx, |terminal, _| {
                terminal.set_status(TerminalStatus::Ended { code: None });
            });
        });
        let kept = window.update(|_, cx| TerminalCache::cached("T-1/10", cx).is_some());
        assert!(kept, "a hidden terminal of a live task stays");
        let second = window.update(|window, cx| {
            TerminalCache::claim(Owner::Workspace, ten(), cx);
            TerminalCache::terminal(&source, "T-1", "10", window, cx)
        });
        assert_ne!(first.entity_id(), second.entity_id());
    }

    /// A shell that ended with an exit code keeps its last screen when its pane comes back.
    #[gpui::test]
    fn an_exited_terminal_that_comes_back_is_the_same(cx: &mut gpui::TestAppContext) {
        crate::app::test_views::init(cx);
        let source = Arc::new(Source::FakeDaemon);
        let window = cx.add_empty_window();
        let two = || BTreeSet::from(["T-1/2".to_owned()]);
        let first = window.update(|window, cx| {
            TerminalCache::set_live(BTreeSet::from(["T-1".to_owned()]), cx);
            TerminalCache::claim(Owner::Workspace, two(), cx);
            let terminal = TerminalCache::terminal(&source, "T-1", "2", window, cx);
            terminal.update(cx, |terminal, _| {
                terminal.set_status(TerminalStatus::Ended { code: Some(0) });
            });
            TerminalCache::claim(Owner::Workspace, BTreeSet::new(), cx);
            terminal
        });
        let second = window.update(|window, cx| {
            TerminalCache::claim(Owner::Workspace, two(), cx);
            TerminalCache::terminal(&source, "T-1", "2", window, cx)
        });
        assert_eq!(first.entity_id(), second.entity_id());
    }

    #[test]
    fn frees_an_ended_terminal_whose_name_a_new_shell_took() {
        let ended = |name: &str, id: Option<&str>| (name.to_string(), id.map(str::to_string));
        let shells = BTreeMap::from([
            ("11".to_string(), "new".to_string()),
            ("12".to_string(), "same".to_string()),
            ("14".to_string(), "new".to_string()),
        ]);
        let entries = [
            ended("11", Some("old")),
            ended("12", Some("same")),
            ended("13", Some("old")),
            ended("14", None),
        ];
        assert_eq!(replaced_shells(&entries, &shells), ["11"]);
    }

    /// T-0309: a stage ran again in a new Terminal 11 while the pane stayed on screen; it showed
    /// the old one, ended, until the user left the task and came back.
    #[gpui::test]
    fn a_shown_closed_terminal_whose_name_a_new_shell_took_is_a_new_one(
        cx: &mut gpui::TestAppContext,
    ) {
        crate::app::test_views::init(cx);
        let source = Arc::new(Source::FakeDaemon);
        let window = cx.add_empty_window();
        let first = window.update(|window, cx| {
            TerminalCache::set_live(BTreeSet::from(["T-1".to_owned()]), cx);
            TerminalCache::claim(Owner::Workspace, BTreeSet::from(["T-1/11".to_owned()]), cx);
            let terminal = TerminalCache::terminal(&source, "T-1", "11", window, cx);
            terminal.update(cx, |terminal, _| terminal.set_shell_id("old"));
            terminal
        });
        let list = |id: &str| BTreeMap::from([("11".to_string(), id.to_string())]);
        window.update(|_, cx| TerminalCache::set_shells("T-1", &list("new"), cx));
        let kept = window.update(|_, cx| TerminalCache::cached("T-1/11", cx).is_some());
        assert!(kept, "a terminal that runs stays");
        window.update(|_, cx| {
            first.update(cx, |terminal, _| {
                terminal.set_status(TerminalStatus::Ended { code: None });
            });
            TerminalCache::set_shells("T-1", &list("old"), cx);
        });
        let kept = window.update(|_, cx| TerminalCache::cached("T-1/11", cx).is_some());
        assert!(kept, "the list still has its own shell");
        let second = window.update(|window, cx| {
            TerminalCache::set_shells("T-1", &list("new"), cx);
            TerminalCache::terminal(&source, "T-1", "11", window, cx)
        });
        assert_ne!(first.entity_id(), second.entity_id());
    }

    #[test]
    fn keys_name_the_task_and_the_terminal() {
        assert_eq!(terminal_key("T-1", "12"), "T-1/12");
        assert_eq!(task_of("T-1/12"), "T-1");
    }
}
