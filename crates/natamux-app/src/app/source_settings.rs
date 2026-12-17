//! The settings write of screen 5 and the custom agents, from the daemon or the fake. The read
//! of a project's settings is `load_settings`.

use natamux_client::Answer;
use natamux_proto::agents::custom::CustomAgent;
use natamux_proto::projects::mobile::{MobileDevices, MobilePairing, MobileStatus};
use natamux_proto::projects::repo::SavedSettings;
use natamux_proto::projects::security::SecurityView;
use serde_json::{Map, Value};

use super::Source;

impl Source {
    /// `PUT /repos/:id/settings`. `version` is what the read answered; the daemon refuses an
    /// old one with 409.
    pub fn save_settings(
        &self,
        repo_id: &str,
        raw: Map<String, Value>,
        version: Option<String>,
    ) -> Answer<SavedSettings> {
        let (fake_raw, fake_version) = (raw.clone(), version.clone());
        self.ask(
            |c| c.save_settings(repo_id, raw, version),
            |f| f.save_settings(repo_id, fake_raw, fake_version),
        )
    }

    /// `GET /custom-agents`.
    pub fn custom_agents(&self) -> Answer<Vec<CustomAgent>> {
        self.ask(|c| c.custom_agents(), |f| f.custom_agents())
    }

    /// `PUT /custom-agents`: the whole list; the daemon answers the saved one.
    pub fn save_custom_agents(&self, list: Vec<CustomAgent>) -> Answer<Vec<CustomAgent>> {
        let fake = list.clone();
        self.ask(
            |c| c.save_custom_agents(list),
            |f| f.save_custom_agents(fake),
        )
    }

    /// `GET /security`.
    pub fn security(&self) -> Answer<SecurityView> {
        self.ask(|c| c.security(), |f| f.security())
    }

    /// `PUT /security`: the body is the shape of `security.json`.
    pub fn save_security(&self, body: Value) -> Answer<SecurityView> {
        let fake = body.clone();
        self.ask(|c| c.save_security(body), |f| f.save_security(&fake))
    }

    /// `GET /mobile`.
    pub fn mobile(&self) -> Answer<MobileStatus> {
        self.ask(|c| c.mobile(), |f| f.mobile())
    }

    /// `PUT /mobile`: any of `on`, `port`, `hosts`.
    pub fn save_mobile(&self, body: Value) -> Answer<MobileStatus> {
        let fake = body.clone();
        self.ask(|c| c.save_mobile(body), |f| f.save_mobile(&fake))
    }

    /// `POST /mobile/pairing`.
    pub fn new_pairing(&self) -> Answer<MobilePairing> {
        self.ask(|c| c.new_pairing(), |f| f.new_pairing())
    }

    /// `GET /mobile/devices`.
    pub fn mobile_devices(&self) -> Answer<MobileDevices> {
        self.ask(|c| c.mobile_devices(), |f| f.mobile_devices())
    }

    /// `DELETE /mobile/devices/:id`.
    pub fn revoke_mobile_device(&self, id: &str) -> Answer<()> {
        self.ask(
            |c| c.revoke_mobile_device(id),
            |f| f.revoke_mobile_device(id),
        )
    }
}
