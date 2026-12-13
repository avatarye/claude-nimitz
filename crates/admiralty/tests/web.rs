//! `admiralty serve`: the server on a free port with demo data, spoken to
//! over plain HTTP (no client crate): health, the page, the token, the Host
//! check, the model's shape, the event stream and the discovery file.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use admiralty::data::{DataSource, FixtureSource};
use admiralty::{fixtures, web};

/// One request; returns (status, body). `Connection: close` keeps it simple.
fn http(port: u16, method: &str, path: &str, host: &str, headers: &[(&str, &str)], body: &str) -> (u16, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let mut req = format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\nContent-Length: {}\r\n", body.len());
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    req.push_str(body);
    s.write_all(req.as_bytes()).unwrap();
    let mut out = String::new();
    let _ = s.read_to_string(&mut out);
    let code = out.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    let body = out.split_once("\r\n\r\n").map(|(_, b)| b.to_string()).unwrap_or_default();
    (code, body)
}

fn demo_server(home: &std::path::Path) -> web::Server {
    let cfg = web::Config {
        port: 0,
        token: None,
        interval: Duration::from_millis(500),
        discovery: Some(home.join("admiralty-web.json")),
        env: fixtures::demo_env(),
        live: false,
        mode: "demo".into(),
        fixed_now: Some(fixtures::NOW),
        mux_vars: Default::default(),
        nimitz_version: Some("0.0.0".into()),
        usage_file: None,
        transcripts: false,
        ui_state: None,
    };
    web::start(cfg, Box::new(|| Box::new(FixtureSource { bundle: fixtures::demo() }) as Box<dyn DataSource>)).expect("the server starts")
}

