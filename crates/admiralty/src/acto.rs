//! Acto, when the user runs Herdr inside it: after a jump focuses a Herdr
//! pane, the Acto pane that shows Herdr comes to the front too (as Nelson's
//! Flagbridge does).
//!
//! Acto (the user's desktop host for terminals and pages) runs one or more
//! sessions; each writes `~/.acto/sessions/<id>/endpoint.json` with its
//! control socket (a named pipe on Windows), which speaks line-delimited
//! JSON-RPC after an `auth` with the token in `~/.acto/token`. The pane is
//! `ADMIRALTY_ACTO_PANE` (`pane` or `pane/tab`) when it is set, else every
//! tab that shows the Herdr session: a Herdr tab for it, or a shell tab whose
//! running command (Acto's `resume`) is `herdr` for it; for the default
//! session, failing those, a shell tab running a bare `herdr`.
//! No Acto running, or no pane showing Herdr: nothing happens.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::{json, Value};

/// How long the whole Acto step may take before the jump answers anyway.
pub const WAIT: Duration = Duration::from_secs(3);

/// Acto's folder: `ACTO_HOME`, else `~/.acto`.
pub fn acto_home() -> PathBuf {
    std::env::var_os("ACTO_HOME").filter(|v| !v.is_empty()).map(PathBuf::from).unwrap_or_else(|| nimitz_core::env::home().join(".acto"))
}

/// The Herdr session behind a socket path, as Acto names it:
/// `.../herdr/sessions/<name>/herdr.sock` is `<name>`, any other `default`.
pub fn herdr_session(socket: Option<&str>) -> String {
    let parts: Vec<&str> = socket.unwrap_or_default().split(['/', '\\']).filter(|p| !p.is_empty()).collect();
    match parts.as_slice() {
        [.., "sessions", name, _sock] => name.to_string(),
        _ => "default".into(),
    }
}

/// The Herdr session the multiplexer vars name: `NIMITZ_HERDR_SESSION` (the
/// server the user's nimitz command recorded), else `HERDR_SESSION`, else the
/// one behind `NIMITZ_HERDR_SOCKET` or `HERDR_SOCKET_PATH`.
pub fn herdr_session_of(vars: &std::collections::HashMap<String, String>) -> String {
    let get = |k: &str| vars.get(k).map(|s| s.trim()).filter(|s| !s.is_empty());
    match get("NIMITZ_HERDR_SESSION").or_else(|| get("HERDR_SESSION")) {
        Some(s) => s.to_string(),
        None => herdr_session(get("NIMITZ_HERDR_SOCKET").or_else(|| get("HERDR_SOCKET_PATH"))),
    }
}

/// The panes (and tabs) to bring forward in one Acto session's layout.
pub fn targets(layout: &Value, herdr: &str, explicit: Option<&str>) -> Vec<(String, Option<String>)> {
    let panes = layout["panes"].as_object();
    if let Some(e) = explicit.map(str::trim).filter(|e| !e.is_empty()) {
        let (pane, tab) = match e.split_once('/') {
            Some((p, t)) => (p, Some(t.to_string()).filter(|t| !t.is_empty())),
            None => (e, None),
        };
        return panes.filter(|ps| ps.contains_key(pane)).map(|_| vec![(pane.to_string(), tab)]).unwrap_or_default();
    }
    let (mut out, mut bare) = (vec![], vec![]);
    for (pane, p) in panes.into_iter().flatten() {
        for t in p["tabs"].as_array().into_iter().flatten() {
            // another machine's tab (Acto's remote host): its Herdr is not ours,
            // whatever its session is called
            if t["source"]["host"].as_str().is_some_and(|h| !h.is_empty()) {
                continue;
            }
            let shows = match t["source"]["kind"].as_str() {
                Some("herdr") => t["source"]["session"] == herdr,
                // a shell tab running Herdr: Acto keeps its command as `resume`
                // (the whole command line on Windows; elsewhere only the
                // program's name, which cannot tell a Herdr session apart)
                Some("shell") => t["resume"]
                    .as_str()
                    .filter(|r| cfg!(windows) || r.split_whitespace().count() > 1)
                    .and_then(herdr_command_session)
                    .is_some_and(|s| s == herdr),
                _ => false,
            };
            if shows {
                if let Some(tab) = t["name"].as_str() {
                    out.push((pane.clone(), Some(tab.to_string())));
                }
            } else if t["source"]["kind"] == "shell" && t["resume"].as_str().is_some_and(|r| herdr_command_session(r).is_some() && r.split_whitespace().count() == 1) {
                // a bare `herdr` (all Acto keeps of the command on macOS and Linux) runs the default session
                if let Some(tab) = t["name"].as_str() {
                    bare.push((pane.clone(), Some(tab.to_string())));
                }
            }
        }
    }
    // no tab names the session: for the default one, a bare `herdr` tab is it
    let found = if out.is_empty() && herdr == "default" { bare } else { out };
    // several tabs show the same Herdr (a second client of it): one is enough,
    // and focusing each in turn leaves the last one's workspace in front.
    // The one in the workspace in front (where the user clicked) wins.
    let front = layout["activeWorkspace"].as_str();
    found.iter().find(|(p, _)| front.is_some() && pane_workspace(layout, p).as_deref() == front).or(found.first()).cloned().into_iter().collect()
}

