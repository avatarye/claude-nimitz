//! The relay's side of `admiralty serve` (docs/design/cross-machine-signal.md):
//! a second listener, on this machine's Tailscale address, that serves
//! `POST /api/relay` and nothing else (`nimitz_core::relay::receive` checks
//! and delivers), and the retry of this machine's own queued envelopes every
//! 30 s (`nimitz_core::relay::drain`). The page itself stays on 127.0.0.1.

use nimitz_core::env::Env;
use std::collections::HashMap;
use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How often queued envelopes are tried again.
pub const RETRY: Duration = Duration::from_secs(30);

pub struct Relay {
    /// where it listens (`ip:port`), when it does
    pub listen: Option<String>,
    /// why it does not listen
    pub why_not: Option<String>,
    stop: Arc<AtomicBool>,
    http: Option<Arc<tiny_http::Server>>,
    threads: Vec<std::thread::JoinHandle<()>>,
}

impl Relay {
    pub fn shutdown(mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(h) = &self.http {
            h.unblock();
        }
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

/// The address to listen on: `NIMITZ_RELAY_BIND` (tests), else this
/// machine's Tailscale IPv4; none with `NIMITZ_RELAY=0` or no Tailscale.
pub fn bind_address(vars: &HashMap<String, String>) -> Result<String, String> {
    if vars.get("NIMITZ_RELAY").is_some_and(|v| v == "0" || v == "off") {
        return Err("off (NIMITZ_RELAY=0)".into());
    }
    if let Some(b) = vars.get("NIMITZ_RELAY_BIND").filter(|b| !b.is_empty()) {
        return Ok(b.clone());
    }
    let cli = nimitz_core::relay::tailscale_cli(vars).ok_or("no Tailscale CLI on this machine")?;
    nimitz_core::relay::self_ip(&cli)
}

/// Start the listener (when this machine has an address for it) and the retry.
pub fn start(env: &Env, vars: &HashMap<String, String>) -> Relay {
    let stop = Arc::new(AtomicBool::new(false));
    let mut r = Relay { listen: None, why_not: None, stop: stop.clone(), http: None, threads: vec![] };
    match bind_address(vars).and_then(|ip| {
        let port = nimitz_core::relay::port(vars);
        tiny_http::Server::http((ip.as_str(), port)).map(|s| (s, format!("{ip}:{port}"))).map_err(|e| format!("cannot listen on {ip}:{port}: {e}"))
    }) {
        Ok((http, at)) => {
            let http = Arc::new(http);
            r.listen = Some(at);
            r.http = Some(http.clone());
            let (env, vars, stop) = (env.clone(), vars.clone(), stop.clone());
            r.threads.push(std::thread::spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    match http.recv_timeout(Duration::from_millis(250)) {
                        Ok(Some(req)) => {
                            let (env, vars) = (env.clone(), vars.clone());
                            std::thread::spawn(move || handle(&env, &vars, req));
                        }
                        Ok(None) => {}
                        Err(_) if stop.load(Ordering::SeqCst) => break,
                        Err(_) => {}
                    }
                }
            }));
        }
        Err(e) => r.why_not = Some(e),
    }
    {
        let (env, vars, stop) = (env.clone(), vars.clone(), stop.clone());
        r.threads.push(std::thread::spawn(move || {
            let mut next = Instant::now();
            while !stop.load(Ordering::SeqCst) {
                if Instant::now() >= next {
                    nimitz_core::relay::drain(&env, &vars);
                    next = Instant::now() + RETRY;
                }
                std::thread::sleep(Duration::from_millis(250));
            }
        }));
    }
    r
}

fn handle(env: &Env, vars: &HashMap<String, String>, mut req: tiny_http::Request) {
    let json = |code: u16, v: serde_json::Value| {
        tiny_http::Response::from_string(v.to_string()).with_status_code(code).with_header(tiny_http::Header::from_bytes("Content-Type", "application/json").expect("header"))
    };
    if req.url() != "/api/relay" {
        let _ = req.respond(json(404, serde_json::json!({"ok": false, "error": "only POST /api/relay here"})));
        return;
    }
    if *req.method() != tiny_http::Method::Post {
        let _ = req.respond(json(405, serde_json::json!({"ok": false, "error": "method not allowed"})));
        return;
    }
    let Some(ip) = req.remote_addr().map(|a| a.ip().to_string()) else {
        let _ = req.respond(json(400, serde_json::json!({"ok": false, "error": "no peer address"})));
        return;
    };
    let mut body = vec![];
    if req.as_reader().take(nimitz_core::relay::MAX_BODY as u64 + 1).read_to_end(&mut body).is_err() || body.len() > nimitz_core::relay::MAX_BODY {
        let _ = req.respond(json(413, serde_json::json!({"ok": false, "error": "too large"})));
        return;
    }
    let (code, v) = nimitz_core::relay::receive(env, vars, &ip, &body);
    let _ = req.respond(json(code, v));
}
