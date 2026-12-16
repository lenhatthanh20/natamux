//! `natamux mobile`: the phone page of the daemon. Status, on and off, a pairing code, the paired
//! phones. Built on the main API with the daemon token.

use natamux_client::Method;
use serde_json::{Value, json};

use crate::args::Parsed;
use crate::daemon::{DaemonClient, Transport};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MobileAction {
    Status,
    On {
        port: Option<u16>,
        hosts: Vec<String>,
    },
    Off,
    Pair,
    Devices,
    Revoke(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MobileCommand {
    pub action: MobileAction,
    pub json: bool,
}

/// `words`: what follows `mobile`.
pub fn parse(words: &[String], values: &Parsed, json: bool) -> Result<MobileCommand, String> {
    let extra = |from: usize| match words.get(from..).filter(|rest| !rest.is_empty()) {
        Some(rest) => Err(format!("Unexpected argument: {}", rest.join(" "))),
        None => Ok(()),
    };
    let action = match words.first().map(String::as_str) {
        None => MobileAction::Status,
        Some("on") => {
            extra(1)?;
            let port = match values.text("port") {
                None => None,
                Some(text) => Some(
                    text.parse::<u16>()
                        .map_err(|_| format!("\"{text}\" is not a port number"))?,
                ),
            };
            let hosts = values
                .texts("host")
                .map(<[String]>::to_vec)
                .unwrap_or_default();
            MobileAction::On { port, hosts }
        }
        Some("off") => {
            extra(1)?;
            MobileAction::Off
        }
        Some("pair") => {
            extra(1)?;
            MobileAction::Pair
        }
        Some("devices") => {
            extra(1)?;
            MobileAction::Devices
        }
        Some("revoke") => {
            extra(2)?;
            let Some(id) = words.get(1) else {
                return Err("Give the device id: natamux mobile revoke <id>".into());
            };
            MobileAction::Revoke(id.clone())
        }
        Some(other) => {
            return Err(format!(
                "Unknown mobile command \"{other}\". Use on, off, pair, devices, revoke"
            ));
        }
    };
    Ok(MobileCommand { action, json })
}

fn pretty(body: &Value) -> Result<String, String> {
    let text = serde_json::to_string_pretty(body).map_err(|error| error.to_string())?;
    Ok(format!("{text}\n"))
}

pub async fn run<T: Transport>(
    command: &MobileCommand,
    client: &DaemonClient<T>,
) -> Result<String, String> {
    let none = None::<&()>;
    let body = match &command.action {
        MobileAction::Status => client.call(Method::GET, "/mobile", none).await?,
        MobileAction::On { port, hosts } => {
            let mut body = json!({ "on": true });
            if let Some(port) = port {
                body["port"] = json!(port);
            }
            if !hosts.is_empty() {
                body["hosts"] = json!(hosts);
            }
            client.call(Method::PUT, "/mobile", Some(&body)).await?
        }
        MobileAction::Off => {
            let body = json!({ "on": false });
            client.call(Method::PUT, "/mobile", Some(&body)).await?
        }
        MobileAction::Pair => client.call(Method::POST, "/mobile/pairing", none).await?,
        MobileAction::Devices => client.call(Method::GET, "/mobile/devices", none).await?,
        MobileAction::Revoke(id) => {
            let path = format!(
                "/mobile/devices/{}",
                natamux_proto::terminals::query::encode(id)
            );
            client.call(Method::DELETE, &path, none).await?
        }
    };
    let body = body.unwrap_or(Value::Null);
    if command.json {
        return pretty(&body);
    }
    Ok(text_of(&command.action, &body))
}

/// The answer as lines for a person.
pub fn text_of(action: &MobileAction, body: &Value) -> String {
    match action {
        MobileAction::Pair => format!(
            "Pairing code: {}\nValid until {} and for one use.\n",
            body["code"].as_str().unwrap_or_default(),
            body["endsAt"].as_str().unwrap_or_default()
        ),
        MobileAction::Devices => {
            let list = body["devices"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default();
            if list.is_empty() {
                return "No phone is paired.\n".into();
            }
            list.iter()
                .map(|device| {
                    format!(
                        "{}  {}  last seen {}\n",
                        device["id"].as_str().unwrap_or_default(),
                        one_line(device["name"].as_str().unwrap_or_default()),
                        device["lastSeen"].as_str().unwrap_or_default()
                    )
                })
                .collect()
        }
        MobileAction::Revoke(id) => format!("Revoked {id}.\n"),
        _ => status_text(body),
    }
}

/// Escapes controls and line breaks, so a stored name cannot add lines or move the cursor.
fn one_line(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') {
                c.escape_default().to_string()
            } else {
                c.to_string()
            }
        })
        .collect()
}