/// The workspace whose layout tree holds `pane`.
pub fn pane_workspace(layout: &Value, pane: &str) -> Option<String> {
    fn holds(node: &Value, pane: &str) -> bool {
        node["pane"] == pane || node["children"].as_array().is_some_and(|c| c.iter().any(|n| holds(n, pane)))
    }
    layout["workspaces"].as_object()?.iter().find(|(_, w)| holds(&w["root"], pane)).map(|(name, _)| name.clone())
}

/// The Herdr session a command line attaches to, when it runs Herdr
/// (`herdr`, `herdr.exe`, a path to it; `--session NAME` or the default).
pub fn herdr_command_session(cmd: &str) -> Option<String> {
    let mut words = cmd.split_whitespace();
    let prog = words.next()?.trim_matches('"');
    let base = prog.rsplit(['/', '\\']).next().unwrap_or(prog);
    if !base.eq_ignore_ascii_case("herdr") && !base.eq_ignore_ascii_case("herdr.exe") {
        return None;
    }
    let rest: Vec<&str> = words.collect();
    for (i, w) in rest.iter().enumerate() {
        if let Some(v) = w.strip_prefix("--session=") {
            return Some(v.to_string());
        }
        if *w == "--session" {
            return rest.get(i + 1).map(|s| s.to_string());
        }
    }
    Some("default".into())
}

#[cfg(windows)]
type Conn = std::fs::File;
#[cfg(unix)]
type Conn = std::os::unix::net::UnixStream;

fn connect(socket: &str) -> std::io::Result<Conn> {
    #[cfg(windows)]
    {
        std::fs::OpenOptions::new().read(true).write(true).open(socket)
    }
    #[cfg(unix)]
    {
        let s = std::os::unix::net::UnixStream::connect(socket)?;
        s.set_read_timeout(Some(WAIT))?;
        Ok(s)
    }
}

/// One authenticated connection to an Acto session.
struct Client {
    w: Conn,
    r: BufReader<Conn>,
    next: u64,
}

impl Client {
    fn open(socket: &str, token: &str) -> Result<Client, String> {
        let w = connect(socket).map_err(|e| format!("{socket}: {e}"))?;
        let r = BufReader::new(w.try_clone().map_err(|e| e.to_string())?);
        let mut c = Client { w, r, next: 0 };
        c.call("auth", json!({ "token": token }))?;
        Ok(c)
    }

    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.next += 1;
        let id = self.next;
        let line = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        self.w.write_all(format!("{line}\n").as_bytes()).and_then(|()| self.w.flush()).map_err(|e| format!("acto {method}: {e}"))?;
        loop {
            let mut buf = String::new();
            if self.r.read_line(&mut buf).map_err(|e| format!("acto {method}: {e}"))? == 0 {
                return Err(format!("acto {method}: the session closed the connection"));
            }
            let Ok(v) = serde_json::from_str::<Value>(&buf) else { continue };
            if v["id"] != id {
                continue;
            }
            if let Some(e) = v.get("error") {
                return Err(format!("acto {method}: {}", e["message"].as_str().unwrap_or("failed")));
            }
            return Ok(v["result"].clone());
        }
    }
}

