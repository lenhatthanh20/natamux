//! The selects of the Start a task dialog: each opens a menu of its options at the button. The
//! task branches and the branches of origin fill the branch list, so they sit in folded submenus.
//! Task flow is a segmented control, not a menu.

use std::rc::Rc;

use gpui::{Pixels, Point, WeakEntity};
use ui::{ContextMenu, prelude::*};

use super::super::branches::{
    REMOTE_BRANCH_GROUP, TASK_BRANCH_GROUP, branch_options, remote_loading, remote_options,
};
use super::super::new_workspace_rules::{SourceChoice, base_after_pick, start_branch};
use super::super::new_workspace_view_rules::skill_menu_header;
use super::NewWorkspaceDialog;
use crate::agents::agent_choices::{custom_agents, pick_list};
use crate::agents::limits_rules::{current, picker_note};
use crate::app::clock::now_ms;
use crate::components::icons::icon_path;
use crate::components::menu::{MenuLayer, pick_entry};

/// The selects of the dialog; each opens a menu of its options.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pick {
    Source,
    Skill,
    Project,
    Branch,
    Agent,
}

impl Pick {
    /// The icon of every row of the pick's menu.
    fn icon(self) -> &'static str {
        match self {
            Pick::Source => "file-text",
            Pick::Skill => "sparkles",
            Pick::Project => "folder-git-2",
            Pick::Branch => "git-branch",
            Pick::Agent => "bot",
        }
    }
}

/// The groups of the branch menu that sit in a submenu each.
const FOLDED: [&str; 2] = [TASK_BRANCH_GROUP, REMOTE_BRANCH_GROUP];

#[derive(Clone)]
struct MenuOption {
    group: Option<&'static str>,
    label: String,
    value: String,
    checked: bool,
    /// A separator goes before it ("An agent skill", "No agent, a plain terminal").
    sep: bool,
}

impl NewWorkspaceDialog {
    fn options(&self, pick: Pick, cx: &App) -> Vec<MenuOption> {
        let option = |group, label: String, value: String, checked| MenuOption {
            group,
            label,
            value,
            checked,
            sep: false,
        };
        match pick {
            Pick::Source => {
                let picked = self.choice().key();
                let choices = self.choices();
                choices
                    .iter()
                    .map(|c| MenuOption {
                        sep: *c == SourceChoice::AgentSkill,
                        ..option(None, c.label(), c.key(), c.key() == picked)
                    })
                    .collect()
            }
            Pick::Skill => self
                .skills
                .iter()
                .flat_map(|list| &list.skills)
                .map(|skill| {
                    option(
                        None,
                        skill.name.clone(),
                        skill.name.clone(),
                        skill.name == self.skill,
                    )
                })
                .collect(),
            Pick::Project => {
                let repo = self.repo(cx);
                let board = self.dashboard.read(cx);
                board
                    .data
                    .repos
                    .iter()
                    .map(|each| option(None, each.name.clone(), each.id.clone(), each.id == repo))
                    .collect()
            }
            Pick::Branch => {
                let Some(list) = &self.branches else {
                    return Vec::new();
                };
                let start = start_branch(Some(list));
                let shown = if self.base.is_empty() {
                    start.clone()
                } else {
                    Some(self.base.clone())
                };
                let last = self.last_base(cx);
                let remote = self.remote_branches.as_deref().unwrap_or_default();
                branch_options(
                    &list.branches,
                    list.current.as_deref(),
                    last.as_deref(),
                    start.as_deref(),
                )
                .into_iter()
                .chain(remote_options(remote, &list.branches))
                .map(|each| {
                    let checked = Some(&each.value) == shown.as_ref();
                    option(Some(each.group), each.label, each.value, checked)
                })
                .collect()
            }
            Pick::Agent => {
                let limits = current(&self.dashboard.read(cx).data.limits, now_ms());
                let own: Vec<(String, String)> = custom_agents()
                    .into_iter()
                    .map(|agent| (agent.id.clone(), agent.id))
                    .collect();
                let mut list: Vec<MenuOption> = [("Custom", own), ("Built-in", pick_list(&[]))]
                    .into_iter()
                    .flat_map(|(group, agents)| {
                        agents
                            .into_iter()
                            .map(move |(id, label)| (group, id, label))
                    })
                    .map(|(group, id, label)| {
                        let label = match picker_note(&id, &limits) {
                            Some(note) => format!("{label} · {note}"),
                            None => label,
                        };
                        let checked = id == self.agent;
                        option(Some(group), label, id, checked)
                    })
                    .collect();
                list.push(MenuOption {
                    sep: true,
                    ..option(
                        None,
                        "No agent, a plain terminal".into(),
                        String::new(),
                        self.agent.is_empty(),
                    )
                });
                list
            }
        }
    }

