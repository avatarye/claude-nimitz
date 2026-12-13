//! The Admiralty web page on this machine (`admiralty serve`): what it keeps
//! between runs (its port and token, so its URL stays the same), whether one
//! runs here, and the start every nimitz command makes when none does.
//!
//! Its files are under `NIMITZ_STATE`, this machine's own: `NIMITZ_HOME` may
//! be shared between machines, and a pid there may name a process anywhere.
//! A test, a sandbox and a development build never start a server
//! (`off_reason`).

use crate::env::Env;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};

/// The port of a first start (`--port` changes the kept one).
pub const DEFAULT_PORT: u16 = 7690;
/// A start this recent may still be loading its first look (up to 30 s):
/// no second one.
pub const STARTING_S: f64 = 60.0;
/// A start that left no running server is tried again after this long.
pub const RETRY_S: f64 = 600.0;
/// `0`/`off` turns the start off; `1`/`on` turns it on, also from a
/// development build (the tests of this start).
pub const SWITCH: &str = "NIMITZ_ADMIRALTY_WEB";
/// The `admiralty` binary to start (a test's stand-in).
pub const BIN_VAR: &str = "NIMITZ_ADMIRALTY_BIN";

/// `NIMITZ_STATE/admiralty-serve.json` (mode 0600): written by a live
/// `admiralty serve`, read by nimitz.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Record {
    /// the port every start listens on (the last non-zero `--port`)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    /// the token every start uses
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    /// the running server: its process, when that process was born (epoch
    /// ms, `os::process_birth_ms`) and its URL; none once it stopped
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub born_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Linux: its start in clock ticks since boot, and that boot's id
    /// (`born_ms` moves with a wall-clock step; these never do)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_ticks: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boot_id: Option<String>,
}

pub fn record_path(env: &Env) -> PathBuf {
    env.state.join("admiralty-serve.json")
}

/// When nimitz last started a server (epoch seconds, the file's text).
pub fn start_marker_path(env: &Env) -> PathBuf {
    env.state.join("admiralty-serve.start")
}

/// What the last server nimitz started printed.
pub fn log_path(env: &Env) -> PathBuf {
    env.state.join("admiralty-serve.log")
}

/// `NIMITZ_STATE/admiralty-web.json`: the running server's URL and token, for
/// a host (Acto). This machine's own: in a home that several machines share
/// (a synced folder), each one's server wrote over the others' and the sync
/// made conflicted copies.
pub fn discovery_path(env: &Env) -> PathBuf {
    env.state.join("admiralty-web.json")
}

/// Where 0.7.26 and older kept the discovery file: `NIMITZ_HOME`.
pub fn legacy_discovery_path(env: &Env) -> PathBuf {
    env.home.join("admiralty-web.json")
}

/// Remove the discovery files 0.7.26 and older left in `NIMITZ_HOME`: the
/// file and a sync's conflicted copies of it (`admiralty-web (...).json`).
/// Each names a server on some machine; none is read any more but by
/// `adopt`, which checks the pid here. Returns what was removed.
pub fn clean_legacy(env: &Env) -> Vec<PathBuf> {
    let mut gone = vec![];
    for e in std::fs::read_dir(&env.home).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let legacy = name == "admiralty-web.json" || (name.starts_with("admiralty-web (") && name.ends_with(").json"));
        if legacy && e.path().is_file() && std::fs::remove_file(e.path()).is_ok() {
            gone.push(e.path());
        }
    }
    gone
}

pub fn url(port: u16, token: &str) -> String {
    format!("http://127.0.0.1:{port}/?t={token}")
}

pub fn read(env: &Env) -> Option<Record> {
    serde_json::from_slice(&std::fs::read(record_path(env)).ok()?).ok()
}

pub fn write(env: &Env, r: &Record) -> Result<(), String> {
    let text = serde_json::to_string_pretty(r).map_err(|e| e.to_string())?;
    write_private(&record_path(env), &format!("{text}\n"))
}

/// Write `path` whole or not at all, readable by this user only.
pub fn write_private(path: &Path, text: &str) -> Result<(), String> {
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = dir.join(format!(".{name}.tmp-{}", std::process::id()));
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut f = o.open(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
    f.write_all(text.as_bytes()).map_err(|e| format!("{}: {e}", tmp.display()))?;
    drop(f);
    crate::os::replace(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("{}: {e}", path.display())
    })
}

