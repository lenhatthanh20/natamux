//! The fake's phone page (`/mobile`), with the daemon's rules: the port range, the host check,
//! Strict refuses `on`, a pairing code needs the page on. "Running" is on and not Strict, as the
//! daemon's listener.

use std::time::{Duration, UNIX_EPOCH};

use natamux_client::ClientError;
use natamux_proto::projects::mobile::{MobileDevice, MobileDevices, MobilePairing, MobileStatus};
use serde_json::Value;

use super::{Answer, FakeDaemon, NOW};
use crate::app::clock;

/// The code of every fake pairing, so a shot shows the same code each run.
pub const FAKE_CODE: &str = "K7PX3MQ9DA";
const VALID_FOR_MS: u64 = 300_000;

#[derive(Clone, Debug)]
pub struct MobileState {
    on: bool,
    port: u16,
    hosts: Vec<String>,
    devices: Vec<MobileDevice>,
}

impl Default for MobileState {
    fn default() -> Self {
        MobileState {
            on: false,
            port: 4318,
            hosts: Vec::new(),
            devices: Vec::new(),
        }
    }
}

fn device(id: &str, name: &str, created_at: &str) -> MobileDevice {
    MobileDevice {
        id: id.into(),
        name: name.into(),
        created_at: created_at.into(),
        last_seen: NOW.into(),
    }
}

/// The daemon's `host_ok`.
fn host_ok(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 253
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'.' || byte == b'-')
}

fn error(status: u16, message: &str) -> ClientError {
    ClientError::Status {
        status,
        message: message.into(),
    }
}

/// The settings a PUT body asks for, on top of `current`, as the daemon's `merged`.
fn merged(mut next: MobileState, body: &Value) -> Result<MobileState, ClientError> {
    let invalid = |message: &str| error(400, message);
    if !body.is_object() {
        return Err(invalid("Send the settings as a JSON object"));
    }
    if let Some(on) = body.get("on") {
        next.on = on
            .as_bool()
            .ok_or_else(|| invalid("on must be true or false"))?;
    }
    if let Some(port) = body.get("port") {
        next.port = port
            .as_u64()
            .and_then(|port| u16::try_from(port).ok())
            .filter(|port| *port >= 1024)
            .ok_or_else(|| invalid("port must be 1024 to 65535"))?;
    }
    if let Some(hosts) = body.get("hosts") {
        let list = hosts
            .as_array()
            .ok_or_else(|| invalid("hosts must be a list of names"))?;
        let mut names = Vec::new();
        for host in list {
            let name = host.as_str().filter(|name| host_ok(name));
            let name = name.ok_or_else(|| invalid("a host is not a plain name"))?;
            names.push(name.to_ascii_lowercase());
        }
        next.hosts = names;
    }
    Ok(next)
}

impl FakeDaemon {
    fn strict(&self) -> bool {
        self.security().is_ok_and(|view| view.strict)
    }

    fn mobile_status(&self, state: &MobileState) -> MobileStatus {
        MobileStatus {
            on: state.on,
            port: state.port,
            hosts: state.hosts.clone(),
            running: state.on && !self.strict(),
            devices: state.devices.len(),
        }
    }

    /// The shots: on, one host, two phones.
    pub fn use_mobile_fixture(&self) {
        self.data().mobile = MobileState {
            on: true,
            hosts: vec!["mac.tail1234.ts.net".into()],
            devices: vec![
                device("d1", "iPhone 16", "2026-10-15T08:12:00.000Z"),
                device("d2", "Pixel 9", "2026-10-21T18:40:00.000Z"),
            ],
            ..MobileState::default()
        };
    }

    /// A phone redeems the code (tests).
    #[cfg(test)]
    pub fn pair_phone(&self, name: &str) {
        let mut data = self.data();
        let id = format!("d{}", data.mobile.devices.len() + 1);
        data.mobile.devices.push(device(&id, name, NOW));
    }

    pub fn mobile(&self) -> Answer<MobileStatus> {
        let state = self.data().mobile.clone();
        Ok(self.mobile_status(&state))
    }