/// The running Acto sessions' control sockets under `home`: `only`'s alone
/// when given (`ACTO_SESSION_ID`, a shell Acto started), else every session
/// whose app runs.
pub fn sockets(home: &Path, only: Option<&str>) -> Vec<String> {
    let mut out = vec![];
    for e in std::fs::read_dir(home.join("sessions")).into_iter().flatten().flatten() {
        let id = e.file_name().to_string_lossy().into_owned();
        if only.is_some_and(|o| o != id) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(e.path().join("endpoint.json")) else { continue };
        let Ok(v) = serde_json::from_str::<Value>(&text) else { continue };
        let running = v["pid"].as_i64().is_some_and(nimitz_core::os::pid_alive);
        if let (true, Some(s)) = (running, v["socket"].as_str()) {
            out.push(s.to_string());
        }
    }
    out
}

/// Bring forward, in every running Acto session under `home`, the pane that
/// shows Herdr session `herdr` (or the `explicit` pane).
/// `Ok(None)`: no Acto runs here, or none of its panes shows Herdr.
pub fn focus_herdr_pane_in(home: &Path, herdr: &str, explicit: Option<&str>, cancel: &AtomicBool) -> Result<Option<String>, String> {
    let only = std::env::var("ACTO_SESSION_ID").ok().filter(|s| !s.is_empty());
    let socks = sockets(home, only.as_deref());
    if socks.is_empty() {
        return Ok(None);
    }
    let token = std::fs::read_to_string(home.join("token")).map_err(|e| format!("Acto's token: {e}"))?;
    let (mut focused, mut errors) = (vec![], vec![]);
    for s in socks {
        let mut c = match Client::open(&s, token.trim()) {
            Ok(c) => c,
            Err(e) => {
                errors.push(e);
                continue;
            }
        };
        let layout = match c.call("layout.get", json!({})) {
            Ok(l) => l,
            Err(e) => {
                errors.push(e);
                continue;
            }
        };
        for (pane, tab) in targets(&layout, herdr, explicit) {
            // the jump stopped waiting: a late focus would land out of turn
            if cancel.load(Ordering::SeqCst) {
                return Err("Acto answered too late; its focus was skipped".into());
            }
            // the pane's workspace first: Acto skips a pane that is already its
            // workspace's focused pane, even when that workspace is behind
            let ws = pane_workspace(&layout, &pane).map(|w| c.call("workspace.activate", json!({ "workspace": w }))).unwrap_or(Ok(Value::Null));
            let done = ws
                .and_then(|_| tab.as_ref().map(|t| c.call("tab.activate", json!({"pane": pane, "tab": t}))).unwrap_or(Ok(Value::Null)))
                .and_then(|_| c.call("pane.focus", json!({ "pane": pane })));
            match done {
                Ok(_) => focused.push(pane),
                Err(e) => errors.push(e),
            }
        }
    }
    match (focused.is_empty(), errors.is_empty()) {
        (false, _) => Ok(Some(focused.join(", "))),
        (true, true) => Ok(None),
        (true, false) => Err(errors.join("; ")),
    }
}

