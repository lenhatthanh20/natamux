//! The daemon's settings from its environment (`config.ts`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use natamux_pty::Env;

use crate::http::edge_rules::DEFAULT_ALLOWED_HOSTS;
use crate::terminals::session_lifecycle::random_id;

pub const DEFAULT_PORT: u16 = 4317;
pub const LOOPBACK_HOST: &str = "127.0.0.1";

pub struct Config {
    pub host: String,
    pub port: u16,
    pub data_dir: PathBuf,
    pub worktrees_dir: PathBuf,
    /// `NATAMUX_REPO_DIR`: the folder added once as the `default` project.
    pub repo_dir: Option<PathBuf>,
    pub token: String,
    pub token_was_generated: bool,
    /// Host names a request may name: the loopback names, `NATAMUX_HOST` and
    /// `NATAMUX_ALLOWED_HOSTS`.
    pub allowed_hosts: Vec<String>,
    pub silent_close: std::time::Duration,
    pub agents: AgentConfig,
    /// `NATAMUX_IDLE_MINUTE_MS`: how long one minute of `agents.pauseIdleAfterMinutes` is. Only the
    /// end-to-end tests shorten it, as they cannot wait for minutes.
    pub idle_minute_ms: u64,
}

pub const IDLE_MINUTE_MS: u64 = 60_000;

/// How agents start: `NATAMUX_<AGENT>_COMMAND` and `_ARGS` (the agent id in capitals, `CLAUDE`
/// for Claude Code), and `NATAMUX_BIN_DIR`, the folder of the app's `natamux` command.
#[derive(Clone, Debug, Default)]
pub struct AgentConfig {
    pub programs: HashMap<String, String>,
    pub extra_args: HashMap<String, String>,
    pub bin_dir: Option<String>,
}

fn agent_config(env: &Env) -> AgentConfig {
    let mut config = AgentConfig {
        bin_dir: value(env, "NATAMUX_BIN_DIR").map(str::to_string),
        ..AgentConfig::default()
    };
    for agent in natamux_proto::agents::start::LAUNCHABLE_AGENTS {
        let name = if agent == "claude-code" {
            "CLAUDE".to_string()
        } else {
            agent.to_uppercase()
        };
        if let Some(program) = env.get(&format!("NATAMUX_{name}_COMMAND")) {
            config.programs.insert(agent.into(), program.clone());
        }
        if let Some(words) = env.get(&format!("NATAMUX_{name}_ARGS")) {
            config.extra_args.insert(agent.into(), words.clone());
        }
    }
    config
}

/// A container sets `NATAMUX_ALLOWED_HOSTS` to the service names its clients use.
fn allowed_hosts(env: &Env, host: &str) -> Vec<String> {
    let mut hosts: Vec<String> = DEFAULT_ALLOWED_HOSTS.map(String::from).to_vec();
    let extra = value(env, "NATAMUX_ALLOWED_HOSTS").unwrap_or("");
    // A wildcard bind address is no name a client sends.
    let bound = (!matches!(host, "0.0.0.0" | "::")).then_some(host);
    for name in extra.split(',').chain(bound) {
        let name = name.trim().to_ascii_lowercase();
        if !name.is_empty() && !hosts.contains(&name) {
            hosts.push(name);
        }
    }
    hosts
}

/// A bind host only this machine can reach: the loopback names, or a loopback address.
fn is_loopback(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    DEFAULT_ALLOWED_HOSTS.contains(&host.as_str())
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

fn value<'a>(env: &'a Env, name: &str) -> Option<&'a str> {
    env.get(name)
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
}

