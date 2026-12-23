//! The alert switch of a paired phone: what `/push` takes, keeps and never shows. No test reaches a
//! push service.

use hyper::Method;
use serde_json::{Value, json};

use crate::mobile::{Phone, pair, turn_on};
use crate::server::{TOKEN, TestDaemon, daemon};

const ADDRESS: &str = "https://web.push.apple.com/PUSH-MARK";

async fn paired(name: &str) -> (TestDaemon, Phone, String) {
    let d = daemon(name, true).await;
    let phone = turn_on(&d).await;
    let (token, _) = pair(&d, &phone).await;
    (d, phone, token)
}

fn mobile_file(d: &TestDaemon, name: &str) -> String {
    std::fs::read_to_string(d.root.join("data/mobile").join(name)).unwrap_or_default()
}

/// The event and the result of each alert line of the audit log.
fn audited(d: &TestDaemon) -> Vec<String> {
    mobile_file(d, "audit.log")
        .lines()
        .filter(|line| line.contains(" alerts-"))
        .map(|line| {
            let words: Vec<&str> = line.split(' ').collect();
            format!("{} {}", words[1], words[words.len() - 1])
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn alerts_are_off_until_the_phone_turns_them_on_and_end_with_it() {
    let (d, phone, token) = paired("mobile-push").await;
    // Nothing is made before a phone asks.
    assert!(!d.root.join("data/mobile/push-signing.der").exists());
    let shown = phone.get("/push", &token).await.json();
    assert_eq!(shown["on"], false);
    assert_eq!(shown["publicKey"].as_str().map(str::len), Some(87));

    let on = json!({ "endpoint": ADDRESS });
    assert_eq!(phone.post("/push", &token, &on).await.status, 200);
    let again = phone.get("/push", &token).await.json();
    assert_eq!(again["on"], true);
    assert_eq!(again["publicKey"], shown["publicKey"]);
    assert!(mobile_file(&d, "devices.json").contains("PUSH-MARK"));
    // Who has the address can alert the phone.
    assert!(!mobile_file(&d, "audit.log").contains("PUSH-MARK"));
    let (_, list) = d.call(Method::GET, "/mobile/devices", Some(TOKEN)).await;
    assert!(!list.to_string().contains("PUSH-MARK"), "{list}");

    // Each phone has a switch of its own.
    let (second, _) = pair(&d, &phone).await;
    assert_eq!(phone.get("/push", &second).await.json()["on"], false);

    let off = json!({ "endpoint": Value::Null });
    assert_eq!(phone.post("/push", &token, &off).await.status, 200);
    assert_eq!(phone.get("/push", &token).await.json()["on"], false);
    let logged = ["alerts-on result=ok", "alerts-off result=ok"];
    assert_eq!(audited(&d), logged);

    // Signing out takes the address away.
    phone.post("/push", &token, &on).await;
    assert_eq!(phone.post("/logout", &token, &json!({})).await.status, 200);
    assert!(!mobile_file(&d, "devices.json").contains("PUSH-MARK"));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_address_that_is_no_push_service_is_refused() {
    let (d, phone, token) = paired("mobile-push-bad").await;
    for url in [
        "http://web.push.apple.com/a",
        "https://127.0.0.1:4317/tasks",
        "https://192.168.1.1/a",
        "https://evil.example/a",
    ] {
        let body = json!({ "endpoint": url });
        let answer = phone.post("/push", &token, &body).await;
        assert_eq!(answer.status, 400, "{url}");
    }
    for body in [json!({}), json!({ "endpoint": 1 })] {
        assert_eq!(phone.post("/push", &token, &body).await.status, 400);
    }
    assert_eq!(phone.get("/push", &token).await.json()["on"], false);
    assert_eq!(audited(&d), ["alerts-on result=refused"; 4]);

    // Under the allowlist nothing goes to a party it does not name.
    let file = json!({ "strict": false, "network": { "egress": "allowlist" } });
    let (status, body) = d.send(Method::PUT, "/security", Some(TOKEN), &file).await;
    assert_eq!(status, 200, "{body}");
    let on = json!({ "endpoint": ADDRESS });
    let answer = phone.post("/push", &token, &on).await;
    assert_eq!(answer.status, 409, "{}", answer.json());

    // Only a paired phone reaches it.
    assert_eq!(phone.get("/push", "nope").await.status, 401);
    assert_eq!(phone.post("/push", "nope", &on).await.status, 401);
}