/// A token: 32 hex characters from the OS's random source.
pub fn new_token() -> Result<String, String> {
    let mut b = [0u8; 16];
    crate::os::random(&mut b).map_err(|e| format!("no random source for the token: {e}"))?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// A token a URL carries as it is: 1 to 128 of `A-Z a-z 0-9 - _ . ~`.
pub fn token_valid(t: &str) -> bool {
    !t.is_empty() && t.len() <= 128 && t.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.~".contains(&b))
}

/// This boot's id (Linux: `/proc/sys/kernel/random/boot_id`).
fn boot_id() -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        std::fs::read_to_string("/proc/sys/kernel/random/boot_id").ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

/// Is `pid` the process the record names? Linux: the same start ticks in the
/// same boot; elsewhere the same birth (within 2 s); where neither can be
/// read, alive and an `admiralty`.
fn same_process(r: &Record, pid: i64) -> bool {
    if !crate::os::pid_alive(pid) {
        return false;
    }
    if let (Some(ticks), Some(boot)) = (r.start_ticks, r.boot_id.as_deref()) {
        return boot_id().as_deref() == Some(boot) && crate::os::start_ticks(pid) == Some(ticks);
    }
    match (crate::os::process_birth_ms(pid), r.born_ms) {
        (Some(a), Some(b)) => (a - b).abs() <= 2000,
        _ => is_admiralty(pid),
    }
}

/// `pid`'s identity, as a record keeps it.
fn identify(r: &mut Record, pid: i64) {
    r.pid = Some(pid);
    r.born_ms = crate::os::process_birth_ms(pid);
    r.start_ticks = crate::os::start_ticks(pid);
    r.boot_id = r.start_ticks.and_then(|_| boot_id());
}

fn forget_process(r: &mut Record) {
    (r.pid, r.born_ms, r.url, r.start_ticks, r.boot_id) = (None, None, None, None, None);
}

/// Does process `pid` run an `admiralty` binary (also one replaced on disk
/// since: `admiralty (deleted)`)?
fn is_admiralty(pid: i64) -> bool {
    crate::os::exe_of(pid).is_some_and(|e| Path::new(&e).file_name().is_some_and(|n| n.to_string_lossy().starts_with("admiralty")))
}

/// The server running on this machine, from its record.
pub fn running(env: &Env) -> Option<Record> {
    let r = read(env)?;
    (r.url.is_some() && same_process(&r, r.pid?)).then_some(r)
}

/// This process is the running server: what a live `admiralty serve` writes
/// once it listens. A non-zero `asked` port becomes the kept one.
pub fn mark_running(env: &Env, asked: Option<u16>, port: u16, token: &str) -> Result<(), String> {
    let mut r = read(env).unwrap_or_default();
    if let Some(p) = asked.filter(|p| *p != 0) {
        r.port = Some(p);
    }
    r.token = Some(token.to_string());
    identify(&mut r, std::process::id() as i64);
    r.url = Some(url(port, token));
    write(env, &r)
}

/// The server stops: its record keeps the port and the token (if the record
/// is still this process's).
pub fn mark_stopped(env: &Env) {
    let Some(mut r) = read(env) else { return };
    if r.pid == Some(std::process::id() as i64) {
        forget_process(&mut r);
        let _ = write(env, &r);
    }
}

/// Stop the server this machine runs (its record's process), if one does:
/// SIGTERM, so it removes its discovery file and keeps its port and token
/// (Windows: `taskkill /F`). Its pid, when there was one.
pub fn stop_running(env: &Env) -> Option<i64> {
    let pid = running(env)?.pid?;
    #[cfg(unix)]
    unsafe {
        libc::kill(pid as libc::pid_t, libc::SIGTERM);
    }
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("taskkill").args(["/PID", &pid.to_string(), "/F"]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
    }
    Some(pid)
}

/// A server started by an admiralty that keeps no record (0.7.24 and
/// older): the discovery file names it, and that pid here is an
/// `admiralty` born before the file was written. Its port and token become
/// the kept ones, so its URL outlives it.
pub fn adopt(env: &Env) -> Option<Record> {
    if record_path(env).exists() {
        return None;
    }
    let file = [discovery_path(env), legacy_discovery_path(env)].into_iter().find(|p| p.exists())?;
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    let pid = v.get("pid")?.as_i64()?;
    let port = u16::try_from(v.get("port")?.as_u64()?).ok().filter(|p| *p != 0)?;
    let token = v.get("token")?.as_str().filter(|t| token_valid(t))?.to_string();
    let written_ms = (v.get("started_at")?.as_f64()? * 1000.0) as i64;
    if !crate::os::pid_alive(pid) || !is_admiralty(pid) {
        return None;
    }
    if crate::os::process_birth_ms(pid).is_some_and(|b| b > written_ms + 2000) {
        return None;
    }
    let mut r = Record { port: Some(port), url: Some(url(port, &token)), token: Some(token), ..Default::default() };
    identify(&mut r, pid);
    write(env, &r).ok()?;
    Some(r)
}

/// The switch's word: `Some(true)` on, `Some(false)` off, `None` unset.
fn switch(vars: &HashMap<String, String>) -> Option<bool> {
    match vars.get(SWITCH).map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("0" | "off" | "false" | "no") => Some(false),
        Some("1" | "on" | "true" | "yes") => Some(true),
        _ => None,
    }
}