pub fn load_config(env: &Env, cwd: &Path) -> Result<Config, String> {
    let port = match value(env, "NATAMUX_PORT") {
        None => DEFAULT_PORT,
        Some(raw) => raw
            .parse::<f64>()
            .ok()
            .filter(|port| port.fract() == 0.0 && (0.0..=65535.0).contains(port))
            .map(|port| port as u16)
            .ok_or_else(|| format!("NATAMUX_PORT must be a port number, got \"{raw}\""))?,
    };
    let data_dir =
        value(env, "NATAMUX_DATA_DIR").map_or_else(|| cwd.join(".natamux"), PathBuf::from);
    let worktrees_dir = value(env, "NATAMUX_WORKTREES_DIR")
        .map_or_else(|| data_dir.join("worktrees"), PathBuf::from);
    let configured = value(env, "NATAMUX_TOKEN");
    let host = value(env, "NATAMUX_HOST")
        .unwrap_or(LOOPBACK_HOST)
        .to_string();
    let remote_allowed = env.get("NATAMUX_ALLOW_REMOTE_BIND").map(String::as_str) == Some("1");
    if !is_loopback(&host) && !remote_allowed {
        return Err(format!(
            "NATAMUX_HOST \"{host}\" is not a loopback address; set NATAMUX_ALLOW_REMOTE_BIND=1 to \
             bind it"
        ));
    }
    Ok(Config {
        allowed_hosts: allowed_hosts(env, &host),
        // Only a container sets NATAMUX_HOST, and only with its port published to loopback.
        host,
        port,
        data_dir,
        worktrees_dir,
        repo_dir: value(env, "NATAMUX_REPO_DIR").map(PathBuf::from),
        token: configured.map_or_else(|| random_id(24), String::from),
        token_was_generated: configured.is_none(),
        silent_close: natamux_proto::terminals::messages::SILENT_CLOSE,
        agents: agent_config(env),
        idle_minute_ms: value(env, "NATAMUX_IDLE_MINUTE_MS")
            .and_then(|raw| raw.parse::<u64>().ok())
            .filter(|ms| *ms > 0)
            .unwrap_or(IDLE_MINUTE_MS),
    })
}

/// The user's home folder: where agents keep their sessions.
pub fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map_or_else(PathBuf::new, PathBuf::from)
}

/// The home folder in the daemon's own environment, where its hooks may read session files.
pub fn home_of(env: &Env) -> PathBuf {
    env.get("HOME")
        .or_else(|| env.get("USERPROFILE"))
        .map_or_else(PathBuf::new, PathBuf::from)
}

/// The environment of task shells, never with the daemon's token: each shell gets its own
/// task's token when it starts, so an agent cannot pass a gate. With no locale (the Docker image,
/// an app started from the Dock) a shell reads non-ASCII input, such as Vietnamese, as Meta keys
/// and garbles it.
pub fn shell_env(env: &Env, daemon_url: &str) -> Env {
    shell_env_on(env, daemon_url, cfg!(windows))
}

fn shell_env_on(env: &Env, daemon_url: &str, windows: bool) -> Env {
    let mut out = env.clone();
    let no_locale = ["LC_ALL", "LC_CTYPE", "LANG"]
        .iter()
        .all(|name| env.get(*name).is_none_or(|value| value.is_empty()));
    if no_locale {
        out.insert("LANG".into(), "C.UTF-8".into());
    }
    out.remove("NATAMUX_TOKEN");
    out.insert("NATAMUX_URL".into(), daemon_url.into());
    if let Some(bin_dir) = value(env, "NATAMUX_BIN_DIR") {
        let key = path_key(env, windows);
        let path = env.get(&key).map(String::as_str).unwrap_or("");
        let separator = if windows { ';' } else { ':' };
        // An empty PATH would leave a trailing separator, which means the current folder.
        let joined = if path.is_empty() {
            bin_dir.to_string()
        } else {
            format!("{bin_dir}{separator}{path}")
        };
        // Windows names ignore case: a second `PATH` beside `Path` would make the shell pick one
        // of the two at random.
        if windows {
            out.retain(|name, _| !name.eq_ignore_ascii_case("PATH"));
        }
        out.insert(key, joined);
    }
    out
}

/// The registry folders first, in the order a fresh PowerShell has them, then the inherited ones
/// that are missing. No empty entry and no duplicate folder (Windows ignores case).
fn merge_paths(inherited: &str, registry: &str) -> String {
    let mut seen: Vec<String> = Vec::new();
    let mut out: Vec<&str> = Vec::new();
    for folder in registry.split(';').chain(inherited.split(';')) {
        let folder = folder.trim();
        if folder.is_empty() {
            continue;
        }
        let same = folder.trim_end_matches('\\').to_ascii_lowercase();
        if !seen.contains(&same) {
            seen.push(same);
            out.push(folder);
        }
    }
    out.join(";")
}