#[test]
fn serve_demo_on_a_free_port() {
    let home = tempfile::tempdir().unwrap();
    let srv = demo_server(home.path());
    let (port, token) = (srv.port, srv.token.clone());
    assert_ne!(port, 0);
    assert!(srv.url.starts_with(&format!("http://127.0.0.1:{port}/?t=")));
    let host = format!("127.0.0.1:{port}");

    // health: no token, no data
    assert_eq!(http(port, "GET", "/healthz", &host, &[], ""), (200, "ok".into()));
    // the page
    let (code, page) = http(port, "GET", "/", &host, &[], "");
    assert_eq!(code, 200);
    assert!(page.contains("<html") && page.contains("/api/model"), "the embedded page");
    // the token
    assert_eq!(http(port, "GET", "/api/model", &host, &[], "").0, 401);
    assert_eq!(http(port, "GET", "/api/model", &host, &[("X-Admiralty-Token", "wrong")], "").0, 401);
    assert_eq!(http(port, "GET", &format!("/api/model?t={token}"), &host, &[], "").0, 401, "t= is for the event stream only");
    // a rebinding page's Host
    assert_eq!(http(port, "GET", "/healthz", &format!("evil.example:{port}"), &[], "").0, 403);
    assert_eq!(http(port, "GET", "/api/model", &format!("evil.example:{port}"), &[("X-Admiralty-Token", &token)], "").0, 403);
    // the model's shape
    let (code, body) = http(port, "GET", "/api/model", &format!("localhost:{port}"), &[("X-Admiralty-Token", &token)], "");
    assert_eq!(code, 200);
    let m: serde_json::Value = serde_json::from_str(&body).expect("JSON");
    assert_eq!(m["schema"], 1);
    assert_eq!(m["mode"], "demo");
    assert_eq!(m["live"], false);
    assert_eq!(m["fleets"].as_array().unwrap().len(), 3);
    assert_eq!(m["fleets"][0]["admiral"]["rank"], "admiral");
    assert!(m["fleets"][0]["squadrons"][0]["ships"].is_array());
    assert!(m["totals"]["needs_you"].as_u64().unwrap() > 0);
    assert!(m["issues"].as_array().unwrap().iter().any(|i| i["severity"] == "error"));
    // a dangerous act without its plan: refused; with it: the demo says what it would run
    let auth = [("X-Admiralty-Token", token.as_str()), ("Content-Type", "application/json")];
    assert_eq!(http(port, "POST", "/api/act", &host, &auth, r#"{"target":"MAIN/ARGOS","act":"stop","confirm":true}"#).0, 409);
    let (code, plan) = http(port, "POST", "/api/act", &host, &auth, r#"{"target":"MAIN/ARGOS","act":"stop"}"#);
    assert_eq!(code, 200, "{plan}");
    let plan: serde_json::Value = serde_json::from_str(&plan).unwrap();
    let confirm = format!(r#"{{"target":"MAIN/ARGOS","act":"stop","confirm":true,"plan_id":"{}"}}"#, plan["plan_id"].as_str().unwrap());
    let (code, done) = http(port, "POST", "/api/act", &host, &auth, &confirm);
    assert_eq!(code, 200, "{done}");
    assert!(done.contains("demo data"));
    assert_eq!(http(port, "GET", "/api/act", &host, &auth, "").0, 405);
    assert_eq!(http(port, "POST", "/api/act", &host, &auth, "not json").0, 400);
    assert_eq!(http(port, "GET", "/nope", &host, &[], "").0, 404);
    // the quick switch: the demo's slots in the model; a slot set, a member moved, a slot emptied, bad input refused
    assert_eq!(m["quick"]["1"], "MAIN/ARGOS/BOLT");
    let (code, q) = http(port, "POST", "/api/quick", &host, &auth, r#"{"slot":"0","member":"MAIN/ARGOS/BOLT"}"#);
    assert_eq!(code, 200, "{q}");
    let q: serde_json::Value = serde_json::from_str(&q).unwrap();
    assert_eq!(q["quick"]["0"], "MAIN/ARGOS/BOLT");
    assert!(q["quick"].get("1").is_none(), "the member left its other slot: {q}");
    let (code, q) = http(port, "POST", "/api/quick", &host, &auth, r#"{"slot":"0","member":null}"#);
    assert_eq!(code, 200, "{q}");
    assert!(serde_json::from_str::<serde_json::Value>(&q).unwrap()["quick"].get("0").is_none());
    assert_eq!(http(port, "POST", "/api/quick", &host, &auth, r#"{"slot":"x","member":null}"#).0, 400);
    assert_eq!(http(port, "POST", "/api/quick", &host, &auth, r#"{"slot":"4","member":"MAIN/NOPE/NONE"}"#).0, 404);
    assert_eq!(http(port, "GET", "/api/quick", &host, &auth, "").0, 405);

    // the event stream: the model first
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    s.write_all(format!("GET /api/events?t={token} HTTP/1.1\r\nHost: {host}\r\n\r\n").as_bytes()).unwrap();
    let mut r = BufReader::new(s);
    let mut lines = vec![];
    for _ in 0..12 {
        let mut l = String::new();
        if r.read_line(&mut l).unwrap_or(0) == 0 {
            break;
        }
        let data = l.starts_with("data: ");
        lines.push(l);
        if data {
            break;
        }
    }
    assert!(lines[0].contains("200"), "{lines:?}");
    assert!(lines.iter().any(|l| l.contains("text/event-stream")), "{lines:?}");
    assert!(lines.iter().any(|l| l.starts_with("event: model")), "{lines:?}");
    let data = lines.last().unwrap().trim_start_matches("data: ");
    assert_eq!(serde_json::from_str::<serde_json::Value>(data).unwrap()["schema"], 1);

    // the discovery file, while it runs, and gone after
    let disc = home.path().join("admiralty-web.json");
    let d: serde_json::Value = serde_json::from_slice(&std::fs::read(&disc).unwrap()).unwrap();
    assert_eq!(d["port"], port);
    assert_eq!(d["token"], token.as_str());
    assert_eq!(d["url"], srv.url.as_str());
    srv.shutdown();
    assert!(!disc.exists(), "removed on shutdown");
}

/// A spawned server, killed when the test ends however it ends: a panic
/// before the test's own stop left `serve` running, reparented to init.
struct Reaped(std::process::Child);

impl std::ops::Deref for Reaped {
    type Target = std::process::Child;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for Reaped {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl Drop for Reaped {
    fn drop(&mut self) {
        // a no-op once the test has waited for it (no pid is reused before then)
        if let Ok(None) = self.0.try_wait() {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

/// The binary: `admiralty serve --demo --port 0` prints its URL, serves, and
/// on SIGTERM removes its discovery file from NIMITZ_STATE.
#[cfg(unix)]
#[test]
fn the_serve_command_runs_and_cleans_up() {
    let home = tempfile::tempdir().unwrap();
    let mut child = Reaped(std::process::Command::new(env!("CARGO_BIN_EXE_admiralty"))
        .args(["serve", "--demo", "--port", "0", "--token", "fixedtoken0123"])
        .env("NIMITZ_HOME", home.path())
        .env("NIMITZ_STATE", home.path().join("state"))
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap());
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut first = String::new();
    out.read_line(&mut first).unwrap();
    assert!(first.starts_with("[OK] Admiralty (demo) at http://127.0.0.1:"), "{first}");
    let url = first.split(" at ").nth(1).unwrap().trim().to_string();
    assert!(url.ends_with("/?t=fixedtoken0123"), "{url}");
    let port: u16 = url.trim_start_matches("http://127.0.0.1:").split('/').next().unwrap().parse().unwrap();
    let host = format!("127.0.0.1:{port}");
    assert_eq!(http(port, "GET", "/healthz", &host, &[], "").0, 200);
    assert_eq!(http(port, "GET", "/api/model", &host, &[("X-Admiralty-Token", "fixedtoken0123")], "").0, 200);
    let disc = home.path().join("state").join("admiralty-web.json");
    assert!(disc.exists(), "this machine's state, never the home machines may share");
    unsafe {
        libc::kill(child.id() as i32, libc::SIGTERM);
    }
    let status = child.wait().unwrap();
    assert!(status.success(), "{status}");
    assert!(!disc.exists(), "the discovery file is removed on SIGTERM");
}

#[test]
fn quick_slots_written_for_the_page_keep_the_rest_of_the_tui_state() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("admiralty-ui.json");
    // none yet: a file the TUI reads as its own, with its defaults
    let q = admiralty::app::write_quick(&p, '2', Some("MAIN/ARGOS/BOLT")).unwrap();
    assert_eq!(q.get("2").map(String::as_str), Some("MAIN/ARGOS/BOLT"));
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
    assert_eq!(v["show_stowaways"], true);
    assert_eq!(v["anim"], true);
    // a second slot, the rest kept; the member moves
    let mut v2 = v.clone();
    v2["filter"] = "bolt".into();
    std::fs::write(&p, serde_json::to_vec(&v2).unwrap()).unwrap();
    let q = admiralty::app::write_quick(&p, '0', Some("MAIN/ARGOS/BOLT")).unwrap();
    assert!(q.get("2").is_none() && q.get("0").is_some(), "{q:?}");
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
    assert_eq!(v["filter"], "bolt");
    assert_eq!(admiralty::app::read_quick(&p).unwrap().get("0").map(String::as_str), Some("MAIN/ARGOS/BOLT"));
    assert!(admiralty::app::write_quick(&p, 'x', None).is_err());
}

/// The page's script, as the browser runs it (the one `<script>` block).
fn page_script() -> &'static str {
    let page = web::INDEX_HTML;
    let start = page.find("<script>").expect("a script") + "<script>".len();
    &page[start..start + page[start..].find("</script>").expect("its end")]
}

/// A function's body in the page's script, up to the next top-level `function`.
fn js_fn<'a>(js: &'a str, name: &str) -> &'a str {
    let at = js.find(&format!("function {name}(")).unwrap_or_else(|| panic!("no function {name}"));
    let rest = &js[at..];
    &rest[..rest[1..].find("\nfunction ").map(|i| i + 1).unwrap_or(rest.len())]
}

/// A click on a member's box goes to the member, as the TUI's double click
/// does: its pane, else `nimitz open`; it never folds (only the badge does).
/// A web Admiralty that knew no pane folded every crewed ship it was
/// clicked on.
#[test]
fn a_click_on_a_members_box_goes_to_it_and_never_folds() {
    let js = page_script();
    let click = js.find("a click on the box goes to the member").expect("the row click");
    let line = &js[click..click + js[click..].find('\n').unwrap() + 200];
    assert!(line.contains("goMember(n.d)") && !line.contains("keyEnter()"), "{line}");
    let go = js_fn(js, "goMember");
    assert!(go.contains("jumpTo(d)") && go.contains("'open'"), "{go}");
    assert!(!go.contains("fold"), "no fold in a click: {go}");
    // the badge still folds
    assert!(js.contains("case'fold':"), "the badge's fold");
}

/// A member's crew done over 30 min ago go under one `+N done` row, as the
/// TUI's: after its other crew, before its jobs, closed until opened. z on
/// the member, the row or one of its crew opens and closes that member's
/// fold (no longer the Done crew chip for every fleet); enter and a click on
/// the row do too; the open ones are kept in this browser. The fold itself
/// runs in node, when it is installed.
#[test]
fn old_crew_fold_into_a_members_plus_n_done() {
    let js = page_script();
    let z = js_fn(js, "keyZ");
    assert!(z.contains("crewFoldToggle(cf)") && !z.contains("toggleKind"), "{z}");
    assert!(js_fn(js, "keyEnter").contains("crewFoldToggle(r.n)"), "enter on the row");
    assert!(js.contains("case'cfold':"), "a click on the row");
    assert!(js_fn(js, "crewFoldToggle").contains("saveCrewOpen()"), "kept");
    assert!(js_fn(js, "saveCrewOpen").contains("store.set('crewOpen'"), "in this browser");
    assert!(js.contains("S.crewOpen=new Set(store.get('crewOpen',[]))"), "read back on load");
    // a member's box still never folds, its +N done included
    assert!(!js_fn(js, "goMember").contains("fold"));
    let Ok(dir) = tempfile::tempdir() else { return };
    let mins = js.lines().find(|l| l.starts_with("const mins=")).expect("mins");
    let run = r#"
const kids=[{id:'c1',rank:'crew',state:'busy',age:'2m',fold:false},{id:'c2',rank:'crew',state:'done',age:'40m',fold:true},
  {id:'c3',rank:'crew',state:'done',age:'2h',fold:true},{id:'c4',rank:'crew',state:'done',age:'50m',fold:false},{id:'t1',rank:'job',state:'done',age:''}];
const out=foldCrew('M/SQ/S',kids),cf=out.find(k=>k.rank==='cfold');
const demo=foldCrew('m',[{id:'a',rank:'crew',state:'done',age:'42m'},{id:'b',rank:'crew',state:'busy',age:'50m'},{id:'c',rank:'crew',state:'done',age:'10m'}]);
console.log(JSON.stringify({ids:out.map(k=>k.id),name:cf.name,age:cf.age,of:cf.of,inner:cf.kids.map(k=>k.id),cfOf:[...new Set(cf.kids.map(k=>k.cfOf))],
  none:foldCrew('x',[kids[0]]).map(k=>k.id),demo:demo.map(k=>k.id)}));
"#;
    let f = dir.path().join("fold.js");
    std::fs::write(&f, format!("{mins}\n{}\n{}\n{run}", js_fn(js, "foldsAway"), js_fn(js, "foldCrew"))).unwrap();
    let o = match std::process::Command::new("node").arg(&f).output() {
        Ok(o) => o,
        Err(_) => return eprintln!("node is not installed: the fold is not run"),
    };
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    // the server's `fold` decides (c4 stays out: the TUI keeps it in view); the youngest age is the row's
    assert_eq!(v["ids"], serde_json::json!(["c1", "c4", "cf:M/SQ/S", "t1"]), "{v}");
    assert_eq!((v["name"].as_str(), v["age"].as_str(), v["of"].as_str()), (Some("+2 done"), Some("40m"), Some("M/SQ/S")));
    assert_eq!(v["inner"], serde_json::json!(["c2", "c3"]));
    assert_eq!(v["cfOf"], serde_json::json!(["M/SQ/S"]));
    assert_eq!(v["none"], serde_json::json!(["c1"]), "nothing to fold: no row");
    // the demo page (no `fold`): done over 30 min ago
    assert_eq!(v["demo"], serde_json::json!(["b", "c", "cf:m"]));
}

/// The page's script parses (node, when it is installed).
#[test]
fn the_page_script_parses() {
    let Ok(dir) = tempfile::tempdir() else { return };
    let f = dir.path().join("page.js");
    std::fs::write(&f, page_script()).unwrap();
    match std::process::Command::new("node").arg("--check").arg(&f).output() {
        Ok(o) => assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr)),
        Err(_) => eprintln!("node is not installed: the parse is not checked"),
    }
}

/// A web Admiralty started over ssh, as the user's was: no Herdr env, a PATH
/// without `~/.local/bin` (where Herdr installs itself), and active.json
/// naming a Herdr session that is gone. It still finds the panes in the
/// running default server, and a jump focuses one there. (The real binary,
/// in a child with that env alone; `ACTO_HOME` empty, so no Acto is spoken to.)
#[cfg(unix)]
#[test]
fn a_web_admiralty_started_over_ssh_finds_the_panes_and_jumps() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let sb = dir.path().join("sb");
    let bin = env!("CARGO_BIN_EXE_admiralty");
    let ok = std::process::Command::new(bin).args(["sandbox", "create", "--herdr"]).arg(&sb).output().unwrap();
    assert!(ok.status.success(), "{}", String::from_utf8_lossy(&ok.stderr));
    let env = String::from_utf8_lossy(&std::process::Command::new(bin).args(["sandbox", "env"]).arg(&sb).output().unwrap().stdout).into_owned();
    let mut vars: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    for l in env.lines() {
        let (k, v) = l.trim_start_matches("export ").split_once('=').unwrap();
        vars.insert(k.into(), v.into());
    }
    // a lead's attach pane in the running server's world
    let b = admiralty::data::CoreSource::detect(&vars).load();
    let (id, job) = b.snap.fleets.iter().flat_map(|f| std::iter::once(&f.admiral).chain(f.squadrons.iter().map(|q| &q.commodore))).find_map(|m| m.session.as_ref().and_then(|s| s.short_id.clone().map(|j| (m.id.clone(), j)))).expect("a lead with a job");
    let world = sb.join("herdr").join("world.json");
    let mut w: serde_json::Value = serde_json::from_slice(&std::fs::read(&world).unwrap()).unwrap();
    let p = &mut w["panes"][0];
    p.as_object_mut().unwrap().remove("agent_session");
    p["agent"] = serde_json::json!("claude");
    p["foreground"] = serde_json::json!(["/home/u/.local/share/claude/versions/2.1.293", "attach", job]);
    let pane = p["pane_id"].as_str().unwrap().to_string();
    w["down"] = serde_json::json!(["NIMITZ", "/s/nimitz.sock"]);
    w["sessions"] = serde_json::json!([{"name": "default", "default": true, "running": true, "socket_path": "/s/default.sock"}]);
    std::fs::write(&world, serde_json::to_vec(&w).unwrap()).unwrap();
    let state = std::path::PathBuf::from(&vars["NIMITZ_STATE"]);
    std::fs::create_dir_all(&state).unwrap();
    std::fs::write(state.join("active.json"), r#"{"version": 1, "at": 1.0, "herdr": {"session": "NIMITZ", "socket": "/s/nimitz.sock"}, "members": {}}"#).unwrap();
    // the ssh session's env: herdr only in ~/.local/bin
    let mut ssh = vars.clone();
    for k in ["NIMITZ_MUX", "HERDR_ENV", "NIMITZ_HERDR_BIN"] {
        ssh.remove(k);
    }
    ssh.insert("PATH".into(), "/usr/bin:/bin".into());
    ssh.insert("ACTO_HOME".into(), dir.path().join("no-acto").to_string_lossy().into_owned());
    let local = std::path::Path::new(&ssh["HOME"]).join(".local").join("bin");
    std::fs::create_dir_all(&local).unwrap();
    std::fs::copy(sb.join("bin").join("herdr"), local.join("herdr")).unwrap();
    std::fs::set_permissions(local.join("herdr"), std::fs::Permissions::from_mode(0o755)).unwrap();
    // found where an installer puts it, and never this machine's own Herdr
    ssh.insert("NIMITZ_HERDR_INSTALL_DIRS".into(), local.to_string_lossy().into_owned());
    let mut child = Reaped(std::process::Command::new(bin)
        .args(["serve", "--port", "0", "--token", "t0k3n", "--interval", "0.5"])
        .env_clear()
        .envs(&ssh)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap());
    let disc = std::path::Path::new(&ssh["NIMITZ_STATE"]).join("admiralty-web.json");
    let until = std::time::Instant::now() + Duration::from_secs(20);
    let port = loop {
        if let Some(p) = std::fs::read(&disc).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()).and_then(|v| v["port"].as_u64()) {
            break p as u16;
        }
        assert!(std::time::Instant::now() < until, "no discovery file");
        std::thread::sleep(Duration::from_millis(100));
    };
    let host = format!("127.0.0.1:{port}");
    let auth = [("X-Admiralty-Token", "t0k3n")];
    fn pane_of(v: &serde_json::Value, id: &str) -> Option<String> {
        match v {
            // (a member: the fleet's own object has its id too)
            serde_json::Value::Object(o) if o.get("id").and_then(|x| x.as_str()) == Some(id) && o.contains_key("rank") => o.get("pane").and_then(|p| p.as_str()).map(String::from),
            serde_json::Value::Object(o) => o.values().find_map(|x| pane_of(x, id)),
            serde_json::Value::Array(a) => a.iter().find_map(|x| pane_of(x, id)),
            _ => None,
        }
    }
    let seen = loop {
        let (code, body) = http(port, "GET", "/api/model", &host, &auth, "");
        let got = (code == 200).then(|| serde_json::from_str::<serde_json::Value>(&body).ok()).flatten().and_then(|m| pane_of(&m, &id.0));
        if got.is_some() || std::time::Instant::now() > until {
            break got;
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    let calls_file = sb.join("herdr").join("calls.jsonl");
    let mark = std::fs::read_to_string(&calls_file).unwrap_or_default().lines().count();
    let (code, body) = http(port, "POST", "/api/jump", &host, &auth, &serde_json::json!({"member": id.0}).to_string());
    let _ = child.kill();
    let _ = child.wait();
    assert_eq!(seen.as_deref(), Some(pane.as_str()), "{id}'s pane, read from the running default server");
    assert_eq!(code, 200, "{body}");
    assert!(body.contains(&pane), "{body}");
    let calls: Vec<String> = std::fs::read_to_string(&calls_file).unwrap().lines().skip(mark).map(String::from).collect();
    assert!(calls.iter().any(|c| c.contains("focus") && c.contains(&pane) && c.contains("/s/default.sock")), "the focus went to the running server: {calls:?}");
    // the dead one is only asked whether it answers (`workspace list`, by its own name)
    assert!(calls.iter().filter(|c| c.contains("NIMITZ") || c.contains("nimitz.sock")).all(|c| c.contains("\"workspace\",\"list\"")), "only the check spoke to the dead one: {calls:?}");
}