/// Is `exe` a development build: in cargo's target folder (it holds
/// `CACHEDIR.TAG`)? Tests run those.
pub fn dev_build(exe: &Path) -> bool {
    exe.ancestors().skip(1).take(4).any(|d| d.join("CACHEDIR.TAG").is_file())
}

/// Why this nimitz starts no server, if it does not: the switch, this
/// machine's setting (`nimitz machine set <label> --admiralty-web off`), a
/// development build.
pub fn off_reason(env: &Env, vars: &HashMap<String, String>, exe: Option<&Path>) -> Option<String> {
    match switch(vars) {
        Some(false) => return Some(format!("{SWITCH} is off")),
        Some(true) => return None,
        None => {}
    }
    if crate::provider::settings(env).is_ok_and(|s| s.admiralty_web == Some(false)) {
        return Some("it is off on this machine".into());
    }
    if exe.is_some_and(dev_build) {
        return Some("this nimitz is a development build (in cargo's target folder)".into());
    }
    None
}

/// The `admiralty` to start: `NIMITZ_ADMIRALTY_BIN`, else the one beside
/// this nimitz, else PATH's, else `~/.cargo/bin`'s.
pub fn admiralty_bin(vars: &HashMap<String, String>, exe: Option<&Path>) -> Option<PathBuf> {
    if let Some(b) = vars.get(BIN_VAR).filter(|b| !b.is_empty()) {
        return Some(PathBuf::from(b)).filter(|p| p.is_file());
    }
    let name = crate::os::exe_name("admiralty");
    exe.and_then(Path::parent)
        .map(|d| d.join(&name))
        .filter(|p| p.is_file())
        .or_else(|| crate::env::which("admiralty").map(PathBuf::from))
        .or_else(|| vars.get("HOME").map(|h| Path::new(h).join(".cargo").join("bin").join(&name)).filter(|p| p.is_file()))
}