/// Replaces `%NAME%` with the value from `env`; an unknown name stays as it is.
fn expand_vars(text: &str, env: &Env) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('%') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let name = &after[..end];
        let found = env
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value);
        match found {
            Some(value) if !name.is_empty() => out.push_str(value),
            _ => out.push_str(&rest[start..start + end + 2]),
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

/// The value of a `reg query` output line such as `    Path    REG_EXPAND_SZ    C:\a;C:\b`.
fn parse_reg_path(output: &str) -> Option<&str> {
    output.lines().find_map(|line| {
        let line = line.trim();
        let (name, rest) = line.split_once(char::is_whitespace)?;
        if !name.eq_ignore_ascii_case("Path") {
            return None;
        }
        let rest = rest.trim_start();
        let (kind, value) = rest.split_once(char::is_whitespace)?;
        matches!(kind, "REG_SZ" | "REG_EXPAND_SZ").then(|| value.trim())
    })
}

/// Windows: adds the machine and user PATH from the registry, as a fresh PowerShell has them. The
/// app or daemon may have started with an older or thinner PATH. Called at each shell start, so a
/// program installed while the daemon runs is found without a restart. `bin_dir` stays first, so
/// the app's `natamux` wins.
pub fn with_registry_path(env: &mut Env, bin_dir: Option<&str>) {
    if cfg!(windows)
        && let Some(registry) = registry_path(env)
    {
        add_registry_path(env, &registry, bin_dir);
    }
}

fn add_registry_path(env: &mut Env, registry: &str, bin_dir: Option<&str>) {
    let key = path_key(env, true);
    let inherited = env.get(&key).map(String::as_str).unwrap_or("");
    let mut merged = merge_paths(inherited, registry);
    if let Some(bin_dir) = bin_dir {
        merged = merge_paths(&merged, bin_dir);
    }
    // A second `PATH` beside `Path` would make the shell pick one of the two at random.
    env.retain(|name, _| !name.eq_ignore_ascii_case("PATH"));
    env.insert(key, merged);
}

/// Machine PATH, then user PATH. `reg` ships with Windows, so no registry crate is needed.
fn registry_path(env: &Env) -> Option<String> {
    let keys = [
        r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
        r"HKCU\Environment",
    ];
    let system_root = std::env::var_os("SystemRoot")?;
    let mut parts = Vec::new();
    for key in keys {
        // The full path: the PATH being repaired must not decide which `reg` runs.
        let reg = Path::new(&system_root).join(r"System32\reg.exe");
        let output = std::process::Command::new(reg)
            .args(["query", key, "/v", "Path"])
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&output.stdout);
        if let Some(value) = parse_reg_path(&text) {
            parts.push(expand_vars(value, env));
        }
    }
    (!parts.is_empty()).then(|| parts.join(";"))
}

