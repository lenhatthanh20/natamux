//! T-0454: the phone listener, pairing, devices and routes (acceptance criteria 1-12).

use std::path::Path;

use http_body_util::{BodyExt, Full};
use hyper::body::Bytes;
use hyper::{Method, Request};
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use tokio::net::TcpStream;

use crate::server::{TOKEN, TestDaemon, daemon, eventually};

pub(crate) struct Phone {
    pub(crate) port: u16,
}

pub(crate) struct Answer {
    pub(crate) status: u16,
    headers: hyper::HeaderMap,
    body: Vec<u8>,
}

impl Answer {
    pub(crate) fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

impl Phone {
    /// One request to the phone listener. `host` and `origin` default to loopback.
    pub(crate) async fn send(
        &self,
        method: Method,
        path: &str,
        headers: &[(&str, &str)],
        body: Option<&Value>,
    ) -> Answer {
        let stream = TcpStream::connect(("127.0.0.1", self.port)).await.unwrap();
        let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
            .await
            .unwrap();
        tokio::spawn(connection);
        let mut request = Request::builder().method(method).uri(path);
        let has = |name: &str| headers.iter().any(|(each, _)| *each == name);
        if !has("host") && !has("x-no-host") {
            request = request.header("host", format!("127.0.0.1:{}", self.port));
        }
        for (name, value) in headers.iter().filter(|(name, _)| *name != "x-no-host") {
            request = request.header(*name, *value);
        }
        let payload = body.map_or_else(Bytes::new, |body| Bytes::from(body.to_string()));
        if body.is_some() {
            request = request.header("content-type", "application/json");
        }
        let answer = sender
            .send_request(request.body(Full::new(payload)).unwrap())
            .await
            .unwrap();
        let status = answer.status().as_u16();
        let headers = answer.headers().clone();
        let body = answer
            .into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .to_vec();
        Answer {
            status,
            headers,
            body,
        }
    }

    pub(crate) fn origin(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    pub(crate) async fn get(&self, path: &str, cookie: &str) -> Answer {
        let cookie = format!("__Host-natamux_device={cookie}");
        self.send(Method::GET, path, &[("cookie", cookie.as_str())], None)
            .await
    }

    pub(crate) async fn post(&self, path: &str, cookie: &str, body: &Value) -> Answer {
        let cookie = format!("__Host-natamux_device={cookie}");
        let origin = self.origin();
        let headers = [("cookie", cookie.as_str()), ("origin", origin.as_str())];
        self.send(Method::POST, path, &headers, Some(body)).await
    }
}

/// `PUT /mobile` with on and a free port; gives the port, status and body.
/// Parallel tests can get the same free port, so a port another test bound first
/// ("cannot be used") is retried with a new one.
async fn put_on(d: &TestDaemon) -> (u16, u16, Value) {
    for _ in 0..5 {
        let port = free_port();
        let on = json!({ "on": true, "port": port });
        let (status, body) = d.send(Method::PUT, "/mobile", Some(TOKEN), &on).await;
        let message = body["message"].as_str().unwrap_or_default();
        if !message.contains("cannot be used") {
            return (port, status, body);
        }
    }
    panic!("every port was taken");
}

pub(crate) async fn turn_on(d: &TestDaemon) -> Phone {
    let (port, status, body) = put_on(d).await;
    assert_eq!(status, 200, "{body}");
    Phone { port }
}

/// Pairs a phone through the real routes; gives its token and its pairing code.
pub(crate) async fn pair(d: &TestDaemon, phone: &Phone) -> (String, String) {
    let (status, body) = d.call(Method::POST, "/mobile/pairing", Some(TOKEN)).await;
    assert_eq!(status, 200, "{body}");
    let code = body["code"].as_str().unwrap().to_string();
    let origin = phone.origin();
    let answer = phone
        .send(
            Method::POST,
            "/pair",
            &[("origin", origin.as_str())],
            Some(&json!({ "code": code, "name": "Test phone" })),
        )
        .await;
    assert_eq!(
        answer.status,
        200,
        "{}",
        String::from_utf8_lossy(&answer.body)
    );
    let cookie = answer.headers["set-cookie"].to_str().unwrap().to_string();
    for part in ["HttpOnly", "Secure", "SameSite=Strict"] {
        assert!(cookie.contains(part), "{cookie}");
    }
    let token = cookie
        .strip_prefix("__Host-natamux_device=")
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    (token, code)
}

fn files_under(dir: &Path, out: &mut Vec<Vec<u8>>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            files_under(&path, out);
        } else if let Ok(bytes) = std::fs::read(&path) {
            out.push(bytes);
        }
    }
}