    pub(super) fn open_menu(
        &mut self,
        pick: Pick,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let options = self.options(pick, cx);
        let loading = (pick == Pick::Branch)
            .then(|| remote_loading(self.remote_branches.as_deref()))
            .flatten();
        let header = (pick == Pick::Skill).then(|| skill_menu_header(&self.agent));
        let this = cx.weak_entity();
        let menu = ContextMenu::build(window, cx, move |menu, _, _| {
            let (folded, options): (Vec<_>, Vec<_>) = options
                .into_iter()
                .partition(|each| each.group.is_some_and(|group| FOLDED.contains(&group)));
            let menu = match header {
                Some(header) => menu.header(header),
                None => menu,
            };
            let mut menu = add_options(menu, options, &this, pick);
            if !folded.is_empty() {
                menu = menu.separator();
            }
            // Task and remote branches fill the list, so they are folded away.
            for group in FOLDED {
                let shown: Vec<MenuOption> = folded
                    .iter()
                    .filter(|each| each.group == Some(group))
                    .map(|each| MenuOption {
                        group: None,
                        ..each.clone()
                    })
                    .collect();
                if shown.is_empty() {
                    continue;
                }
                let this = this.clone();
                let shown = Rc::new(shown);
                let icon = icon_path(pick.icon());
                menu = menu.submenu_with_icon(group, icon, move |menu, _, _| {
                    add_options(menu, (*shown).clone(), &this, pick)
                });
            }
            if let Some(loading) = loading {
                menu = menu.label(loading);
            }
            menu
        });
        MenuLayer::open(menu, position, window, cx);
    }

    /// The Branch from menu at `position`, for the shot of its submenus.
    pub fn open_branch_menu(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_menu(Pick::Branch, position, window, cx);
    }

    fn pick(&mut self, pick: Pick, value: String, _: &mut Window, cx: &mut Context<Self>) {
        match pick {
            Pick::Source => self.picked_source = value,
            Pick::Skill => self.skill = value,
            Pick::Project => {
                self.picked_repo = value;
                self.base.clear();
                // The other project's agents may not have the picked skill.
                self.skill.clear();
                self.read_repo(cx);
            }
            Pick::Branch => {
                let start = start_branch(self.branches.as_ref());
                self.base = base_after_pick(&value, start.as_deref());
            }
            Pick::Agent => self.agent = value,
        }
        cx.notify();
    }
}

fn add_options(
    mut menu: ContextMenu,
    options: Vec<MenuOption>,
    this: &WeakEntity<NewWorkspaceDialog>,
    pick: Pick,
) -> ContextMenu {
    let mut group = None;
    for option in options {
        if option.sep {
            menu = menu.separator();
        }
        if option.group != group {
            if let Some(title) = option.group {
                menu = menu.header(title);
            }
            group = option.group;
        }
        let this = this.clone();
        let value = option.value;
        let entry = pick_entry(option.label, pick.icon(), option.checked);
        menu = menu.item(entry.handler(move |window, cx| {
            let value = value.clone();
            this.update(cx, |this, cx| this.pick(pick, value, window, cx))
                .ok();
        }));
    }
    menu
}