/// The name of the PATH variable. On Windows it is usually `Path`.
pub(crate) fn path_key(env: &Env, windows: bool) -> String {
    env.keys()
        .find(|name| windows && name.eq_ignore_ascii_case("PATH"))
        .cloned()
        .unwrap_or_else(|| "PATH".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> Env {
        pairs
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect()
    }

    #[test]
    fn reads_the_settings_with_their_defaults() {
        let config = load_config(&env(&[]), Path::new("/work")).unwrap();
        assert_eq!((config.host.as_str(), config.port), ("127.0.0.1", 4317));
        assert_eq!(config.data_dir, Path::new("/work/.natamux"));
        assert_eq!(config.worktrees_dir, Path::new("/work/.natamux/worktrees"));
        assert!(config.token_was_generated && config.token.len() == 32);

        let set = env(&[
            ("NATAMUX_PORT", " 8080 "),
            ("NATAMUX_HOST", "0.0.0.0"),
            ("NATAMUX_ALLOW_REMOTE_BIND", "1"),
            ("NATAMUX_DATA_DIR", "/data"),
            ("NATAMUX_TOKEN", "secret"),
        ]);
        let config = load_config(&set, Path::new("/work")).unwrap();
        assert_eq!((config.host.as_str(), config.port), ("0.0.0.0", 8080));
        assert_eq!(config.worktrees_dir, Path::new("/data/worktrees"));
        assert_eq!(
            (config.token.as_str(), config.token_was_generated),
            ("secret", false)
        );
    }

    #[test]
    fn allows_the_loopback_names_the_bound_host_and_the_listed_names() {
        let hosts = |pairs: &[(&str, &str)]| {
            load_config(&env(pairs), Path::new("/"))
                .unwrap()
                .allowed_hosts
        };
        assert_eq!(hosts(&[]), ["127.0.0.1", "localhost", "::1"]);
        assert_eq!(
            hosts(&[
                ("NATAMUX_HOST", "0.0.0.0"),
                ("NATAMUX_ALLOW_REMOTE_BIND", "1"),
                ("NATAMUX_ALLOWED_HOSTS", " Daemon, web ,,localhost"),
            ]),
            ["127.0.0.1", "localhost", "::1", "daemon", "web"]
        );
        assert_eq!(
            hosts(&[
                ("NATAMUX_HOST", "10.0.0.5"),
                ("NATAMUX_ALLOW_REMOTE_BIND", "1"),
            ]),
            ["127.0.0.1", "localhost", "::1", "10.0.0.5"]
        );
    }

    #[test]
    fn reads_the_default_project_folder() {
        let config = |pairs: &[(&str, &str)]| load_config(&env(pairs), Path::new("/")).unwrap();
        assert_eq!(config(&[]).repo_dir, None);
        assert_eq!(config(&[("NATAMUX_REPO_DIR", "  ")]).repo_dir, None);
        assert_eq!(
            config(&[("NATAMUX_REPO_DIR", " /repo ")]).repo_dir,
            Some(PathBuf::from("/repo"))
        );
    }

    #[test]
    fn reads_the_command_and_words_of_each_agent() {
        let set = env(&[
            ("NATAMUX_CLAUDE_COMMAND", "/opt/fake-agent.sh"),
            ("NATAMUX_CODEX_ARGS", "--model x"),
            ("NATAMUX_KIRO_COMMAND", "/opt/kiro-cli"),
            ("NATAMUX_OPENCODE_ARGS", "--port 0"),
            ("NATAMUX_BIN_DIR", "/app/bin"),
        ]);
        let config = load_config(&set, Path::new("/")).unwrap().agents;
        assert_eq!(config.programs["claude-code"], "/opt/fake-agent.sh");
        assert_eq!(config.extra_args["codex"], "--model x");
        assert_eq!(config.programs["kiro"], "/opt/kiro-cli");
        assert_eq!(config.extra_args["opencode"], "--port 0");
        assert_eq!(config.programs.len() + config.extra_args.len(), 4);
        assert_eq!(config.bin_dir.as_deref(), Some("/app/bin"));
    }

    #[test]
    fn a_minute_of_the_idle_pause_is_a_minute_unless_a_test_shortens_it() {
        let minute = |pairs: &[(&str, &str)]| {
            load_config(&env(pairs), Path::new("/"))
                .unwrap()
                .idle_minute_ms
        };
        assert_eq!(minute(&[]), 60_000);
        assert_eq!(minute(&[("NATAMUX_IDLE_MINUTE_MS", " 200 ")]), 200);
        for bad in ["0", "-5", "soon"] {
            assert_eq!(minute(&[("NATAMUX_IDLE_MINUTE_MS", bad)]), 60_000, "{bad}");
        }
    }

    #[test]
    fn refuses_a_port_that_is_not_one() {
        for bad in ["http", "70000", "1.5", "-1"] {
            let error = load_config(&env(&[("NATAMUX_PORT", bad)]), Path::new("/")).err();
            assert_eq!(
                error,
                Some(format!("NATAMUX_PORT must be a port number, got \"{bad}\""))
            );
        }
    }

    #[test]
    fn refuses_a_host_that_is_not_loopback_unless_remote_bind_is_allowed() {
        let load = |pairs: &[(&str, &str)]| load_config(&env(pairs), Path::new("/"));
        for host in ["0.0.0.0", "10.0.0.5", "::", "example.com"] {
            let error = load(&[("NATAMUX_HOST", host)]).err().unwrap_or_default();
            assert!(error.contains("NATAMUX_HOST"), "{host}: {error}");
            assert!(
                error.contains("NATAMUX_ALLOW_REMOTE_BIND=1"),
                "{host}: {error}"
            );
            for not_one in ["0", "true", "yes", ""] {
                let pairs = [
                    ("NATAMUX_HOST", host),
                    ("NATAMUX_ALLOW_REMOTE_BIND", not_one),
                ];
                assert!(load(&pairs).is_err(), "{host} {not_one}");
            }
            let allowed = [("NATAMUX_HOST", host), ("NATAMUX_ALLOW_REMOTE_BIND", "1")];
            assert_eq!(load(&allowed).unwrap().host, host);
        }
        for host in ["127.0.0.1", "localhost", "LocalHost", "::1", "127.0.0.2"] {
            assert_eq!(load(&[("NATAMUX_HOST", host)]).unwrap().host, host);
        }
    }

    #[test]
    fn shells_get_the_address_and_a_locale_but_never_the_daemon_token() {
        let out = shell_env(
            &env(&[("NATAMUX_TOKEN", "daemon")]),
            "http://127.0.0.1:4317",
        );
        assert!(!out.contains_key("NATAMUX_TOKEN"));
        assert_eq!(out["NATAMUX_URL"], "http://127.0.0.1:4317");
        assert_eq!(out["LANG"], "C.UTF-8");
        let set = shell_env(&env(&[("LC_ALL", "vi_VN.UTF-8")]), "u");
        assert!(!set.contains_key("LANG"));
    }

    #[test]
    fn task_shells_find_the_sibling_rust_cli_first() {
        let set = env(&[("NATAMUX_BIN_DIR", "/app/bin"), ("PATH", "/usr/bin")]);
        let out = shell_env(&set, "http://127.0.0.1:4317");
        let separator = if cfg!(windows) { ';' } else { ':' };
        assert_eq!(out["PATH"], format!("/app/bin{separator}/usr/bin"));
    }

    // Regression: the Windows key `Path` was missed, so the shell got `PATH` with only the bin
    // folder beside the full `Path`, and found either no agent CLI or no `natamux`.
    #[test]
    fn task_shells_keep_the_windows_path_name_and_get_one_path() {
        let bin = r"C:\Natamux\bin";
        let set = env(&[("NATAMUX_BIN_DIR", bin), ("Path", r"C:\Windows;C:\tools")]);
        let out = shell_env_on(&set, "u", true);
        let paths: Vec<_> = out
            .keys()
            .filter(|name| name.eq_ignore_ascii_case("PATH"))
            .collect();
        assert_eq!(paths, ["Path"]);
        assert_eq!(out["Path"], format!(r"{bin};C:\Windows;C:\tools"));

        let none = shell_env_on(&env(&[("NATAMUX_BIN_DIR", bin)]), "u", true);
        assert_eq!(none["PATH"], bin);

        // Names are case-sensitive on macOS and Linux, so `Path` there is not the PATH.
        let unix = env(&[("NATAMUX_BIN_DIR", "/app/bin"), ("Path", "/x")]);
        let out = shell_env_on(&unix, "u", false);
        assert_eq!(out["PATH"], "/app/bin");
        assert_eq!(out["Path"], "/x");
    }

    // Regression: a shell started with an old PATH did not find `tailscale`, which a fresh
    // PowerShell finds through the registry PATH. T-0472: the registry is read at each shell
    // start, not once at daemon start, so the merge runs on the spawn env.
    #[test]
    fn task_shells_add_the_registry_folders_once_with_the_bin_folder_first() {
        let bin = r"C:\Natamux\bin";
        let set = env(&[
            ("NATAMUX_BIN_DIR", bin),
            ("Path", r"C:\extra;C:\Windows;C:\tools\"),
        ]);
        let registry = r"c:\windows;C:\Program Files\Tailscale;;C:\tools;%SystemRoot%\x";
        let mut out = shell_env_on(&set, "u", true);
        add_registry_path(&mut out, registry, Some(bin));
        let paths: Vec<_> = out
            .keys()
            .filter(|name| name.eq_ignore_ascii_case("PATH"))
            .collect();
        assert_eq!(paths, ["Path"]);
        assert_eq!(
            out["Path"],
            format!(
                r"{bin};c:\windows;C:\Program Files\Tailscale;C:\tools;%SystemRoot%\x;C:\extra"
            )
        );
    }

    #[test]
    fn registry_entries_expand_variables_and_parse_from_reg_output() {
        let set = env(&[("SystemRoot", r"C:\Windows")]);
        assert_eq!(
            expand_vars(r"%SYSTEMROOT%\a;%NOPE%;50%", &set),
            r"C:\Windows\a;%NOPE%;50%"
        );
        let out =
            "\r\nHKEY_CURRENT_USER\\Environment\r\n    Path    REG_EXPAND_SZ    C:\\a;C:\\b c\r\n";
        assert_eq!(parse_reg_path(out), Some(r"C:\a;C:\b c"));
        assert_eq!(parse_reg_path("    Other    REG_SZ    x"), None);
    }

    // Regression (T-0469 B6): an empty PATH left a trailing `:`, which means the current folder.
    #[test]
    fn an_empty_or_missing_path_becomes_the_bin_folder_alone() {
        let none = shell_env_on(&env(&[("NATAMUX_BIN_DIR", "/x")]), "u", false);
        assert_eq!(none["PATH"], "/x");
        let empty = shell_env_on(&env(&[("NATAMUX_BIN_DIR", "/x"), ("PATH", "")]), "u", false);
        assert_eq!(empty["PATH"], "/x");
    }
}