fn status_text(body: &Value) -> String {
    let hosts: Vec<&str> = body["hosts"]
        .as_array()
        .map(|list| list.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    format!(
        "Mobile: {}\nPort: {}\nHosts: {}\nPaired phones: {}\n",
        if body["on"] == true { "on" } else { "off" },
        body["port"],
        if hosts.is_empty() {
            "none".into()
        } else {
            hosts.join(", ")
        },
        body["devices"]
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::args::parse_args;

    fn parsed(line: &[&str]) -> Result<MobileCommand, String> {
        let argv: Vec<String> = line.iter().map(|word| word.to_string()).collect();
        let values = parse_args(&argv).unwrap();
        let words = &values.positionals[1..];
        parse(words, &values, values.flag("json"))
    }

    #[test]
    fn reads_the_words() {
        assert_eq!(parsed(&["mobile"]).unwrap().action, MobileAction::Status);
        assert_eq!(
            parsed(&[
                "mobile", "on", "--port", "4400", "--host", "a.ts.net", "--host", "b"
            ])
            .unwrap()
            .action,
            MobileAction::On {
                port: Some(4400),
                hosts: vec!["a.ts.net".into(), "b".into()]
            }
        );
        assert_eq!(
            parsed(&["mobile", "off"]).unwrap().action,
            MobileAction::Off
        );
        assert_eq!(
            parsed(&["mobile", "revoke", "abc"]).unwrap().action,
            MobileAction::Revoke("abc".into())
        );
        assert!(parsed(&["mobile", "--json"]).unwrap().json);
    }

    #[test]
    fn revokes_an_id_that_starts_with_a_dash_after_two_dashes() {
        assert_eq!(
            parsed(&["mobile", "revoke", "--", "-a_b-c"])
                .unwrap()
                .action,
            MobileAction::Revoke("-a_b-c".into())
        );
        // New ids never start with a dash, so the plain form always works for them.
        let plain: Vec<String> = ["mobile", "revoke", "-a_b-c"].map(String::from).to_vec();
        assert!(parse_args(&plain).is_err());
    }

    #[test]
    fn refuses_bad_input() {
        assert!(parsed(&["mobile", "revoke"]).is_err());
        assert!(parsed(&["mobile", "on", "--port", "x"]).is_err());
        assert!(parsed(&["mobile", "pair", "extra"]).is_err());
        assert!(parsed(&["mobile", "fly"]).is_err());
    }

    #[test]
    fn a_device_name_stays_on_one_line() {
        let body = json!({ "devices": [
            { "id": "d1", "name": "Mine\nd2  fake\u{1b}[2J\u{2028}x", "lastSeen": "now" }
        ] });
        let text = text_of(&MobileAction::Devices, &body);
        assert_eq!(text.lines().count(), 1, "{text:?}");
        assert!(!text.contains('\u{1b}') && !text.contains('\u{2028}'));
        assert!(text.contains("Mine\\nd2"));
    }

    #[test]
    fn prints_a_code_and_the_status() {
        let code = json!({ "code": "ABCDEFGH23", "endsAt": "2026-12-15T10:00:00.000Z" });
        assert!(text_of(&MobileAction::Pair, &code).contains("ABCDEFGH23"));
        let status = json!({ "on": true, "port": 4318, "hosts": ["a.ts.net"], "devices": 2 });
        let text = text_of(&MobileAction::Status, &status);
        assert!(text.contains("Mobile: on") && text.contains("a.ts.net") && text.contains("2"));
    }
}