/// `focus_herdr_pane_in` for this user's Acto (`ACTO_HOME`, `ADMIRALTY_ACTO_PANE`),
/// given at most `WAIT`: a stuck Acto never holds a jump. One Acto step at a
/// time: while one is still out (a stuck Acto on Windows, where the pipe has
/// no read timeout), the next jump skips Acto rather than pile up threads; a
/// step that answers after `WAIT` changes nothing.
pub fn focus_herdr_pane_bounded(herdr: String) -> Result<Option<String>, String> {
    use std::sync::Arc;
    static OUT: AtomicBool = AtomicBool::new(false);
    if OUT.swap(true, Ordering::SeqCst) {
        return Err("an earlier Acto focus has not finished; skipped".into());
    }
    let cancel = Arc::new(AtomicBool::new(false));
    let (tx, rx) = std::sync::mpsc::channel();
    let c = cancel.clone();
    std::thread::spawn(move || {
        let explicit = std::env::var("ADMIRALTY_ACTO_PANE").ok();
        let r = focus_herdr_pane_in(&acto_home(), &herdr, explicit.as_deref(), &c);
        OUT.store(false, Ordering::SeqCst);
        let _ = tx.send(r);
    });
    rx.recv_timeout(WAIT).unwrap_or_else(|_| {
        cancel.store(true, Ordering::SeqCst);
        Err("Acto did not answer in time".into())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_herdr_session_is_named_as_acto_names_it() {
        assert_eq!(herdr_session(None), "default");
        assert_eq!(herdr_session(Some(r"C:\Users\u\AppData\Roaming\herdr\herdr.sock")), "default");
        assert_eq!(herdr_session(Some("/home/u/.config/herdr/sessions/work/herdr.sock")), "work");
        let vars = |kv: &[(&str, &str)]| kv.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        assert_eq!(herdr_session_of(&vars(&[("HERDR_SESSION", "nimtz"), ("HERDR_SOCKET_PATH", "/x/sessions/work/herdr.sock")])), "nimtz");
        assert_eq!(herdr_session_of(&vars(&[("HERDR_SOCKET_PATH", "/x/sessions/work/herdr.sock")])), "work");
        assert_eq!(herdr_session_of(&vars(&[("NIMITZ_HERDR_SESSION", "nimitz"), ("HERDR_SESSION", "other")])), "nimitz");
        assert_eq!(herdr_session_of(&vars(&[("NIMITZ_HERDR_SOCKET", "/x/sessions/rec/herdr.sock")])), "rec");
        assert_eq!(herdr_session_of(&vars(&[])), "default");
    }

    #[test]
    fn the_pane_is_the_one_named_or_the_one_showing_herdr() {
        let layout = json!({"panes": {
            "flagbridge": {"tabs": [{"name": "fb1", "source": {"kind": "web"}}]},
            "herdr": {"tabs": [{"name": "h1", "source": {"kind": "shell"}}]},
            "term": {"tabs": [{"name": "t1", "source": {"kind": "herdr", "session": "default"}},
                              {"name": "t2", "source": {"kind": "herdr", "session": "work"}}]},
        }});
        let shell = json!({"panes": {
            "herdr": {"tabs": [{"name": "HERDR", "source": {"kind": "shell"}, "resume": "herdr"}]},
            "logs": {"tabs": [{"name": "l1", "source": {"kind": "shell"}, "resume": "tail -f x.log"}]},
        }});
        // a bare `herdr` runs the default session: its tab comes forward for it, never for a named one
        assert_eq!(targets(&shell, "default", None), vec![("herdr".to_string(), Some("HERDR".to_string()))]);
        assert!(targets(&shell, "work", None).is_empty());
        // a tab that names the default session wins over a bare one
        let both = json!({"panes": {
            "herdr": {"tabs": [{"name": "HERDR", "source": {"kind": "shell"}, "resume": "herdr"}]},
            "term": {"tabs": [{"name": "t1", "source": {"kind": "herdr", "session": "default"}}]},
        }});
        assert_eq!(targets(&both, "default", None), vec![("term".to_string(), Some("t1".to_string()))]);
        // another machine's Herdr (an Acto remote host) is never ours, even named alike
        let remote = json!({"panes": {
            "lona": {"tabs": [{"name": "HERDR", "source": {"kind": "shell"}, "resume": "herdr"}]},
            "pive": {"tabs": [{"name": "pive2", "source": {"kind": "herdr", "session": "default", "host": "home-server"}}]},
            "desi": {"tabs": [{"name": "desi2", "source": {"kind": "shell", "host": "home-server"}, "resume": "herdr"}]},
        }});
        assert_eq!(targets(&remote, "default", None), vec![("lona".to_string(), Some("HERDR".to_string()))]);
        // two clients of this Herdr in two workspaces: only the one in front
        let two = json!({
            "activeWorkspace": "MBP",
            "workspaces": {"UBUNTU": {"root": {"type": "pane", "pane": "pive"}}, "MBP": {"root": {"type": "pane", "pane": "lona"}}},
            "panes": {
                "pive": {"tabs": [{"name": "pive1", "source": {"kind": "shell"}, "resume": "herdr"}]},
                "lona": {"tabs": [{"name": "HERDR", "source": {"kind": "shell"}, "resume": "herdr"}]}
            }
        });
        assert_eq!(targets(&two, "default", None), vec![("lona".to_string(), Some("HERDR".to_string()))]);
        let mut back = two.clone();
        back["activeWorkspace"] = json!("UBUNTU");
        assert_eq!(targets(&back, "default", None), vec![("pive".to_string(), Some("pive1".to_string()))]);
        let ws = json!({"workspaces": {
            "nimitz": {"root": {"type": "split", "children": [{"type": "pane", "pane": "web"}, {"type": "pane", "pane": "herdr"}]}},
            "other": {"root": {"type": "pane", "pane": "kado"}},
        }});
        assert_eq!(pane_workspace(&ws, "herdr").as_deref(), Some("nimitz"));
        assert_eq!(pane_workspace(&ws, "kado").as_deref(), Some("other"));
        assert_eq!(pane_workspace(&ws, "gone"), None);
        assert_eq!(herdr_command_session("herdr --session work").as_deref(), Some("work"));
        assert_eq!(herdr_command_session("herdr --session=work").as_deref(), Some("work"));
        assert_eq!(herdr_command_session(r"C:\x\herdr.exe").as_deref(), Some("default"));
        assert_eq!(herdr_command_session("nherdr"), None);
        assert_eq!(targets(&layout, "default", None), vec![("term".to_string(), Some("t1".to_string()))]);
        assert_eq!(targets(&layout, "work", None), vec![("term".to_string(), Some("t2".to_string()))]);
        assert!(targets(&layout, "other", None).is_empty());
        assert_eq!(targets(&layout, "default", Some("herdr/h1")), vec![("herdr".to_string(), Some("h1".to_string()))]);
        assert_eq!(targets(&layout, "default", Some("herdr")), vec![("herdr".to_string(), None)]);
        assert!(targets(&layout, "default", Some("gone/x")).is_empty());
    }

    #[test]
    fn no_acto_running_is_nothing_to_do() {
        let cancel = AtomicBool::new(false);
        // no Acto folder at all
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(focus_herdr_pane_in(&dir.path().join("none"), "default", None, &cancel), Ok(None));
        // a session whose app is gone (its pid is no process), and one with no endpoint
        let s = dir.path().join("sessions");
        std::fs::create_dir_all(s.join("dead")).unwrap();
        std::fs::create_dir_all(s.join("empty")).unwrap();
        std::fs::write(s.join("dead").join("endpoint.json"), r#"{"pid": 2147483000, "socket": "\\\\.\\pipe\\nope"}"#).unwrap();
        assert!(sockets(dir.path(), None).is_empty());
        assert_eq!(focus_herdr_pane_in(dir.path(), "default", None, &cancel), Ok(None));
        // a running one (this test's own pid), only when ACTO_SESSION_ID names it
        std::fs::create_dir_all(s.join("live")).unwrap();
        std::fs::write(s.join("live").join("endpoint.json"), format!(r#"{{"pid": {}, "socket": "S"}}"#, std::process::id())).unwrap();
        assert_eq!(sockets(dir.path(), None), vec!["S".to_string()]);
        assert!(sockets(dir.path(), Some("other")).is_empty());
    }
}
