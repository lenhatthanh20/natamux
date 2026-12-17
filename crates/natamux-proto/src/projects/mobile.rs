//! The daemon's phone page routes (`/mobile`): its settings and state, a pairing code and the
//! paired phones. The daemon token only; an agent token is refused.

use serde::{Deserialize, Serialize};

/// `GET /mobile` and the answer of `PUT /mobile`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MobileStatus {
    pub on: bool,
    pub port: u16,
    #[serde(default)]
    pub hosts: Vec<String>,
    /// The listener is up; `on` can be true while it is not (a port in use).
    #[serde(default)]
    pub running: bool,
    /// The number of paired phones.
    #[serde(default)]
    pub devices: usize,
}

/// `POST /mobile/pairing`: a one-use code and its end time (ISO 8601, UTC).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MobilePairing {
    pub code: String,
    pub ends_at: String,
}

/// One paired phone of `GET /mobile/devices`. Times are ISO 8601, UTC.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MobileDevice {
    pub id: String,
    pub name: String,
    pub created_at: String,
    pub last_seen: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MobileDevices {
    #[serde(default)]
    pub devices: Vec<MobileDevice>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_daemon_answers() {
        let status: MobileStatus = serde_json::from_str(
            r#"{"on":true,"port":4318,"hosts":["a.ts.net"],"running":true,"devices":2}"#,
        )
        .unwrap();
        assert!(status.on && status.running);
        assert_eq!((status.port, status.devices), (4318, 2));
        let code: MobilePairing =
            serde_json::from_str(r#"{"code":"ABCDEFGH23","endsAt":"2026-12-15T10:00:00.000Z"}"#)
                .unwrap();
        assert_eq!(code.ends_at, "2026-12-15T10:00:00.000Z");
        let list: MobileDevices = serde_json::from_str(
            r#"{"devices":[{"id":"d1","name":"Phone","createdAt":"t1","lastSeen":"t2"}]}"#,
        )
        .unwrap();
        assert_eq!(list.devices[0].last_seen, "t2");
    }
}
