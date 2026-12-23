//! The security state the app shows (`GET /security`): read at connect and on
//! `security.changed`, and saved by Settings > Security (`PUT /security`).

use std::time::Duration;

use natamux_proto::projects::security::SecurityView;
use serde_json::Value;
use ui::prelude::*;

use super::super::Dashboard;
use crate::app::dashboard_data::Part;
use crate::components::toast_rules::ToastTone;

/// How long after a failed read the next one starts.
const RETRY: Duration = Duration::from_secs(5);

impl Dashboard {
    /// Reads until an answer comes. A newer read takes the place of the one before.
    pub fn read_security(&mut self, cx: &mut Context<Self>) {
        let Some(source) = self.source.clone() else {
            return;
        };
        self._security_read = Some(cx.spawn(async move |this, cx| {
            loop {
                let answer = source.security().await;
                let failed = answer.is_err();
                let told = this.update(cx, |this, cx| match answer {
                    Ok(view) => this.use_security(view, cx),
                    Err(_) => this.forget_security(cx),
                });
                if !failed || told.is_err() {
                    return;
                }
                cx.background_executor().timer(RETRY).await;
            }
        }));
    }

    /// The user's notify command must not run: in Strict mode, and while the mode is not known.
    pub fn notify_command_off(&self) -> bool {
        !self.data.security_read || self.data.security.strict
    }

    /// The views keep what they show, but what is off in Strict mode is off until the next read.
    fn forget_security(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.data.security_read) {
            self.touch_view(cx);
        }
    }

    fn use_security(&mut self, view: SecurityView, cx: &mut Context<Self>) {
        let first = !std::mem::replace(&mut self.data.security_read, true);
        if first || self.data.security != view {
            let warned = view.warning.is_some() && self.data.security.warning.is_none();
            if let Some(text) = view.warning.clone().filter(|_| warned) {
                self.toast(&text, ToastTone::Error, None, cx);
            }
            self.data.security = view;
            self.data.gens.bump(Part::Security);
            self.touch_view(cx);
        }
    }

    /// A save of Settings > Security; a refusal shows the daemon's words.
    pub fn save_security(&mut self, body: Value, cx: &mut Context<Self>) {
        let Some(source) = self.source.clone() else {
            return;
        };
        let answer = source.save_security(body);
        cx.spawn(async move |this, cx| {
            let saved = answer.await;
            this.update(cx, |this, cx| match saved {
                Ok(view) => this.use_security(view, cx),
                Err(error) => this.toast(&error.to_string(), ToastTone::Error, None, cx),
            })
            .ok();
        })
        .detach();
    }
}
