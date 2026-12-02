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

/// The binary: `admiralty serve --demo --port 0` prints its URL, serves, and
/// on SIGTERM removes its discovery file from NIMITZ_HOME.
#[cfg(unix)]
#[test]
fn the_serve_command_runs_and_cleans_up() {
    let home = tempfile::tempdir().unwrap();
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_admiralty"))
        .args(["serve", "--demo", "--port", "0", "--token", "fixedtoken0123"])
        .env("NIMITZ_HOME", home.path())
        .env("NIMITZ_STATE", home.path().join("state"))
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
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
    let disc = home.path().join("admiralty-web.json");
    assert!(disc.exists());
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