fn holds(bytes: &[u8], needle: &str) -> bool {
    bytes
        .windows(needle.len())
        .any(|window| window == needle.as_bytes())
}

#[tokio::test(flavor = "multi_thread")]
async fn off_by_default_and_the_state_survives_a_restart() {
    let d = daemon("mobile-off", true).await;
    assert!(!d.root.join("data/mobile").exists());
    let (status, body) = d.call(Method::GET, "/mobile", Some(TOKEN)).await;
    let shown = (status, body["on"].clone(), body["running"].clone());
    assert_eq!(shown, (200, json!(false), json!(false)));
    let off = json!({ "on": false });
    assert_eq!(
        d.send(Method::PUT, "/mobile", Some(TOKEN), &off).await.0,
        200
    );
    assert!(!d.root.join("data/mobile").exists());
    let phone = turn_on(&d).await;
    assert_eq!(phone.send(Method::GET, "/", &[], None).await.status, 200);
    let off = json!({ "on": false });
    assert_eq!(
        d.send(Method::PUT, "/mobile", Some(TOKEN), &off).await.0,
        200
    );
    assert!(TcpStream::connect(("127.0.0.1", phone.port)).await.is_err());
    let saved = natamux_daemon::mobile::settings::load(&d.root.join("data"));
    assert!(!saved.on);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_saved_on_starts_with_the_daemon() {
    let root = crate::server::test_root("mobile-restart");
    let port = free_port();
    let on = natamux_daemon::mobile::settings::MobileSettings {
        on: true,
        port,
        hosts: vec![],
    };
    natamux_daemon::mobile::settings::save(&root.join("data"), &on).unwrap();
    let d = crate::server::start_daemon(
        root,
        None,
        natamux_proto::terminals::messages::SILENT_CLOSE,
        None,
    )
    .await;
    let phone = Phone { port };
    assert_eq!(phone.send(Method::GET, "/", &[], None).await.status, 200);
    // Off right after start: the port closes and the saved state agrees.
    let off = json!({ "on": false });
    assert_eq!(
        d.send(Method::PUT, "/mobile", Some(TOKEN), &off).await.0,
        200
    );
    assert!(TcpStream::connect(("127.0.0.1", port)).await.is_err());
    let (_, body) = d.call(Method::GET, "/mobile", Some(TOKEN)).await;
    assert_eq!(body["on"], json!(false));
    drop(d);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_main_api_routes_need_the_daemon_token() {
    let d = daemon("mobile-main", true).await;
    let agent = d.agent_token("T-0001");
    for (method, path) in [
        (Method::GET, "/mobile"),
        (Method::PUT, "/mobile"),
        (Method::POST, "/mobile/pairing"),
        (Method::GET, "/mobile/devices"),
        (Method::DELETE, "/mobile/devices/x"),
    ] {
        let (status, _) = d.send(method.clone(), path, Some(&agent), &json!({})).await;
        assert_eq!(status, 403, "{method} {path}");
        let (status, _) = d.send(method, path, None, &json!({})).await;
        assert_eq!(status, 401);
    }
    turn_on(&d).await;
    let (status, body) = d.call(Method::GET, "/mobile/devices", Some(TOKEN)).await;
    assert_eq!((status, body), (200, json!({ "devices": [] })));
    let (status, _) = d
        .call(Method::DELETE, "/mobile/devices/nope", Some(TOKEN))
        .await;
    assert_eq!(status, 404);
}

#[tokio::test(flavor = "multi_thread")]
async fn pairing_needs_mobile_on_and_a_good_port() {
    let d = daemon("mobile-pair-off", false).await;
    let (status, _) = d.call(Method::POST, "/mobile/pairing", Some(TOKEN)).await;
    assert_eq!(status, 409);
    let bodies = [
        json!({ "port": 80 }),
        json!({ "port": "x" }),
        json!({ "hosts": ["a b"] }),
    ];
    for body in bodies.into_iter().chain([json!([])]) {
        let (status, _) = d.send(Method::PUT, "/mobile", Some(TOKEN), &body).await;
        assert_eq!(status, 400, "{body}");
    }
    assert!(!d.root.join("data/mobile").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn without_a_device_cookie_every_data_route_is_401() {
    let d = daemon("mobile-401", true).await;
    let phone = turn_on(&d).await;
    for path in [
        "/tasks",
        "/tasks/T-0001",
        "/tasks/T-0001/screen",
        "/tasks/T-0001/files/spec.md",
        "/tasks/T-0001/changes",
    ] {
        assert_eq!(
            phone.send(Method::GET, path, &[], None).await.status,
            401,
            "{path}"
        );
        let bearer = format!("Bearer {TOKEN}");
        let answer = phone
            .send(
                Method::GET,
                path,
                &[("authorization", bearer.as_str())],
                None,
            )
            .await;
        assert_eq!(answer.status, 401, "the daemon token: {path}");
        let agent = format!("Bearer {}", d.agent_token("T-0001"));
        let answer = phone
            .send(
                Method::GET,
                path,
                &[("authorization", agent.as_str())],
                None,
            )
            .await;
        assert_eq!(answer.status, 401, "an agent token: {path}");
    }
    assert_eq!(phone.get("/tasks", "not-a-token").await.status, 401);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_code_works_once_and_the_data_folder_holds_no_raw_secret() {
    let d = daemon("mobile-once", true).await;
    let phone = turn_on(&d).await;
    let (token, code) = pair(&d, &phone).await;
    let origin = phone.origin();
    let again = phone
        .send(
            Method::POST,
            "/pair",
            &[("origin", origin.as_str())],
            Some(&json!({ "code": code, "name": "Second" })),
        )
        .await;
    assert_eq!(again.status, 400);
    assert_eq!(phone.get("/tasks", &token).await.status, 200);
    let text = std::fs::read_to_string(d.root.join("data/mobile/devices.json")).unwrap();
    assert!(text.contains("hash") && !text.contains(&token));
    let mut files = Vec::new();
    files_under(&d.root.join("data"), &mut files);
    assert!(
        !files
            .iter()
            .any(|bytes| holds(bytes, &token) || holds(bytes, &code))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn five_wrong_tries_lock_pairing() {
    let d = daemon("mobile-lock", false).await;
    let phone = turn_on(&d).await;
    let (_, body) = d.call(Method::POST, "/mobile/pairing", Some(TOKEN)).await;
    let code = body["code"].as_str().unwrap().to_string();
    let origin = phone.origin();
    let mut last = 0;
    for _ in 0..5 {
        let answer = phone
            .send(
                Method::POST,
                "/pair",
                &[("origin", origin.as_str())],
                Some(&json!({ "code": "AAAAAAAAAA", "name": "x" })),
            )
            .await;
        last = answer.status;
    }
    assert_eq!(last, 429);
    let right = phone
        .send(
            Method::POST,
            "/pair",
            &[("origin", origin.as_str())],
            Some(&json!({ "code": code, "name": "x" })),
        )
        .await;
    assert_eq!(right.status, 429);
    // Four wrong tries, one lock line: the tries while locked write nothing.
    let audit = std::fs::read_to_string(d.root.join("data/mobile/audit.log")).unwrap();
    assert_eq!(audit.matches(" pair-failed ").count(), 4, "{audit}");
    assert_eq!(audit.matches(" pair-locked ").count(), 1, "{audit}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_wrong_pair_with_no_active_pairing_writes_no_audit_line() {
    let d = daemon("mobile-pair-idle", false).await;
    let phone = turn_on(&d).await;
    let origin = phone.origin();
    for _ in 0..3 {
        let answer = phone
            .send(
                Method::POST,
                "/pair",
                &[("origin", origin.as_str())],
                Some(&json!({ "code": "AAAAAAAAAA", "name": "x" })),
            )
            .await;
        assert_eq!(answer.status, 400);
    }
    let audit = std::fs::read_to_string(d.root.join("data/mobile/audit.log")).unwrap_or_default();
    assert!(audit.is_empty(), "{audit}");
}

#[tokio::test(flavor = "multi_thread")]
async fn revoke_and_logout_end_the_phone() {
    let d = daemon("mobile-revoke", true).await;
    let phone = turn_on(&d).await;
    let (token, _) = pair(&d, &phone).await;
    let (_, list) = d.call(Method::GET, "/mobile/devices", Some(TOKEN)).await;
    assert!(list["devices"][0].get("hash").is_none());
    let id = list["devices"][0]["id"].as_str().unwrap().to_string();
    let path = format!("/mobile/devices/{id}");
    assert_eq!(d.call(Method::DELETE, &path, Some(TOKEN)).await.0, 200);
    assert_eq!(phone.get("/tasks", &token).await.status, 401);
    let (second, _) = pair(&d, &phone).await;
    assert_eq!(phone.post("/logout", &second, &json!({})).await.status, 200);
    assert_eq!(phone.get("/tasks", &second).await.status, 401);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_logout_or_revoke_write_leaves_an_error_audit_line() {
    let d = daemon("mobile-remove-fail", true).await;
    let phone = turn_on(&d).await;
    let (token, _) = pair(&d, &phone).await;
    let (_, list) = d.call(Method::GET, "/mobile/devices", Some(TOKEN)).await;
    let id = list["devices"][0]["id"].as_str().unwrap().to_string();
    // A folder where the temp file goes makes every devices.json save fail.
    std::fs::create_dir_all(d.root.join("data/mobile/devices.json.tmp")).unwrap();
    assert_eq!(phone.post("/logout", &token, &json!({})).await.status, 500);
    let path = format!("/mobile/devices/{id}");
    assert_eq!(d.call(Method::DELETE, &path, Some(TOKEN)).await.0, 500);
    let audit = std::fs::read_to_string(d.root.join("data/mobile/audit.log")).unwrap();
    for name in ["logout", "revoke"] {
        let line = audit
            .lines()
            .find(|l| l.contains(&format!(" {name} ")))
            .unwrap_or_else(|| panic!("no {name} line: {audit}"));
        assert!(
            line.contains("result=error") && line.contains(&id),
            "{line}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn host_and_origin_are_checked_and_every_answer_has_the_headers() {
    let d = daemon("mobile-edge", true).await;
    let phone = turn_on(&d).await;
    let bad = phone
        .send(Method::GET, "/", &[("host", "evil.example")], None)
        .await;
    assert_eq!(bad.status, 403);
    let no_origin = phone
        .send(
            Method::POST,
            "/pair",
            &[],
            Some(&json!({ "code": "x", "name": "y" })),
        )
        .await;
    assert_eq!(no_origin.status, 403);
    let foreign = phone
        .send(
            Method::POST,
            "/pair",
            &[("origin", "https://evil.example")],
            Some(&json!({ "code": "x", "name": "y" })),
        )
        .await;
    assert_eq!(foreign.status, 403);
    let no_host = phone
        .send(Method::GET, "/", &[("x-no-host", "1")], None)
        .await;
    assert_eq!(no_host.status, 403);
    let funnel = phone
        .send(
            Method::GET,
            "/",
            &[("tailscale-funnel-request", "?1")],
            None,
        )
        .await;
    assert_eq!(funnel.status, 403);
    let (_, _, _) = d.exchange(Method::GET, "/health", None, None).await;
    for answer in [
        bad,
        no_host,
        funnel,
        no_origin,
        phone.send(Method::GET, "/", &[], None).await,
        phone.send(Method::GET, "/tasks", &[], None).await,
        phone.send(Method::GET, "/app.js", &[], None).await,
        phone.send(Method::GET, "/theme.js", &[], None).await,
    ] {
        for name in [
            "cache-control",
            "referrer-policy",
            "x-content-type-options",
            "x-frame-options",
            "content-security-policy",
        ] {
            assert!(answer.headers.contains_key(name), "{name}");
        }
    }
    let ok = phone
        .send(Method::GET, "/", &[("host", "127.0.0.1")], None)
        .await;
    assert_eq!(ok.status, 200);
    // An extra host name from the settings.
    let hosts = json!({ "hosts": ["mac.tail1.ts.net"] });
    assert_eq!(
        d.send(Method::PUT, "/mobile", Some(TOKEN), &hosts).await.0,
        200
    );
    let named = phone
        .send(Method::GET, "/", &[("host", "mac.tail1.ts.net")], None)
        .await;
    assert_eq!(named.status, 200);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_page_files_load_no_outside_url() {
    let d = daemon("mobile-page", false).await;
    let phone = turn_on(&d).await;
    let files = [
        "/",
        "/app.js",
        "/theme.js",
        "/term.js",
        "/runs.js",
        "/pick.js",
        "/motion.js",
        "/session.js",
        "/push.js",
        "/sw.js",
        "/reply.js",
        "/approve.js",
        "/stop.js",
        "/prompt.js",
        "/banner.js",
        "/ended.js",
        "/pr.js",
        "/changes.js",
        "/footer.js",
        "/newtask-rules.js",
        "/newtask-data.js",
        "/newtask.js",
        "/questions.js",
        "/app.css",
        "/term.css",
        "/newtask.css",
        "/questions.css",
        "/manifest.webmanifest",
    ];
    let fonts = [
        "/lilex-regular.ttf",
        "/lilex-bold.ttf",
        "/lilex-italic.ttf",
        "/lilex-bolditalic.ttf",
    ];
    for path in files.into_iter().chain(["/icon.png"]).chain(fonts) {
        let answer = phone.send(Method::GET, path, &[], None).await;
        assert_eq!(answer.status, 200, "{path}");
    }
    let html = String::from_utf8(phone.send(Method::GET, "/", &[], None).await.body).unwrap();
    for attribute in ["src=\"", "href=\""] {
        for piece in html.split(attribute).skip(1) {
            let url = piece.split('"').next().unwrap();
            let outside = url.contains("://") || url.starts_with("//") || url.starts_with('/');
            assert!(url.starts_with('#') || !outside, "{url}");
        }
    }
    let texts = [
        "/app.js",
        "/theme.js",
        "/term.js",
        "/runs.js",
        "/pick.js",
        "/motion.js",
        "/session.js",
        "/push.js",
        "/sw.js",
        "/reply.js",
        "/approve.js",
        "/stop.js",
        "/prompt.js",
        "/banner.js",
        "/ended.js",
        "/pr.js",
        "/changes.js",
        "/footer.js",
        "/newtask-rules.js",
        "/newtask-data.js",
        "/newtask.js",
        "/questions.js",
        "/app.css",
        "/term.css",
        "/newtask.css",
        "/questions.css",
    ];
    for path in texts {
        let text = String::from_utf8(phone.send(Method::GET, path, &[], None).await.body).unwrap();
        assert!(
            !text.contains("http://") && !text.contains("https://"),
            "{path}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn tasks_list_only_tasks_with_a_workspace_and_the_screen_shows_the_shell() {
    let d = daemon("mobile-tasks", true).await;
    // Regression: an open task without a workspace is not in the sidebar, so not on the phone.
    let second = d.make_task("Waiting one").await;
    let payload = json!({ "to": "needs-input" });
    let body = json!({ "source": "human", "type": "state.overridden", "payload": payload });
    let path = format!("/tasks/{second}/events");
    assert!(d.send(Method::POST, &path, Some(TOKEN), &body).await.0 < 300);
    let phone = turn_on(&d).await;
    let (token, _) = pair(&d, &phone).await;
    let list = phone.get("/tasks", &token).await.json();
    let tasks = list["tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 1, "{list}");
    assert_eq!(tasks[0]["id"], "T-0001");
    assert_eq!(tasks[0]["group"], "working");
    assert_eq!(tasks[0]["since"], tasks[0]["updatedAt"]);
    assert!(tasks[0]["createdAt"].is_string(), "{list}");
    assert!(tasks[0]["project"].is_string());
    let hidden = phone.get(&format!("/tasks/{second}"), &token).await;
    assert_eq!(hidden.status, 200);
    let one = phone.get("/tasks/T-0001", &token).await.json();
    assert!(one["files"].is_array());
    assert_eq!(phone.get("/tasks/T-9999", &token).await.status, 404);
    assert_eq!(phone.get("/tasks/T-0001/screen", &token).await.status, 404);
    let mut socket = d.open("cols=80&rows=24").await;
    socket.until(|socket| socket.replayed()).await;
    d.ptys()[0].emit("hello from the shell\r\n");
    let mut seen = String::new();
    for _ in 0..50 {
        let answer = phone.get("/tasks/T-0001/screen", &token).await;
        if answer.status == 200 {
            seen = crate::mobile_terminals::screen_text(&answer.json());
            if seen.contains("hello from the shell") {
                break;
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert!(seen.contains("hello from the shell"), "{seen}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reply_goes_through_paste_prompt_and_is_audited_without_its_text() {
    let d = daemon("mobile-reply", true).await;
    // data.auditLog stays off: the phone log is written anyway.
    let phone = turn_on(&d).await;
    let (token, _) = pair(&d, &phone).await;
    let mut socket = d.open("cols=80&rows=24").await;
    socket.until(|socket| socket.replayed()).await;
    let bad = |text: Value| json!({ "text": text });
    let long = "x".repeat(4001);
    for body in [
        bad(json!("")),
        bad(json!("a\u{1b}[0m")),
        bad(json!(long)),
        json!({}),
    ] {
        assert_eq!(
            phone
                .post("/tasks/T-0001/reply", &token, &body)
                .await
                .status,
            400
        );
    }
    let secret = "SECRET-REPLY-TEXT";
    // Only a shell runs: nothing may reach it.
    let refused = phone
        .post("/tasks/T-0001/reply", &token, &bad(json!(secret)))
        .await;
    assert_eq!(refused.status, 409);
    assert!(d.ptys()[0].written().is_empty());
    d.ptys()[0].set_program("node");
    let answer = phone
        .post("/tasks/T-0001/reply", &token, &bad(json!(secret)))
        .await;
    assert_eq!(answer.status, 200);
    // The terminal sends Enter 100 ms after the paste.
    let pty = d.ptys()[0].clone();
    eventually(|| {
        let written = pty.written().join("");
        written.contains(secret) && written.contains('\r')
    })
    .await;
    let audit = std::fs::read_to_string(d.root.join("data/mobile/audit.log")).unwrap();
    assert!(
        audit.contains(" pair device=") && audit.contains(" reply device="),
        "{audit}"
    );
    assert!(audit.contains("task=T-0001 len=17 result=ok"), "{audit}");
    assert!(audit.contains("result=refused"), "{audit}");
    assert!(!audit.contains(secret) && !audit.contains(&token));
    assert!(!d.root.join("data/logs/audit.log").exists());
}

fn reply_lines(d: &TestDaemon) -> Vec<String> {
    let audit = std::fs::read_to_string(d.root.join("data/mobile/audit.log")).unwrap_or_default();
    audit
        .lines()
        .filter(|line| line.contains(" reply "))
        .map(String::from)
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn every_authenticated_reply_leaves_exactly_one_audit_line() {
    let d = daemon("mobile-reply-audit", true).await;
    let phone = turn_on(&d).await;
    let (token, _) = pair(&d, &phone).await;
    let text = json!({ "text": "hello" });
    // A task that does not exist, a bad id and a bad body.
    assert_eq!(
        phone
            .post("/tasks/T-9999/reply", &token, &text)
            .await
            .status,
        404
    );
    assert_eq!(reply_lines(&d).len(), 1);
    assert_eq!(
        phone
            .post("/tasks/T-0001/reply", &token, &json!({}))
            .await
            .status,
        400
    );
    assert_eq!(reply_lines(&d).len(), 2);
    // A body that is not JSON.
    let cookie = format!("__Host-natamux_device={token}");
    let origin = phone.origin();
    let headers = [
        ("cookie", cookie.as_str()),
        ("origin", origin.as_str()),
        ("content-type", "text/plain"),
    ];
    let answer = phone
        .send(Method::POST, "/tasks/T-0001/reply", &headers, None)
        .await;
    assert!(answer.status >= 400);
    let lines = reply_lines(&d);
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(
        lines
            .iter()
            .all(|line| line.contains("result=refused") && !line.contains("hello"))
    );
    // A task id that is not well formed is not copied into the log.
    assert_eq!(
        phone.post("/tasks/x%0Ay/reply", &token, &text).await.status,
        404
    );
    let lines = reply_lines(&d);
    assert_eq!(lines.len(), 4, "{lines:?}");
    assert!(!lines[3].contains("x%0Ay"), "{lines:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reply_wakes_a_paused_agent() {
    let d = daemon("mobile-reply-paused", true).await;
    let phone = turn_on(&d).await;
    let (token, _) = pair(&d, &phone).await;
    let mut socket = d.open("cols=80&rows=24").await;
    socket.until(|socket| socket.replayed()).await;
    let open = &d.daemon.state.open_shells;
    open.note_launch("T-0001", "1", "claude-code", Some("session-1"));
    assert!(open.pause("T-0001", "1"));
    let answer = phone
        .post("/tasks/T-0001/reply", &token, &json!({ "text": "go on" }))
        .await;
    assert_eq!(
        answer.status,
        200,
        "{}",
        String::from_utf8_lossy(&answer.body)
    );
    let lines = reply_lines(&d);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("result=ok"), "{lines:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn strict_mode_refuses_on_and_stops_a_running_listener() {
    let d = daemon("mobile-strict", true).await;
    let phone = turn_on(&d).await;
    assert_eq!(phone.send(Method::GET, "/", &[], None).await.status, 200);
    let strict = json!({ "strict": true });
    assert_eq!(
        d.send(Method::PUT, "/security", Some(TOKEN), &strict)
            .await
            .0,
        200
    );
    assert!(TcpStream::connect(("127.0.0.1", phone.port)).await.is_err());
    let on = json!({ "on": true, "port": free_port() });
    assert_eq!(
        d.send(Method::PUT, "/mobile", Some(TOKEN), &on).await.0,
        403
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn strict_put_waits_for_a_listener_another_path_already_took() {
    let d = daemon("mobile-strict-overlap", true).await;
    let phone = turn_on(&d).await;
    let _open = TcpStream::connect(("127.0.0.1", phone.port)).await.unwrap();
    // The request guard or the watcher wins the race and drops the handle first.
    d.daemon.state.mobile.stop();
    let strict = json!({ "strict": true });
    assert_eq!(
        d.send(Method::PUT, "/security", Some(TOKEN), &strict)
            .await
            .0,
        200
    );
    // No wait: the port must be free the moment the PUT answers.
    std::net::TcpListener::bind(("127.0.0.1", phone.port)).unwrap();
}

async fn gone(phone: &Phone) {
    for _ in 0..50 {
        if TcpStream::connect(("127.0.0.1", phone.port)).await.is_err() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    panic!("the phone listener is still up");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_strict_file_change_outside_stops_a_connected_phone() {
    let d = daemon("mobile-strict-file", true).await;
    let phone = turn_on(&d).await;
    let (token, _) = pair(&d, &phone).await;
    assert_eq!(phone.get("/tasks", &token).await.status, 200);
    std::fs::write(d.root.join("data/security.json"), r#"{"strict": true}"#).unwrap();
    gone(&phone).await;
    let (_, body) = d.call(Method::GET, "/mobile", Some(TOKEN)).await;
    assert_eq!(body["running"], json!(false));
}

#[tokio::test(flavor = "multi_thread")]
async fn host_updates_keep_the_listener_and_a_failed_port_move_keeps_the_old_one() {
    let d = daemon("mobile-hosts", true).await;
    let phone = turn_on(&d).await;
    for round in 0..5 {
        let hosts = json!({ "hosts": [format!("mac{round}.tail1.ts.net")] });
        assert_eq!(
            d.send(Method::PUT, "/mobile", Some(TOKEN), &hosts).await.0,
            200,
            "{round}"
        );
        assert_eq!(
            phone.send(Method::GET, "/", &[], None).await.status,
            200,
            "{round}"
        );
    }
    // A port that is taken: the move fails, the old listener still answers.
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = taken.local_addr().unwrap().port();
    let (status, _) = d
        .send(
            Method::PUT,
            "/mobile",
            Some(TOKEN),
            &json!({ "port": port }),
        )
        .await;
    assert_eq!(status, 409);
    assert_eq!(phone.send(Method::GET, "/", &[], None).await.status, 200);
    let (_, body) = d.call(Method::GET, "/mobile", Some(TOKEN)).await;
    assert_eq!(body["port"], json!(phone.port));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_save_leaves_mobile_off_and_nothing_listening() {
    let d = daemon("mobile-save-fails", true).await;
    // A folder where the settings file belongs: the save cannot replace it.
    std::fs::create_dir_all(d.root.join("data/mobile/settings.json")).unwrap();
    // A parallel test can bind the same free port after our socket closes, so a port that
    // answers is retried with a new one; a leaked socket answers in every round.
    let mut closed = false;
    for _ in 0..5 {
        let (port, status, body) = put_on(&d).await;
        assert!(status >= 400, "{status} {body}");
        if TcpStream::connect(("127.0.0.1", port)).await.is_err() {
            closed = true;
            break;
        }
    }
    assert!(closed, "the failed save left a socket listening");
    let (_, body) = d.call(Method::GET, "/mobile", Some(TOKEN)).await;
    assert_eq!(
        (body["on"].clone(), body["running"].clone()),
        (json!(false), json!(false))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn overlapping_off_and_hosts_updates_end_off_in_both_orders() {
    let d = daemon("mobile-overlap", true).await;
    for round in 0..10 {
        let phone = turn_on(&d).await;
        let off = json!({ "on": false });
        let hosts = json!({ "hosts": ["mac.tail1.ts.net"] });
        let (a, b) = if round % 2 == 0 {
            tokio::join!(
                d.send(Method::PUT, "/mobile", Some(TOKEN), &off),
                d.send(Method::PUT, "/mobile", Some(TOKEN), &hosts)
            )
        } else {
            let (b, a) = tokio::join!(
                d.send(Method::PUT, "/mobile", Some(TOKEN), &hosts),
                d.send(Method::PUT, "/mobile", Some(TOKEN), &off)
            );
            (a, b)
        };
        assert_eq!((a.0, b.0), (200, 200), "{round}");
        let (_, body) = d.call(Method::GET, "/mobile", Some(TOKEN)).await;
        let shown = (body["on"].clone(), body["running"].clone());
        assert_eq!(shown, (json!(false), json!(false)), "{round}");
        gone(&phone).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn off_then_on_on_the_same_port_binds_at_once() {
    let d = daemon("mobile-flip", true).await;
    let phone = turn_on(&d).await;
    for _ in 0..10 {
        let off = json!({ "on": false });
        assert_eq!(
            d.send(Method::PUT, "/mobile", Some(TOKEN), &off).await.0,
            200
        );
        assert!(TcpStream::connect(("127.0.0.1", phone.port)).await.is_err());
        let on = json!({ "on": true, "port": phone.port });
        assert_eq!(
            d.send(Method::PUT, "/mobile", Some(TOKEN), &on).await.0,
            200
        );
        assert_eq!(phone.send(Method::GET, "/", &[], None).await.status, 200);
    }
}
