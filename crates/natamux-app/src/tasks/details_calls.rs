//! The panel's calls to the daemon. Every action button is off while one runs (`busy`), so a
//! double click sends one request; the stage settings and Resume have their own busy marks.

use natamux_client::ClientError;
use natamux_proto::agents::start::StartAgentInput;
use natamux_proto::events::task_event::TaskEventInput;
use natamux_proto::stages::actions::{StageAction, StageActionInput};
use natamux_proto::tasks::task::Task;
use ui::prelude::*;

use super::DetailsPanel;
use super::run::failure_of;
use crate::app::dashboard::Dashboard;
use crate::tasks::details_commands::{PanelCommand, StageToggle};
use crate::tasks::details_rules::command_runs;

type Written<T> = gpui::Task<Result<T, ClientError>>;

impl DetailsPanel {
    pub(super) fn busy(&self) -> bool {
        self.shown.as_ref().is_some_and(|shown| shown.busy)
    }

    /// The call of `command` runs now: its button spins.
    pub(super) fn runs(&self, command: &PanelCommand) -> bool {
        self.shown
            .as_ref()
            .is_some_and(|shown| command_runs(shown.busy, shown.running.as_ref(), command))
    }

    /// Runs one call unless one is on its way, keeps the buttons off until it answers, then runs
    /// `done` when it worked.
    pub(super) fn busy_call<T: 'static>(
        &mut self,
        cx: &mut Context<Self>,
        call: impl FnOnce(&mut Dashboard, &mut Context<Dashboard>) -> Written<T>,
        done: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
    ) {
        if self.busy() {
            return;
        }
        let Some(shown) = self.shown.as_mut() else {
            return;
        };
        shown.busy = true;
        let id = shown.task_id.clone();
        let written = self.dashboard.update(cx, call);
        cx.notify();
        cx.spawn(async move |panel, cx| {
            let worked = written.await.is_ok();
            panel
                .update(cx, |panel, cx| {
                    if let Some(shown) = panel.shown.as_mut().filter(|s| s.task_id == id) {
                        shown.busy = false;
                    }
                    if worked {
                        done(panel, cx);
                    }
                    cx.notify();
                })
                .ok();
        })
        .detach();
    }

    pub(super) fn act(
        &mut self,
        task: &Task,
        action: StageAction,
        stage: String,
        cx: &mut Context<Self>,
    ) {
        let input = StageActionInput {
            action,
            stage: Some(stage),
            to: None,
            reason: None,
        };
        let id = task.id.clone();
        self.busy_call(
            cx,
            move |dashboard, cx| dashboard.stage_action(&id, input, failure_of(action), cx),
            |_, _| {},
        );
    }

    /// Start agent, Restart agent and the card's picker: the workspace opens on the agent. The
    /// pick on a card is used up once an agent started; a refused start keeps it.
    pub(super) fn start_agent(
        &mut self,
        task: &Task,
        input: StartAgentInput,
        cx: &mut Context<Self>,
    ) {
        let (id, opened) = (task.id.clone(), task.id.clone());
        self.busy_call(
            cx,
            move |dashboard, cx| dashboard.start_agent(&id, input, cx),
            move |panel, cx| {
                panel.forget_pick(&opened);
                panel.dashboard.update(cx, |d, cx| d.open(&opened, cx));
            },
        );
    }

    fn forget_pick(&mut self, task_id: &str) {
        if let Some(shown) = self.shown.as_mut().filter(|s| s.task_id == task_id) {
            shown.agent = None;
        } else if let Some(kept) = self.cache.get_mut(task_id) {
            // Another task shows by now.
            kept.agent = None;
        }
    }

    pub(super) fn toggle(
        &mut self,
        task: &Task,
        kind: StageToggle,
        stage: String,
        on: bool,
        cx: &mut Context<Self>,
    ) {
        let key = format!("{kind:?}:{stage}");
        let Some(shown) = self.shown.as_mut() else {
            return;
        };
        if !shown.toggling.insert(key.clone()) {
            return;
        }
        let id = task.id.clone();
        let written = self.dashboard.update(cx, |dashboard, cx| {
            dashboard.set_stage_toggle(&id, kind, &stage, on, cx)
        });
        cx.spawn(async move |panel, cx| {
            written.await.ok();
            panel
                .update(cx, |panel, cx| {
                    if let Some(shown) = panel.shown.as_mut().filter(|s| s.task_id == id) {
                        shown.toggling.remove(&key);
                        cx.notify();
                    }
                })
                .ok();
        })
        .detach();
    }

    /// The event names the stage: with none, the daemon refuses it when more than one stage of a
    /// group waits, as after a restart that cut them all.
    pub(super) fn resume(&mut self, task: &Task, stage: String, cx: &mut Context<Self>) {
        let Some(shown) = self.shown.as_mut().filter(|shown| !shown.resuming) else {
            return;
        };
        shown.resuming = true;
        let id = task.id.clone();
        let mut input = TaskEventInput::human("agent.resumed");
        input.payload.insert("stage".into(), stage.into());
        let written = self
            .dashboard
            .update(cx, |d, cx| d.send_input(&id, input, cx));
        cx.spawn(async move |panel, cx| {
            written.await.ok();
            panel
                .update(cx, |panel, cx| {
                    if let Some(shown) = panel.shown.as_mut().filter(|s| s.task_id == id) {
                        shown.resuming = false;
                        cx.notify();
                    }
                })
                .ok();
        })
        .detach();
    }
}