/// The server's env: the caller's, minus what makes it someone. A member's
/// labels, its Herdr pane and session, Claude Code's per-session variables
/// (`claude::session_state_var`, as for every `claude` nimitz starts) and a
/// terminal's or Acto's pane would make every action it runs that member's,
/// in that pane; the server takes the Herdr server from the fleet's record
/// instead, as one started over ssh. The user's own config passes
/// (`ANTHROPIC_*`, `CLAUDE_CODE_*` such as a provider, `AWS_*`, proxies,
/// `CLAUDE_CONFIG_DIR`): the jobs its actions start, and a Claude Code daemon
/// its first look may start, run as the user's own commands would.
pub fn serve_env(vars: &HashMap<String, String>) -> HashMap<String, String> {
    vars.iter()
        .filter(|(k, _)| {
            // (Windows env names arrive upper-cased: `os::env_vars`)
            let u = k.to_ascii_uppercase();
            let herdr_install = u == "HERDR_BIN_PATH" || u == "HERDR_CONFIG_PATH";
            let gone = (crate::claude::session_state_var(&u) && !herdr_install)
                || ["TMUX", "ZELLIJ", "ACTO_"].iter().any(|p| u.starts_with(p))
                || (u.starts_with("ADMIRALTY_") && u != "ADMIRALTY_STATE")
                || u == SWITCH
                || u == BIN_VAR;
            !gone
        })
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

/// What `ensure` found or did.
#[derive(Clone, Debug, PartialEq)]
pub enum Start {
    /// not started, and why (`off_reason`)
    Off(String),
    /// one runs (also one adopted from the discovery file)
    Running(Record),
    /// nimitz started one less than `STARTING_S` ago: it may still be loading
    Starting,
    /// nimitz started one at this time (epoch s) and none runs: tried again
    /// `RETRY_S` after
    Failed(f64),
    /// no `admiralty` binary here
    NoBinary,
    /// none runs, and nothing stops a start: the next nimitz command starts
    /// one (`look` only)
    Stopped,
    /// started now, at this URL
    Started(String),
    Error(String),
}

/// When nimitz last started a server (epoch seconds).
pub fn last_start(env: &Env) -> Option<f64> {
    std::fs::read_to_string(start_marker_path(env)).ok()?.trim().parse().ok()
}

/// Make sure the web page runs on this machine: nothing when one runs or
/// the start is off; else `admiralty serve` in the background, detached,
/// with `serve_env`, its output in `log_path`, once per `RETRY_S` at most.
/// The port and token are kept first (a new token when none), so the URL is
/// known before the server answers. Every nimitz command but the hook calls
/// it; where one runs, it reads one small file.
pub fn ensure(env: &Env, vars: &HashMap<String, String>, exe: Option<&Path>) -> Start {
    decide(env, vars, exe, true)
}

/// What `ensure` would find, changing nothing (`doctor`): never `Started`.
pub fn look(env: &Env, vars: &HashMap<String, String>, exe: Option<&Path>) -> Start {
    decide(env, vars, exe, false)
}

fn decide(env: &Env, vars: &HashMap<String, String>, exe: Option<&Path>, act: bool) -> Start {
    if switch(vars) == Some(false) {
        return Start::Off(format!("{SWITCH} is off"));
    }
    if let Some(r) = running(env).or_else(|| if act { adopt(env) } else { None }) {
        return Start::Running(r);
    }
    if let Some(why) = off_reason(env, vars, exe) {
        return Start::Off(why);
    }
    let now = crate::evidence::now();
    if let Some(at) = last_start(env) {
        if now - at < STARTING_S {
            return Start::Starting;
        }
        if now - at < RETRY_S {
            return Start::Failed(at);
        }
    }
    let Some(bin) = admiralty_bin(vars, exe) else { return Start::NoBinary };
    if !act {
        return Start::Stopped;
    }
    let mut r = read(env).unwrap_or_default();
    if r.token.as_deref().is_none_or(|t| !token_valid(t)) {
        match new_token() {
            Ok(t) => r.token = Some(t),
            Err(e) => return Start::Error(e),
        }
        forget_process(&mut r);
        if let Err(e) = write(env, &r) {
            return Start::Error(e);
        }
    }
    if let Err(e) = write_private(&start_marker_path(env), &format!("{now}\n")) {
        return Start::Error(e);
    }
    match spawn(env, vars, &bin) {
        Ok(()) => Start::Started(url(r.port.unwrap_or(DEFAULT_PORT), r.token.as_deref().unwrap_or_default())),
        Err(e) => Start::Error(e),
    }
}

fn spawn(env: &Env, vars: &HashMap<String, String>, bin: &Path) -> Result<(), String> {
    let log = log_path(env);
    // this user's only: the server prints its URL, token and all
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let out = o.open(&log).map_err(|e| format!("{}: {e}", log.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&log, std::fs::Permissions::from_mode(0o600));
    }
    let err = out.try_clone().map_err(|e| e.to_string())?;
    let mut c = std::process::Command::new(bin);
    c.arg("serve").env_clear().envs(serve_env(vars)).current_dir(&env.state).stdin(std::process::Stdio::null()).stdout(out).stderr(err);
    // its own session, and no one's child (a double fork): it outlives the
    // command, the terminal and the hook's group, and a command that stays
    // (an attach) never holds it as a zombie
    crate::os::spawn_detached(&mut c).map_err(|e| format!("{}: {e}", bin.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> (tempfile::TempDir, Env) {
        let d = tempfile::tempdir().unwrap();
        let env = crate::sandbox::env(d.path());
        std::fs::create_dir_all(&env.state).unwrap();
        (d, env)
    }

    #[test]
    fn a_record_keeps_port_and_token_after_its_server_stopped() {
        let (_d, env) = world();
        mark_running(&env, Some(7691), 7691, "abc").unwrap();
        let r = running(&env).expect("this process is the running server");
        assert_eq!((r.port, r.token.as_deref(), r.url.as_deref()), (Some(7691), Some("abc"), Some("http://127.0.0.1:7691/?t=abc")));
        mark_stopped(&env);
        assert_eq!(running(&env), None);
        assert_eq!(read(&env), Some(Record { port: Some(7691), token: Some("abc".into()), ..Default::default() }));
        // --port 0 (a free one) keeps the kept port
        mark_running(&env, Some(0), 40123, "abc").unwrap();
        assert_eq!(read(&env).unwrap().port, Some(7691));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(record_path(&env)).unwrap().permissions().mode() & 0o777, 0o600);
        }
    }

    #[test]
    fn a_record_of_a_process_that_is_gone_or_another_runs_nothing() {
        let (_d, env) = world();
        let me = std::process::id() as i64;
        let born = crate::os::process_birth_ms(me);
        write(&env, &Record { port: Some(1), token: Some("t".into()), pid: Some(me), born_ms: born.map(|b| b - 60_000), url: Some(url(1, "t")), ..Default::default() }).unwrap();
        if born.is_some() {
            assert_eq!(running(&env), None, "a pid reused by a process born later is not the server");
        }
        write(&env, &Record { pid: Some(i32::MAX as i64 - 7), url: Some(url(1, "t")), ..Default::default() }).unwrap();
        assert_eq!(running(&env), None);
        // Linux: start ticks and the boot decide, whatever the wall clock did since
        if let (Some(ticks), Some(boot)) = (crate::os::start_ticks(me), boot_id()) {
            let r = Record { pid: Some(me), url: Some(url(1, "t")), born_ms: Some(1), start_ticks: Some(ticks), boot_id: Some(boot.clone()), ..Default::default() };
            write(&env, &r).unwrap();
            assert!(running(&env).is_some(), "a birth off by a clock step does not matter");
            write(&env, &Record { start_ticks: Some(ticks + 1), ..r.clone() }).unwrap();
            assert_eq!(running(&env), None);
            write(&env, &Record { boot_id: Some("another-boot".into()), ..r }).unwrap();
            assert_eq!(running(&env), None);
        }
    }

    #[test]
    fn the_switch_and_a_development_build_turn_the_start_off() {
        let (d, env) = world();
        let vars = |v: &str| HashMap::from([(SWITCH.to_string(), v.to_string())]);
        assert_eq!(ensure(&env, &vars("off"), None), Start::Off(format!("{SWITCH} is off")));
        let target = d.path().join("target");
        std::fs::create_dir_all(target.join("debug")).unwrap();
        std::fs::write(target.join("CACHEDIR.TAG"), "Signature: 8a477f597d28d172789f06886806bc55").unwrap();
        let exe = target.join("debug").join("nimitz");
        assert!(off_reason(&env, &HashMap::new(), Some(&exe)).is_some_and(|w| w.contains("development build")));
        assert_eq!(off_reason(&env, &vars("1"), Some(&exe)), None, "on by the switch, also from a development build");
        assert!(!dev_build(&d.path().join("bin").join("nimitz")));
    }

    #[test]
    fn the_server_env_drops_who_the_caller_is() {
        let vars: HashMap<String, String> = [
            ("HOME", "/h"),
            ("PATH", "/bin"),
            ("LC_ALL", "C"),
            ("NIMITZ_HOME", "/n"),
            ("NIMITZ_ID", "F/SQ/SHIP"),
            ("NIMITZ_ROLE", "ship"),
            ("NIMITZ_HERDR_SESSION", "s"),
            ("NIMITZ_HERDR_SOCKET", "/s"),
            ("HERDR_PANE_ID", "p1"),
            ("HERDR_SOCKET_PATH", "/x"),
            ("HERDR_BIN_PATH", "/opt/herdr"),
            ("CLAUDECODE", "1"),
            ("CLAUDE_CODE_SESSION_ID", "s"),
            ("TMUX", "x"),
            ("ACTO_SESSION_ID", "a"),
            ("ADMIRALTY_ACTO_PANE", "p"),
            ("ADMIRALTY_STATE", "/ui.json"),
            (SWITCH, "1"),
            (BIN_VAR, "/a"),
            // the user's own config: what a job its actions start must run with
            ("ANTHROPIC_BASE_URL", "https://gw"),
            ("CLAUDE_CODE_USE_BEDROCK", "1"),
            ("AWS_REGION", "us-west-2"),
            ("HTTPS_PROXY", "http://proxy:3128"),
            ("CLAUDE_CONFIG_DIR", "/cc"),
            ("ComSpec", "C:\\cmd.exe"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
        let mut kept: Vec<String> = serve_env(&vars).into_keys().collect();
        kept.sort();
        assert_eq!(
            kept,
            ["ADMIRALTY_STATE", "ANTHROPIC_BASE_URL", "AWS_REGION", "CLAUDE_CODE_USE_BEDROCK", "CLAUDE_CONFIG_DIR", "ComSpec", "HERDR_BIN_PATH", "HOME", "HTTPS_PROXY", "LC_ALL", "NIMITZ_HOME", "PATH"]
        );
    }

    #[test]
    fn this_machines_setting_turns_the_start_off_and_on() {
        let (_d, env) = world();
        let me = crate::provider::this_machine(&env).unwrap();
        let apply = |w: &str| {
            let p = crate::provider::plan_machine_set_with(&env, &me, None, None, None, Some(w));
            assert!(crate::config::apply_config_plan(&env, &p).verified, "{p:?}");
        };
        assert!(!crate::provider::plan_machine_set_with(&env, &me, None, None, None, Some("maybe")).ok());
        apply("off");
        let m = crate::provider::load_machines(&env.home).unwrap();
        assert_eq!((m.machines[&me].admiralty_web, m.min_nimitz.as_deref()), (Some(false), Some(crate::provider::ADMIRALTY_WEB_MIN_NIMITZ)));
        assert_eq!(off_reason(&env, &HashMap::new(), None).as_deref(), Some("it is off on this machine"));
        assert_eq!(off_reason(&env, &HashMap::from([(SWITCH.to_string(), "on".to_string())]), None), None, "the switch wins");
        // on is the default: nothing is written for it
        apply("on");
        assert!(!crate::provider::load_machines(&env.home).unwrap().machines.contains_key(&me));
        assert_eq!(off_reason(&env, &HashMap::new(), None), None);
    }

    /// A server an older admiralty started (no record): the discovery file
    /// names it, and its port and token become the kept ones.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_server_without_a_record_is_adopted_from_the_discovery_file() {
        let (d, env) = world();
        let fake = d.path().join("admiralty");
        std::fs::copy("/bin/sleep", &fake).unwrap();
        let mut child = std::process::Command::new(&fake).arg("30").spawn().unwrap();
        let disc = |pid: u32, at: f64| {
            std::fs::create_dir_all(&env.home).unwrap();
            let v = serde_json::json!({"url": url(7691, "c0ffee"), "port": 7691, "token": "c0ffee", "pid": pid, "started_at": at});
            // where 0.7.26 and older wrote it
            std::fs::write(legacy_discovery_path(&env), v.to_string()).unwrap();
        };
        // written before that process was born: another process's pid
        disc(child.id(), crate::evidence::now() - 3600.0);
        assert_eq!(adopt(&env), None);
        disc(child.id(), crate::evidence::now() + 1.0);
        let r = adopt(&env).expect("adopted");
        assert_eq!((r.port, r.token.as_deref(), r.pid), (Some(7691), Some("c0ffee"), Some(child.id() as i64)));
        assert_eq!(running(&env), Some(r.clone()));
        assert_eq!(ensure(&env, &HashMap::new(), None), Start::Running(r));
        // once a record exists, the discovery file is not read again
        assert_eq!(adopt(&env), None);
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(running(&env), None);
        assert_eq!(read(&env).unwrap().token.as_deref(), Some("c0ffee"), "the token outlives the server");
    }

    #[test]
    fn the_discovery_file_is_this_machines_and_the_shared_homes_copies_are_cleaned() {
        let (_d, env) = world();
        assert!(discovery_path(&env).starts_with(&env.state), "never in a home machines may share");
        std::fs::create_dir_all(&env.home).unwrap();
        for n in ["admiralty-web.json", "admiralty-web (1).json", "admiralty-web (Some Mac's conflicted copy 2026-12-08).json", "admiralty-ui.json", "fleet.toml"] {
            std::fs::write(env.home.join(n), "{}").unwrap();
        }
        let mut gone: Vec<String> = clean_legacy(&env).iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        gone.sort();
        assert_eq!(gone, ["admiralty-web (1).json", "admiralty-web (Some Mac's conflicted copy 2026-12-08).json", "admiralty-web.json"]);
        assert!(env.home.join("admiralty-ui.json").exists() && env.home.join("fleet.toml").exists());
    }

    #[test]
    fn tokens_are_what_a_url_carries_as_it_is() {
        assert!(token_valid(&new_token().unwrap()));
        assert!(token_valid("0123456789abcdef0123456789abcdef01234567"));
        assert!(!token_valid(""));
        assert!(!token_valid("a b"));
        assert!(!token_valid("a&b=c"));
        assert!(!token_valid(&"a".repeat(129)));
    }
}
