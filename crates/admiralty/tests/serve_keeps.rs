//! `admiralty serve` keeps its port and token (`nimitz_core::admiralty_web`),
//! so its URL outlives it; and a nimitz command starts it, on that URL, when
//! none runs. The real binaries, in a sandbox, on a free port.
#![cfg(unix)]

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Once;
use std::time::{Duration, Instant};

const BIN: &str = env!("CARGO_BIN_EXE_admiralty");

/// Build the CLI once (as `cli_drift`).
fn nimitz() -> PathBuf {
    static BUILD: Once = Once::new();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let target = std::env::var_os("CARGO_TARGET_DIR").map(PathBuf::from).map(|t| root.join(t)).unwrap_or_else(|| root.join("target"));
    let bin = target.join("debug").join("nimitz");
    BUILD.call_once(|| {
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let st = std::process::Command::new(cargo).args(["build", "-q", "-p", "nimitz"]).current_dir(&root).status().unwrap();
        assert!(st.success(), "cargo build -p nimitz");
    });
    bin
}

/// Stops a server by its pid, also when an assertion fails first.
struct Stop(i64);

impl Drop for Stop {
    fn drop(&mut self) {
        let _ = std::process::Command::new("kill").arg(self.0.to_string()).status();
    }
}

fn get(port: u16, path: &str, token: Option<&str>) -> u16 {
    let Ok(mut s) = std::net::TcpStream::connect(("127.0.0.1", port)) else { return 0 };
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let auth = token.map(|t| format!("X-Admiralty-Token: {t}\r\n")).unwrap_or_default();
    write!(s, "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{auth}Connection: close\r\n\r\n").unwrap();
    let mut out = String::new();
    let _ = s.read_to_string(&mut out);
    out.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(0)
}

fn record(state: &Path) -> serde_json::Value {
    std::fs::read(state.join("admiralty-serve.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// The record once a server says it runs (a pid other than `not`).
fn running(state: &Path, not: Option<i64>) -> serde_json::Value {
    let until = Instant::now() + Duration::from_secs(30);
    loop {
        let r = record(state);
        if r["url"].is_string() && r["pid"].as_i64().is_some_and(|p| Some(p) != not) {
            return r;
        }
        assert!(Instant::now() < until, "no running server in the record: {r}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// `admiralty serve ARGS` until it records itself; then SIGTERM, and the
/// record after it stopped.
fn serve_once(vars: &HashMap<String, String>, state: &Path, args: &[&str]) -> (serde_json::Value, serde_json::Value) {
    let mut child = std::process::Command::new(BIN)
        .arg("serve")
        .args(args)
        .args(["--interval", "0.5"])
        .env_clear()
        .envs(vars)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let stop = Stop(child.id() as i64);
    let up = running(state, None);
    let (port, token) = (up["port"].as_u64().unwrap() as u16, up["token"].as_str().unwrap().to_string());
    assert_eq!(up["url"].as_str().unwrap(), format!("http://127.0.0.1:{port}/?t={token}"));
    assert_eq!(get(port, "/healthz", None), 200);
    assert_eq!(get(port, "/api/model", Some(&token)), 200);
    assert_ne!(get(port, "/api/model", Some("not-it")), 200);
    drop(stop);
    child.wait().unwrap();
    (up, record(state))
}

#[test]
fn the_url_outlives_the_server_and_nimitz_starts_it_on_that_url() {
    let dir = tempfile::tempdir().unwrap();
    let sb = dir.path().join("sb");
    let ok = std::process::Command::new(BIN).args(["sandbox", "create"]).arg(&sb).output().unwrap();
    assert!(ok.status.success(), "{}", String::from_utf8_lossy(&ok.stderr));
    let env = String::from_utf8_lossy(&std::process::Command::new(BIN).args(["sandbox", "env"]).arg(&sb).output().unwrap().stdout).into_owned();
    let mut vars: HashMap<String, String> = env.lines().filter_map(|l| l.trim_start_matches("export ").split_once('=')).map(|(k, v)| (k.into(), v.into())).collect();
    vars.insert("PATH".into(), "/usr/bin:/bin".into());
    let state = PathBuf::from(&vars["NIMITZ_STATE"]);
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();

    // the first start: the port asked for and a new token, kept
    let (first, after) = serve_once(&vars, &state, &["--port", &free.to_string()]);
    assert_eq!(first["port"].as_u64(), Some(free as u64));
    assert_eq!(first["token"].as_str().unwrap().len(), 32);
    assert_eq!((after["port"].clone(), after["token"].clone(), after.get("pid"), after.get("url")), (first["port"].clone(), first["token"].clone(), None, None), "stopped: the port and token stay");
    // the next start, with no flags: the same URL
    let (again, _) = serve_once(&vars, &state, &[]);
    assert_eq!(again["url"], first["url"]);
    // --new-token: the same port, another token, kept
    let (renewed, _) = serve_once(&vars, &state, &["--new-token"]);
    assert_eq!(renewed["port"], first["port"]);
    assert_ne!(renewed["token"], first["token"]);
    let (kept, _) = serve_once(&vars, &state, &[]);
    assert_eq!(kept["url"], renewed["url"]);

    // a nimitz command starts it, detached, on the kept URL
    let o = std::process::Command::new(nimitz())
        .arg("status")
        .env_clear()
        .envs(&vars)
        .env("NIMITZ_ADMIRALTY_WEB", "1")
        .env("NIMITZ_ADMIRALTY_BIN", BIN)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&o.stderr).into_owned();
    assert!(said.contains(&format!("[INFO] started the Admiralty web page at http://127.0.0.1:{free}/ ")), "{said}");
    let up = running(&state, None);
    let _stop = Stop(up["pid"].as_i64().unwrap());
    assert_eq!(up["url"], renewed["url"]);
    assert_eq!(get(free, "/api/model", up["token"].as_str()), 200);
    // its output went to the log, beside the record
    let until = Instant::now() + Duration::from_secs(5);
    while !std::fs::read_to_string(state.join("admiralty-serve.log")).unwrap_or_default().contains("[OK] Admiralty") {
        assert!(Instant::now() < until, "no log");
        std::thread::sleep(Duration::from_millis(100));
    }
    // and the next command finds it running: nothing more
    let o = std::process::Command::new(nimitz()).arg("status").env_clear().envs(&vars).env("NIMITZ_ADMIRALTY_WEB", "1").env("NIMITZ_ADMIRALTY_BIN", BIN).output().unwrap();
    assert!(!String::from_utf8_lossy(&o.stderr).contains("started the Admiralty"));
    assert_eq!(record(&state)["pid"], up["pid"]);
}