    pub fn save_mobile(&self, body: &Value) -> Answer<MobileStatus> {
        let current = self.data().mobile.clone();
        let next = merged(current, body)?;
        if body.get("on") == Some(&Value::Bool(true)) && self.strict() {
            return Err(error(
                403,
                "Strict mode keeps task data on the Mac: the phone page cannot be turned on.",
            ));
        }
        self.data().mobile = next.clone();
        Ok(self.mobile_status(&next))
    }

    pub fn new_pairing(&self) -> Answer<MobilePairing> {
        if !self.data().mobile.on {
            return Err(error(409, "Turn mobile on first: natamux mobile on"));
        }
        let now = u64::try_from(clock::now_ms()).unwrap_or(0);
        let ends = UNIX_EPOCH + Duration::from_millis(now + VALID_FOR_MS);
        Ok(MobilePairing {
            code: FAKE_CODE.into(),
            ends_at: natamux_core::js::iso_string(ends),
        })
    }

    pub fn mobile_devices(&self) -> Answer<MobileDevices> {
        Ok(MobileDevices {
            devices: self.data().mobile.devices.clone(),
        })
    }

    pub fn revoke_mobile_device(&self, id: &str) -> Answer<()> {
        let devices = &mut self.data().mobile.devices;
        let before = devices.len();
        devices.retain(|device| device.id != id);
        if devices.len() == before {
            return Err(error(404, "No such device."));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn turns_on_and_off_and_checks_the_port_and_hosts() {
        let fake = FakeDaemon::default();
        fake.use_security_fixture("personal");
        let start = fake.mobile().unwrap();
        assert!(!start.on && !start.running && start.port == 4318);
        let on = fake.save_mobile(&json!({ "on": true })).unwrap();
        assert!(on.on && on.running);
        let port = fake.save_mobile(&json!({ "port": 4400 })).unwrap();
        assert_eq!(port.port, 4400);
        assert!(fake.save_mobile(&json!({ "port": 80 })).is_err());
        let hosts = json!({ "hosts": ["Mac.Tail1234.ts.net", "other"] });
        assert_eq!(
            fake.save_mobile(&hosts).unwrap().hosts,
            vec!["mac.tail1234.ts.net", "other"]
        );
        let Err(ClientError::Status { status, .. }) =
            fake.save_mobile(&json!({ "hosts": ["a/b"] }))
        else {
            panic!("a/b is not a plain name");
        };
        assert_eq!(status, 400);
        assert_eq!(
            fake.mobile().unwrap().hosts.len(),
            2,
            "a refused save keeps the state"
        );
        let off = fake.save_mobile(&json!({ "on": false })).unwrap();
        assert!(!off.on && !off.running);
    }

    #[test]
    fn strict_refuses_on_and_stops_the_page() {
        let fake = FakeDaemon::default();
        fake.use_security_fixture("personal");
        fake.save_mobile(&json!({ "on": true })).unwrap();
        fake.use_security_fixture("strict");
        assert!(!fake.mobile().unwrap().running);
        let Err(ClientError::Status { status, .. }) = fake.save_mobile(&json!({ "on": true }))
        else {
            panic!("Strict refuses on");
        };
        assert_eq!(status, 403);
        assert!(fake.save_mobile(&json!({ "port": 4400 })).is_ok());
    }

    #[test]
    fn pairing_needs_the_page_on_and_revoke_removes_a_phone() {
        let fake = FakeDaemon::default();
        fake.use_security_fixture("personal");
        let Err(ClientError::Status { status, .. }) = fake.new_pairing() else {
            panic!("pairing while off");
        };
        assert_eq!(status, 409);
        fake.save_mobile(&json!({ "on": true })).unwrap();
        let code = fake.new_pairing().unwrap();
        assert_eq!(code.code.len(), 10);
        fake.pair_phone("Phone");
        assert_eq!(fake.mobile().unwrap().devices, 1);
        fake.revoke_mobile_device("d1").unwrap();
        assert!(fake.mobile_devices().unwrap().devices.is_empty());
        assert!(fake.revoke_mobile_device("d1").is_err());
    }
}
