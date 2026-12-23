//! The daemon's address and token for a command: `NATAMUX_TOKEN` and `NATAMUX_URL`, else the
//! Natamux app that runs on this machine.

use std::ffi::OsString;
use std::time::Duration;

use natamux_client::health_proof::{body_proves, new_nonce};
use natamux_client::{Config, Method};

use crate::daemon::{DaemonClient, Transport};
use crate::run::{EXIT_FAILED, EXIT_USAGE, Env, daemon_url};

/// A port that takes the connection and never answers must not hang the command.
const PROOF_TIMEOUT: Duration = Duration::from_secs(5);

/// What to print on stderr, and the exit code.
type Refusal = (String, u8);

/// `connect(base_url, token)` makes the transport to the daemon.
pub async fn find<T: Transport>(
    env: &Env,
    connect: &dyn Fn(&str, &str) -> T,
) -> Result<Config, Refusal> {
    let Some(token) = env.trimmed("NATAMUX_TOKEN") else {
        return of_app(env, connect).await;
    };
    let base_url = daemon_url(env);
    // shortcut: the HTTP client speaks plain HTTP only (no TLS without a new crate); the daemon
    // listens on plain HTTP on this machine.
    if !base_url.starts_with("http://") {
        let message = format!("Error: NATAMUX_URL must start with http:// (got {base_url:?}).\n");
        return Err((message, EXIT_FAILED));
    }
    Ok(Config {
        base_url,
        token: token.to_string(),
    })
}

/// The app's saved token, once the daemon proved that it owns it: another program can listen on
/// the port after the app quit.
async fn of_app<T: Transport>(
    env: &Env,
    connect: &dyn Fn(&str, &str) -> T,
) -> Result<Config, Refusal> {
    let Some(config) = Config::of_app(|name| env.get(name).map(OsString::from)) else {
        return Err((no_token(env), EXIT_USAGE));
    };
    let url = config.base_url.as_str();
    let Some(nonce) = new_nonce() else {
        let message = "Error: this computer gives no random numbers.\n";
        return Err((message.into(), EXIT_FAILED));
    };
    let path = format!("/health?nonce={nonce}");
    // No token on this request.
    let probe = connect(url, "");
    let request = probe.request(Method::GET, &path, &[], None);
    let answer = tokio::time::timeout(PROOF_TIMEOUT, request).await;
    let Ok(Ok((status, body))) = answer else {
        let message = format!(
            "Error: Natamux is not running: no answer from {url}. \
             Open the Natamux app, or set NATAMUX_TOKEN and NATAMUX_URL.\n"
        );
        return Err((message, EXIT_FAILED));
    };
    if status != 200 || !body_proves(&body, &config.token, &nonce) {
        let message = format!(
            "Error: {url} is not the Natamux app's daemon, so it did not get the saved token. \
             Open the Natamux app, or set NATAMUX_TOKEN.\n"
        );
        return Err((message, EXIT_FAILED));
    }
    let security = DaemonClient::new(url, connect(url, &config.token))
        .security()
        .await
        .map_err(|message| (format!("Error: {message}\n"), EXIT_FAILED))?;
    if security.strict {
        let message = "NATAMUX_TOKEN is not set. \
            In Strict mode the command does not use the saved token of the app.\n";
        return Err((message.into(), EXIT_USAGE));
    }
    Ok(config)
}

fn no_token(env: &Env) -> String {
    let next = if env.trimmed("NATAMUX_TASK_ID").is_some() {
        "Open a new terminal in the task."
    } else {
        "Open the Natamux app, or use the token the daemon printed when it started."
    };
    format!("NATAMUX_TOKEN is not set. {next}\n")
}
