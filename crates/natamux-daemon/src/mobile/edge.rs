//! What every phone request and answer gets: the Host and Origin checks, the fixed headers and
//! the device cookie.

use hyper::header::{COOKIE, HOST, HeaderValue, ORIGIN};
use hyper::{HeaderMap, Method, StatusCode};

use crate::http::edge_rules::{DEFAULT_ALLOWED_HOSTS, hostname, origin_allowed};
use crate::http::errors::{Answer, error_answer};

pub const COOKIE_NAME: &str = "__Host-natamux_device";

const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self'; font-src 'self'; worker-src 'self'; manifest-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'";

/// The loopback names and the extra names of the settings.
pub fn allowed_hosts(extra: &[String]) -> Vec<String> {
    DEFAULT_ALLOWED_HOSTS
        .iter()
        .map(|host| host.to_string())
        .chain(extra.iter().map(|host| host.to_ascii_lowercase()))
        .collect()
}

fn text(headers: &HeaderMap, name: hyper::header::HeaderName) -> Option<&str> {
    // A value that is not text cannot be a host we allow.
    headers
        .get(name)
        .map(|value| value.to_str().unwrap_or("\u{0}"))
}

fn forbidden(message: &str) -> Option<Answer> {
    Some(error_answer(StatusCode::FORBIDDEN, "forbidden", message))
}

/// 403 for a missing or foreign Host, a POST whose Origin is missing or foreign, and a request
/// that came through `tailscale funnel`. Stricter than the main API: a missing Host is refused.
pub fn check_request(method: &Method, headers: &HeaderMap, allowed: &[String]) -> Option<Answer> {
    if headers.contains_key("tailscale-funnel-request") {
        return forbidden("This page is never served through a public Funnel.");
    }
    let host = text(headers, HOST).map(|host| hostname(host.trim()));
    if !host.is_some_and(|host| allowed.iter().any(|each| each.eq_ignore_ascii_case(&host))) {
        return forbidden("This host is not allowed. Run `natamux mobile on --host NAME`.");
    }
    if *method == Method::POST {
        let origin = text(headers, ORIGIN);
        if origin.is_none() || !origin_allowed(origin, allowed) {
            return forbidden("This origin is not allowed.");
        }
    }
    None
}

pub fn security_headers(mut answer: Answer) -> Answer {
    let headers = answer.headers_mut();
    for (name, value) in [
        ("cache-control", "no-store"),
        ("referrer-policy", "no-referrer"),
        ("x-content-type-options", "nosniff"),
        ("x-frame-options", "DENY"),
        ("content-security-policy", CSP),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    answer
}

/// The device token in the `Cookie` header.
pub fn cookie_token(headers: &HeaderMap) -> Option<String> {
    let header = headers.get(COOKIE)?.to_str().ok()?;
    header.split(';').find_map(|pair| {
        let (name, value) = pair.trim().split_once('=')?;
        (name == COOKIE_NAME && !value.is_empty()).then(|| value.to_string())
    })
}

pub fn device_cookie(token: &str) -> String {
    format!("{COOKIE_NAME}={token}; HttpOnly; Secure; SameSite=Strict; Path=/; Max-Age=31536000")
}

pub fn clear_cookie() -> String {
    format!("{COOKIE_NAME}=; HttpOnly; Secure; SameSite=Strict; Path=/; Max-Age=0")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.insert(*name, HeaderValue::from_str(value).unwrap());
        }
        map
    }

    #[test]
    fn host_and_origin() {
        let allowed = allowed_hosts(&["mac.t.ts.net".into()]);
        let ok = headers(&[("host", "mac.t.ts.net"), ("origin", "https://mac.t.ts.net")]);
        assert!(check_request(&Method::POST, &ok, &allowed).is_none());
        let bad_host = headers(&[("host", "evil.example")]);
        assert!(check_request(&Method::GET, &bad_host, &allowed).is_some());
        assert!(check_request(&Method::GET, &headers(&[]), &allowed).is_some());
        let funnel = headers(&[("host", "127.0.0.1"), ("tailscale-funnel-request", "?1")]);
        assert!(check_request(&Method::GET, &funnel, &allowed).is_some());
        let no_origin = headers(&[("host", "127.0.0.1:4318")]);
        assert!(check_request(&Method::POST, &no_origin, &allowed).is_some());
        assert!(check_request(&Method::GET, &no_origin, &allowed).is_none());
        let foreign = headers(&[("host", "127.0.0.1"), ("origin", "https://evil.example")]);
        assert!(check_request(&Method::POST, &foreign, &allowed).is_some());
    }

    #[test]
    fn reads_the_cookie_among_others() {
        let map = headers(&[("cookie", "a=1; __Host-natamux_device=abc; b=2")]);
        assert_eq!(cookie_token(&map).as_deref(), Some("abc"));
        assert_eq!(cookie_token(&headers(&[("cookie", "a=1")])), None);
    }

    #[test]
    fn the_cookie_is_locked_down() {
        let cookie = device_cookie("t");
        for part in ["HttpOnly", "Secure", "SameSite=Strict"] {
            assert!(cookie.contains(part));
        }
    }
}
