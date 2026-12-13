//! `admiralty serve`: the side-panel web GUI over HTTP on 127.0.0.1.
//!
//! A loader thread owns the data source (as the TUI's does) and rebuilds the
//! view model (`web_model`) every interval; request threads read the latest
//! one. Actions go through the TUI's own `actions` (available, prepare,
//! apply, log); a message is `nimitz signal`; a jump focuses the member's
//! pane through the multiplexer. Synchronous `tiny_http`, no async runtime.
//!
//! Security: bound to 127.0.0.1 only; every `/api/*` call carries the token
//! (`X-Admiralty-Token`, or `t=` for the event stream); a `Host` that is not
//! this machine's loopback is refused (DNS rebinding); a dangerous act runs
//! only with the `plan_id` of a plan this server gave for the same target
//! and act within `CONFIRM_TTL`, once.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use nimitz_core::env::Env;
use nimitz_core::Id;
use serde_json::{json, Value};
use tiny_http::{Header, Method, Request, Response, StatusCode};

use crate::actions::{self, Act, Ctx, Pending, Target};
use crate::data::{Bundle, DataSource};
use crate::web_model::{self, Meta};

/// The page, one file (`crates/admiralty/web/index.html`).
pub const INDEX_HTML: &str = include_str!("../web/index.html");
pub const DEFAULT_PORT: u16 = nimitz_core::admiralty_web::DEFAULT_PORT;
/// How long a plan's `plan_id` stays good for its confirm.
pub const CONFIRM_TTL: Duration = Duration::from_secs(120);
/// A plan given out this recently runs as it was shown on its confirm; an
/// older one is made again first (`nimitz ... --yes` plans again itself).
pub const REUSE_PLAN: Duration = Duration::from_secs(30);
/// How long a finished op stays in `ops`, and how many are kept.
pub const OP_KEEP: Duration = Duration::from_secs(15 * 60);
pub const OP_MAX: usize = 30;
/// The event stream's heartbeat.
pub const HEARTBEAT: Duration = Duration::from_secs(15);
/// The largest request body read.
const MAX_BODY: u64 = 64 * 1024;
/// The longest message typed into a pane.
const MAX_MESSAGE: usize = 4000;

pub type SourceMaker = Box<dyn FnOnce() -> Box<dyn DataSource> + Send>;

/// Everything `start` needs.
pub struct Config {
    /// 0: a free port
    pub port: u16,
    /// none: a random one
    pub token: Option<String>,
    pub interval: Duration,
    /// where the discovery file goes (`$NIMITZ_HOME/admiralty-web.json`); none: no file
    pub discovery: Option<PathBuf>,
    /// the Env actions run with (the demo's points nowhere)
    pub env: Env,
    /// actions run (false: demo or fixture data, plans only)
    pub live: bool,
    /// `demo`, `fixture`, `sandbox` or `live`
    pub mode: String,
    /// the demo's fixed clock
    pub fixed_now: Option<f64>,
    /// the env a multiplexer is resolved from, per action (live only):
    /// `nimitz_mux::resolve`, so a recorded Herdr server that went down
    /// gives way to a running one without a restart
    pub mux_vars: HashMap<String, String>,
    /// none: read `nimitz --version` (live only)
    pub nimitz_version: Option<String>,
    /// `$NIMITZ_HOME/usage.json` (none: no usage data, the ring shows empty)
    pub usage_file: Option<PathBuf>,
    /// read each live session's transcript tail for its model and context
    /// (false: the demo's made-up figures, `fixtures::demo_ctx`, or none)
    pub transcripts: bool,
    /// the TUI's state file, whose quick switch slots the page shares (none:
    /// the slots live in this server only)
    pub ui_state: Option<PathBuf>,
}

/// The latest model, and the refresh it came from.
#[derive(Default)]
struct Current {
    version: u64,
    json: Arc<String>,
    bundle: Option<Arc<Bundle>>,
}

/// A plan given out, waiting for its confirm.
struct Planned {
    target: String,
    act: Act,
    at: Instant,
    pending: Pending,
}

/// A command the page started (an act after its confirm, a message): it runs
/// on its own thread, and `/api/events` sends the list as an `ops` event
/// whenever one changes, so the page shows what is running.
#[derive(Clone, Debug, serde::Serialize)]
pub struct Op {
    pub id: u64,
    /// the act's word (`start`, `open`, ...) or `message`
    pub act: String,
    pub target: String,
    /// the `nimitz` command that does the same
    pub command: String,
    /// `planning`, `running`, `ok` or `failed`
    pub state: &'static str,
    /// the outcome, when it ends
    pub message: String,
    pub started: f64,
    pub ended: Option<f64>,
}

#[derive(Default)]
struct Ops {
    version: u64,
    next: u64,
    list: Vec<Op>,
}

struct Shared {
    token: String,
    port: u16,
    live: bool,
    env: Env,
    mux_vars: HashMap<String, String>,
    cur: Mutex<Current>,
    changed: Condvar,
    plans: Mutex<HashMap<String, Planned>>,
    stop: AtomicBool,
    kick: Mutex<mpsc::Sender<()>>,
    ui_state: Option<PathBuf>,
    /// the slots when there is no state file (`ui_state` none)
    quick_mem: Mutex<std::collections::BTreeMap<String, String>>,
    /// one quick switch write at a time (each reads, changes and writes the file)
    quick_write: Mutex<()>,
    ops: Mutex<Ops>,
}

/// A running server; `shutdown` (or drop) stops it and removes the discovery file.
pub struct Server {
    pub port: u16,
    pub token: String,
    pub url: String,
    shared: Arc<Shared>,
    http: Arc<tiny_http::Server>,
    discovery: Option<PathBuf>,
    threads: Vec<std::thread::JoinHandle<()>>,
}

impl Server {
    pub fn shutdown(mut self) {
        self.stop_now();
    }

    fn stop_now(&mut self) {
        if self.shared.stop.swap(true, Ordering::SeqCst) {
            return;
        }
        self.shared.changed.notify_all();
        let _ = self.shared.kick.lock().map(|k| k.send(()));
        self.http.unblock();
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
        if let Some(p) = &self.discovery {
            remove_discovery(p, std::process::id());
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop_now();
    }
}

// ------------------------------------------------------------------ pure checks

/// A random token: 32 hex characters from the OS's random source.
pub fn new_token() -> Result<String, String> {
    nimitz_core::admiralty_web::new_token()
}

/// Equal, in time that does not depend on where they differ.
pub fn token_ok(given: Option<&str>, want: &str) -> bool {
    let Some(g) = given else { return false };
    if g.len() != want.len() || want.is_empty() {
        return false;
    }
    g.bytes().zip(want.bytes()).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0
}

/// A `Host` header that names this machine's loopback (`127.0.0.1`,
/// `localhost`, `[::1]`), with this port or none. Anything else is a page
/// on another name pointed at 127.0.0.1 (DNS rebinding): refused.
pub fn host_ok(host: Option<&str>, port: u16) -> bool {
    let Some(h) = host.map(|h| h.trim().to_ascii_lowercase()) else { return false };
    let (name, p) = match h.strip_prefix('[') {
        Some(rest) => match rest.split_once(']') {
            Some((n, tail)) => (format!("[{n}]"), tail.strip_prefix(':')),
            None => return false,
        },
        None => match h.split_once(':') {
            Some((n, p)) => (n.to_string(), Some(p)),
            None => (h.clone(), None),
        },
    };
    if !matches!(name.as_str(), "127.0.0.1" | "localhost" | "[::1]") {
        return false;
    }
    match p {
        None => true,
        Some(p) => p.parse::<u16>().is_ok_and(|p| p == port),
    }
}

/// One query parameter, percent-decoded.
pub fn query_param(url: &str, key: &str) -> Option<String> {
    let q = url.split_once('?')?.1;
    q.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
        (k == key).then(|| percent_decode(v))
    })
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => match std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) {
                Some(v) => {
                    out.push(v);
                    i += 2;
                }
                None => out.push(b'%'),
            },
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The acts that always ask first: they end sessions or remove rows or config.
pub fn dangerous(act: Act) -> bool {
    matches!(act, Act::Stop | Act::Rm | Act::ConfigRm | Act::Sweep)
}

/// `/api/act`'s `act` word (`web_model::act_word` gives them out).
pub fn parse_act(word: &str) -> Result<Act, String> {
    Ok(match word {
        "start" => Act::Start,
        "up" => Act::Up,
        "open" => Act::Open,
        "stop" => Act::Stop,
        "relaunch" | "restart" => Act::Relaunch,
        "sweep" => Act::Sweep,
        "rm" => Act::Rm,
        "adopt" => Act::Adopt,
        "remove" => Act::ConfigRm,
        "restore" | "muster" => Act::Restore,
        "layout" => Act::Layout,
        "layout-ships" => Act::LayoutShips,
        other => return Err(format!("no act {other:?}")),
    })
}

/// `/api/act`'s `target`: `F/SQ/SHIP` (a member), `fleet:F`, `squadron:F/SQ`,
/// `stowaway:<session id>`.
pub fn parse_target(s: &str) -> Result<Target, String> {
    let id = |x: &str| -> Result<Id, String> {
        let id = Id(x.to_string());
        if id.well_formed() {
            Ok(id)
        } else {
            Err(format!("{x:?} is not a member id (F, F/SQ or F/SQ/SHIP)"))
        }
    };
    if let Some(f) = s.strip_prefix("fleet:") {
        let id = id(f)?;
        return if id.parts().len() == 1 { Ok(Target::Fleet(id)) } else { Err(format!("{f:?} is not a fleet")) };
    }
    if let Some(q) = s.strip_prefix("squadron:") {
        let id = id(q)?;
        return if id.parts().len() == 2 { Ok(Target::Squadron(id)) } else { Err(format!("{q:?} is not a squadron")) };
    }
    if let Some(sid) = s.strip_prefix("stowaway:") {
        if sid.is_empty() || !sid.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err(format!("{sid:?} is not a session id"));
        }
        return Ok(Target::Stowaway(sid.to_string()));
    }
    Ok(Target::Member(id(s)?))
}

// ------------------------------------------------------------------ discovery

/// `$NIMITZ_HOME/admiralty-web.json`, 0600: it holds the token.
pub fn discovery_path(env: &Env) -> PathBuf {
    nimitz_core::admiralty_web::discovery_path(env)
}

/// Write the discovery file, unless another live server's is there (two
/// servers on different ports: the first keeps it). Returns whether it wrote.
pub fn write_discovery(path: &Path, url: &str, port: u16, token: &str) -> Result<bool, String> {
    if let Some(pid) = discovery_pid(path) {
        if pid != std::process::id() as i64 && nimitz_core::os::pid_alive(pid) {
            return Ok(false);
        }
    }
    let body = json!({"url": url, "port": port, "token": token, "pid": std::process::id(), "started_at": nimitz_core::evidence::now()});
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let tmp = dir.join(format!(".admiralty-web.json.tmp-{}", std::process::id()));
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut f = o.open(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
    f.write_all(format!("{body:#}\n").as_bytes()).map_err(|e| e.to_string())?;
    drop(f);
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("{}: {e}", path.display())
    })?;
    Ok(true)
}

fn discovery_pid(path: &Path) -> Option<i64> {
    let v: Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    v.get("pid")?.as_i64()
}

/// Remove the discovery file if it is this process's.
pub fn remove_discovery(path: &Path, pid: u32) {
    if discovery_pid(path) == Some(pid as i64) {
        let _ = std::fs::remove_file(path);
    }
}

// ------------------------------------------------------------------ start

/// Bind 127.0.0.1, start the loader, wait for the first model, write the
/// discovery file, and serve.
pub fn start(cfg: Config, make: SourceMaker) -> Result<Server, String> {
    let token = match cfg.token.clone().filter(|t| !t.is_empty()) {
        Some(t) => t,
        None => new_token()?,
    };
    let http = tiny_http::Server::http(("127.0.0.1", cfg.port)).map_err(|e| format!("cannot listen on 127.0.0.1:{}: {e}", cfg.port))?;
    let port = http.server_addr().to_ip().map(|a| a.port()).ok_or("no TCP address")?;
    let http = Arc::new(http);
    let (kick_tx, kick_rx) = mpsc::channel::<()>();
    let shared = Arc::new(Shared {
        token: token.clone(),
        port,
        live: cfg.live,
        env: cfg.env.clone(),
        mux_vars: cfg.mux_vars.clone(),
        cur: Mutex::new(Current::default()),
        changed: Condvar::new(),
        plans: Mutex::new(HashMap::new()),
        stop: AtomicBool::new(false),
        kick: Mutex::new(kick_tx),
        ui_state: cfg.ui_state.clone(),
        quick_mem: Mutex::new(if cfg.mode == "demo" {
            [("1", "MAIN/ARGOS/BOLT"), ("2", "MAIN/KITS/PIPELINE"), ("3", "MAIN/ARGOS")].into_iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
        } else {
            Default::default()
        }),
        quick_write: Mutex::new(()),
        ops: Mutex::new(Ops::default()),
    });
    let version = Arc::new(Mutex::new(cfg.nimitz_version.clone()));
    if cfg.live && cfg.nimitz_version.is_none() {
        let slot = version.clone();
        std::thread::spawn(move || {
            let out = std::process::Command::new(actions::nimitz_bin()).arg("--version").stdin(std::process::Stdio::null()).output();
            let text = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
            *slot.lock().unwrap_or_else(|p| p.into_inner()) = Some(text.split_whitespace().nth(1).unwrap_or("?").to_string());
        });
    }
    let mut threads = vec![];
    // the loader: owns the source (built on its own thread, as the TUI's)
    {
        let sh = shared.clone();
        let (interval, fixed_now, live, mode) = (cfg.interval, cfg.fixed_now, cfg.live, cfg.mode.clone());
        let (usage_file, transcripts, env) = (cfg.usage_file.clone(), cfg.transcripts, cfg.env.clone());
        threads.push(std::thread::spawn(move || {
            let mut src = make();
            let mut ctxs = crate::usage::CtxCache::default();
            while !sh.stop.load(Ordering::SeqCst) {
                let mut b = src.load();
                crate::data::mark_panes(&mut b);
                let now = fixed_now.unwrap_or_else(nimitz_core::evidence::now);
                // the transcripts' tails and usage.json: read here, never on a request
                let (ctx, usage) = if mode == "demo" {
                    (crate::fixtures::demo_ctx(&b.snap), Some(crate::fixtures::demo_usage(now)))
                } else {
                    let ctx = if transcripts { ctxs.load(&env, &b.snap) } else { HashMap::new() };
                    (ctx, usage_file.as_ref().map(|p| crate::usage::read_usage(p, now)))
                };
                let meta = Meta { live, mode: mode.clone(), nimitz_version: version.lock().unwrap_or_else(|p| p.into_inner()).clone(), ctx, usage, quick: quick_now(&sh) };
                let model = web_model::build(&b, now, &meta);
                let text = serde_json::to_string(&model).unwrap_or_else(|e| json!({"error": e.to_string()}).to_string());
                {
                    let mut c = sh.cur.lock().unwrap_or_else(|p| p.into_inner());
                    c.bundle = Some(Arc::new(b));
                    if *c.json != text {
                        c.json = Arc::new(text);
                        c.version += 1;
                        sh.changed.notify_all();
                    }
                }
                // the quick first look is followed by the full one at once
                let wait = if model.partial { Duration::from_millis(50) } else { interval };
                match kick_rx.recv_timeout(wait) {
                    Ok(()) | Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
        }));
    }
    // the first model, before anyone asks
    {
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut c = shared.cur.lock().unwrap_or_else(|p| p.into_inner());
        while c.version == 0 && Instant::now() < deadline {
            c = shared.changed.wait_timeout(c, Duration::from_millis(200)).unwrap_or_else(|p| p.into_inner()).0;
        }
    }
    // the acceptor: one thread per request (the event stream holds its own)
    {
        let (sh, http) = (shared.clone(), http.clone());
        threads.push(std::thread::spawn(move || {
            while !sh.stop.load(Ordering::SeqCst) {
                match http.recv_timeout(Duration::from_millis(250)) {
                    Ok(Some(req)) => {
                        let sh = sh.clone();
                        std::thread::spawn(move || handle(&sh, req));
                    }
                    Ok(None) => {}
                    Err(_) => {
                        if sh.stop.load(Ordering::SeqCst) {
                            break;
                        }
                    }
                }
            }
        }));
    }
    let url = format!("http://127.0.0.1:{port}/?t={token}");
    let mut discovery = None;
    if let Some(p) = &cfg.discovery {
        match write_discovery(p, &url, port, &token) {
            Ok(true) => discovery = Some(p.clone()),
            Ok(false) => eprintln!("[WARN] {} belongs to another running admiralty serve; not replaced", p.display()),
            Err(e) => eprintln!("[WARN] discovery file not written: {e}"),
        }
    }
    Ok(Server { port, token, url, shared, http, discovery, threads })
}

// ------------------------------------------------------------------ the process

static STOP_SIGNAL: AtomicBool = AtomicBool::new(false);

#[cfg(unix)]
extern "C" fn on_stop_signal(_: libc::c_int) {
    STOP_SIGNAL.store(true, Ordering::SeqCst);
}

#[cfg(windows)]
unsafe extern "system" fn on_console_ctrl(_: u32) -> windows_sys::core::BOOL {
    STOP_SIGNAL.store(true, Ordering::SeqCst);
    1
}

/// Block until SIGINT, SIGTERM or SIGHUP (Windows: ctrl-c or the console
/// closing), so the caller can shut down and remove the discovery file.
pub fn wait_for_stop_signal() {
    #[cfg(unix)]
    unsafe {
        let h = on_stop_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
        libc::signal(libc::SIGINT, h);
        libc::signal(libc::SIGTERM, h);
        libc::signal(libc::SIGHUP, h);
    }
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::System::Console::SetConsoleCtrlHandler(Some(on_console_ctrl), 1);
    }
    while !STOP_SIGNAL.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// `--open`: the system's browser on `url`.
pub fn open_in_browser(url: &str) {
    let r = if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg(url).spawn()
    } else if cfg!(windows) {
        std::process::Command::new("cmd").args(["/C", "start", "", url]).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(url).spawn()
    };
    if let Err(e) = r {
        eprintln!("[WARN] could not open a browser ({e}); open {url}");
    }
}

// ------------------------------------------------------------------ requests

fn header<'a>(req: &'a Request, name: &str) -> Option<&'a str> {
    req.headers().iter().find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(name)).map(|h| h.value.as_str())
}

fn hdr(k: &str, v: &str) -> Header {
    Header::from_bytes(k.as_bytes(), v.as_bytes()).expect("a valid header")
}

/// Headers every response carries: no caching, no sniffing, no referrer
/// (the page URL holds the token), and a policy that lets the page talk to
/// this server and Google Fonts only.
fn common(r: Response<std::io::Cursor<Vec<u8>>>) -> Response<std::io::Cursor<Vec<u8>>> {
    r.with_header(hdr("Cache-Control", "no-store"))
        .with_header(hdr("X-Content-Type-Options", "nosniff"))
        .with_header(hdr("Referrer-Policy", "no-referrer"))
        .with_header(hdr("X-Frame-Options", "DENY"))
}

fn send(req: Request, code: u16, ctype: &str, body: String) {
    let r = common(Response::from_string(body)).with_status_code(StatusCode(code)).with_header(hdr("Content-Type", ctype));
    let _ = req.respond(r);
}

fn send_json(req: Request, code: u16, v: &Value) {
    send(req, code, "application/json; charset=utf-8", v.to_string());
}

fn err(req: Request, code: u16, msg: &str) {
    send_json(req, code, &json!({"ok": false, "error": msg}));
}

/// The page's Content-Security-Policy: inline script and style (one file),
/// fonts from Google, requests to this origin only.
const CSP: &str = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline' https://fonts.googleapis.com; font-src https://fonts.gstatic.com; connect-src 'self'; img-src 'self' data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

fn handle(sh: &Arc<Shared>, mut req: Request) {
    if !host_ok(header(&req, "Host"), sh.port) {
        return err(req, 403, "Host must be 127.0.0.1 or localhost");
    }
    let url = req.url().to_string();
    let path = url.split('?').next().unwrap_or("").to_string();
    let method = req.method().clone();
    match (method.clone(), path.as_str()) {
        (Method::Get | Method::Head, "/healthz") => return send(req, 200, "text/plain; charset=utf-8", "ok".into()),
        (Method::Get | Method::Head, "/" | "/index.html") => {
            let r = common(Response::from_string(INDEX_HTML)).with_header(hdr("Content-Type", "text/html; charset=utf-8")).with_header(hdr("Content-Security-Policy", CSP));
            let _ = req.respond(r);
            return;
        }
        _ => {}
    }
    if !path.starts_with("/api/") {
        return err(req, 404, "not found");
    }
    let given = header(&req, "X-Admiralty-Token").map(str::to_string).or_else(|| if path == "/api/events" { query_param(&url, "t") } else { None });
    if !token_ok(given.as_deref(), &sh.token) {
        return err(req, 401, "missing or wrong token (X-Admiralty-Token, or t= for /api/events)");
    }
    match (method, path.as_str()) {
        (Method::Get, "/api/model") => {
            let json = sh.cur.lock().unwrap_or_else(|p| p.into_inner()).json.clone();
            send(req, 200, "application/json; charset=utf-8", json.to_string());
        }
        (Method::Get, "/api/events") => events(sh, req),
        (Method::Post, "/api/act" | "/api/message" | "/api/jump" | "/api/quick") => {
            let mut body = String::new();
            if req.as_reader().take(MAX_BODY + 1).read_to_string(&mut body).is_err() || body.len() as u64 > MAX_BODY {
                return err(req, 413, "body too large or not UTF-8");
            }
            let v: Value = match serde_json::from_str(&body) {
                Ok(v) => v,
                Err(e) => return err(req, 400, &format!("body is not JSON: {e}")),
            };
            let (code, out) = match path.as_str() {
                "/api/act" => act(sh, &v),
                "/api/message" => message(sh, &v),
                "/api/quick" => quick(sh, &v),
                _ => jump(sh, &v),
            };
            send_json(req, code, &out);
        }
        (_, "/api/model" | "/api/events" | "/api/act" | "/api/message" | "/api/jump" | "/api/quick") => err(req, 405, "method not allowed"),
        _ => err(req, 404, "not found"),
    }
}

/// Server-Sent Events: the model now, again whenever it changes, and a
/// heartbeat comment every `HEARTBEAT`. Ends when the client goes.
fn events(sh: &Shared, req: Request) {
    let mut w = req.into_writer();
    let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: keep-alive\r\n\r\n";
    if w.write_all(head.as_bytes()).and_then(|()| w.flush()).is_err() {
        return;
    }
    let mut seen = 0u64;
    let mut seen_ops = u64::MAX;
    let mut beat = Instant::now();
    loop {
        if sh.stop.load(Ordering::SeqCst) {
            return;
        }
        let next = {
            let mut c = sh.cur.lock().unwrap_or_else(|p| p.into_inner());
            if c.version == seen {
                c = sh.changed.wait_timeout(c, Duration::from_secs(1)).unwrap_or_else(|p| p.into_inner()).0;
            }
            (c.version != seen).then(|| (c.version, c.json.clone()))
        };
        let wrote = match next {
            Some((v, json)) => {
                seen = v;
                beat = Instant::now();
                w.write_all(format!("event: model\nid: {v}\ndata: {json}\n\n").as_bytes())
            }
            None if beat.elapsed() >= HEARTBEAT => {
                beat = Instant::now();
                w.write_all(b": heartbeat\n\n")
            }
            None => Ok(()),
        };
        if wrote.and_then(|()| w.flush()).is_err() {
            return;
        }
        // the ops list, once the first model is out (the stream starts with the model)
        let ops = if seen == 0 {
            None
        } else {
            let o = sh.ops.lock().unwrap_or_else(|p| p.into_inner());
            (o.version != seen_ops).then(|| (o.version, serde_json::to_string(&o.list).unwrap_or_else(|_| "[]".into())))
        };
        if let Some((v, list)) = ops {
            seen_ops = v;
            if w.write_all(format!("event: ops\ndata: {list}\n\n").as_bytes()).and_then(|()| w.flush()).is_err() {
                return;
            }
        }
    }
}

fn bundle(sh: &Shared) -> Option<Arc<Bundle>> {
    sh.cur.lock().unwrap_or_else(|p| p.into_inner()).bundle.clone()
}

/// The multiplexer settings now (`nimitz_mux::resolve` of the env).
fn mux_vars(sh: &Shared) -> HashMap<String, String> {
    if sh.mux_vars.is_empty() {
        return HashMap::new();
    }
    nimitz_mux::resolve(&sh.env, &sh.mux_vars, true).vars
}

/// The Ctx an action runs in: the multiplexer detected now, on this thread
/// (an adapter never crosses threads); none for demo data.
fn ctx(sh: &Shared) -> Ctx {
    let mux: Box<dyn nimitz_mux::Mux> = if sh.live { nimitz_mux::detect(&mux_vars(sh)) } else { Box::new(nimitz_mux::none::NoMux) };
    Ctx { env: sh.env.clone(), mux, live: sh.live, exit_after_jump: false }
}

fn kick(sh: &Shared) {
    let _ = sh.kick.lock().map(|k| k.send(()));
}

/// A new op in `ops`; its id.
fn op_start(sh: &Shared, act: &str, target: &str, command: &str, state: &'static str) -> u64 {
    let now = nimitz_core::evidence::now();
    let mut o = sh.ops.lock().unwrap_or_else(|p| p.into_inner());
    o.next += 1;
    let id = o.next;
    o.list.retain(|x| x.ended.map(|e| now - e < OP_KEEP.as_secs_f64()).unwrap_or(true));
    o.list.push(Op { id, act: act.into(), target: target.into(), command: command.into(), state, message: String::new(), started: now, ended: None });
    let over = o.list.len().saturating_sub(OP_MAX);
    o.list.drain(..over);
    o.version += 1;
    drop(o);
    sh.changed.notify_all();
    id
}

/// An op moves on: `running`, or it ends (`ok`, `failed`) with its message.
fn op_set(sh: &Shared, id: u64, state: &'static str, message: &str) {
    let mut o = sh.ops.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(x) = o.list.iter_mut().find(|x| x.id == id) {
        x.state = state;
        x.message = message.into();
        if matches!(state, "ok" | "failed") {
            x.ended = Some(nimitz_core::evidence::now());
        }
    }
    o.version += 1;
    drop(o);
    sh.changed.notify_all();
}

/// The quick switch slots now: the TUI's state file's, else this server's.
fn quick_now(sh: &Shared) -> std::collections::BTreeMap<String, String> {
    match &sh.ui_state {
        Some(p) => crate::app::read_quick(p).unwrap_or_default(),
        None => sh.quick_mem.lock().unwrap_or_else(|p| p.into_inner()).clone(),
    }
}

/// `POST /api/quick {slot, member}`: put a member in a quick switch slot
/// (`1`..`9`, `0`), or empty it (`member: null`); the member leaves any
/// other slot. Written to the TUI's state file, so both share the slots.
fn quick(sh: &Shared, v: &Value) -> (u16, Value) {
    let fail = |code: u16, e: String| (code, json!({"ok": false, "error": e}));
    let Some(slot) =
        v.get("slot").and_then(Value::as_str).and_then(|s| s.chars().next().filter(|_| s.len() == 1)).filter(|c| crate::app::QUICK_KEYS.contains(c))
    else {
        return fail(400, "slot: 1 to 9, or 0".into());
    };
    let member = match v.get("member") {
        None | Some(Value::Null) => None,
        Some(m) => match m.as_str().map(parse_target) {
            Some(Ok(Target::Member(id))) => Some(id),
            _ => return fail(400, "member: a member path, or null to empty the slot".into()),
        },
    };
    if let Some(id) = &member {
        if !bundle(sh).is_some_and(|b| actions::find_member(&b.snap, id).is_some()) {
            return fail(404, format!("{id} is not in the fleets"));
        }
    }
    let m = member.as_ref().map(|i| i.0.as_str());
    let slots = match &sh.ui_state {
        Some(p) => {
            let written = {
                let _one = sh.quick_write.lock().unwrap_or_else(|p| p.into_inner());
                crate::app::write_quick(p, slot, m)
            };
            match written {
                Ok(q) => q,
                Err(e) => return fail(409, e),
            }
        }
        None => {
            let mut q = sh.quick_mem.lock().unwrap_or_else(|p| p.into_inner());
            match m {
                Some(m) => {
                    q.retain(|_, p| p != m);
                    q.insert(slot.to_string(), m.to_string());
                }
                None => {
                    q.remove(&slot.to_string());
                }
            }
            q.clone()
        }
    };
    kick(sh);
    (200, json!({"ok": true, "quick": slots}))
}

/// The plan for `act` on `target`, chosen as the TUI's `start_act` does:
/// the CLI plans start, restart, up and restore (and a member's open) on
/// live data; layout is core's; the rest is `actions::prepare`.
fn plan_for(ctx: &Ctx, b: &Bundle, target: &Target, act: Act, adopt_as: Option<&Id>) -> Result<Pending, String> {
    match (act, target) {
        (Act::Restore | Act::Start | Act::Relaunch | Act::Up, _) if ctx.live => actions::prepare_start(ctx, b.mux_caps, &b.snap, target, act),
        (Act::Restore, _) => Err("demo data: a restore plan needs the nimitz CLI and a live fleet".into()),
        (Act::Layout | Act::LayoutShips, Target::Fleet(f)) => actions::prepare_layout(ctx, b.mux_caps, &b.snap, &b.panes, f, act == Act::LayoutShips),
        (Act::Open, Target::Member(_)) if ctx.live => {
            actions::available(b.mux_caps, &b.snap, target, act)?;
            actions::prepare_start(ctx, b.mux_caps, &b.snap, target, act)
        }
        _ => actions::prepare(ctx, b.mux_caps, &b.snap, target, act, adopt_as),
    }
}

fn plan_json(p: &Pending) -> Value {
    let issues = |v: &[nimitz_core::Issue]| v.iter().map(|i| json!({"code": i.code, "severity": web_model::severity_key(i.severity), "message": i.message, "fix": i.fix})).collect::<Vec<_>>();
    json!({
        "command": p.command,
        "summary": p.plan.summary,
        "steps": p.plan.steps.iter().map(|s| json!({"id": s.id.as_ref().map(|i| i.0.clone()), "cmd": actions::shell(&s.cmd), "why": s.why})).collect::<Vec<_>>(),
        "warnings": issues(&p.plan.warnings),
        "refusals": issues(&p.plan.refusals),
    })
}

/// Take a plan id given for this target and act within `CONFIRM_TTL`; it is
/// good once.
/// The plan a `plan_id` was given out with, once (and its age), when it is
/// for this target and act and still good.
fn redeem(sh: &Shared, plan_id: Option<&str>, target: &str, act: Act) -> Option<(Pending, Duration)> {
    let mut plans = sh.plans.lock().unwrap_or_else(|p| p.into_inner());
    plans.retain(|_, p| p.at.elapsed() < CONFIRM_TTL);
    match plan_id.and_then(|id| plans.remove(id)) {
        Some(p) if p.target == target && p.act == act => Some((p.pending, p.at.elapsed())),
        _ => None,
    }
}

/// `POST /api/act {target, act, confirm, plan_id?, as?}`. Without `confirm`
/// it returns the plan and a `plan_id`; with it, the act runs as an op (its
/// own thread; the answer comes at once with the op's id, and the `ops`
/// event follows it): the plan given out with `plan_id` when it is under
/// `REUSE_PLAN` old, else one made again on the latest data. A dangerous act
/// runs only with a `plan_id` from its own plan.
fn act(sh: &Arc<Shared>, v: &Value) -> (u16, Value) {
    let (Some(target_s), Some(act_s)) = (v.get("target").and_then(Value::as_str), v.get("act").and_then(Value::as_str)) else {
        return (400, json!({"ok": false, "error": "needs target and act"}));
    };
    let target = match parse_target(target_s) {
        Ok(t) => t,
        Err(e) => return (400, json!({"ok": false, "error": e})),
    };
    let act = match parse_act(act_s) {
        Ok(a) => a,
        Err(e) => return (400, json!({"ok": false, "error": e})),
    };
    let adopt_as = match v.get("as").and_then(Value::as_str) {
        Some(s) => match parse_target(s) {
            Ok(Target::Member(id)) if id.role() == nimitz_core::Role::Ship => Some(id),
            _ => return (400, json!({"ok": false, "error": format!("adopt as {s:?}: name a ship, F/SQ/SHIP")})),
        },
        None => None,
    };
    let confirm = v.get("confirm").and_then(Value::as_bool).unwrap_or(false);
    let Some(b) = bundle(sh) else { return (503, json!({"ok": false, "error": "loading"})) };
    let key = format!("{target_s}\u{0}{}", adopt_as.as_ref().map(|i| i.0.as_str()).unwrap_or(""));
    if !confirm {
        let ctx = ctx(sh);
        let p = match plan_for(&ctx, &b, &target, act, adopt_as.as_ref()) {
            Ok(p) => p,
            Err(why) => return (409, json!({"ok": false, "error": format!("{}: not available. {why}", act.word())})),
        };
        let plan_id = match new_token() {
            Ok(t) => t,
            Err(e) => return (500, json!({"ok": false, "error": e})),
        };
        let out = json!({"ok": true, "confirmed": false, "plan_id": plan_id, "act": web_model::act_word(act), "target": target_s, "dangerous": dangerous(act), "runs": p.plan.ok(), "live": sh.live, "plan": plan_json(&p)});
        sh.plans.lock().unwrap_or_else(|p| p.into_inner()).insert(plan_id, Planned { target: key, act, at: Instant::now(), pending: p });
        return (200, out);
    }
    let plan_id = v.get("plan_id").and_then(Value::as_str);
    let redeemed = redeem(sh, plan_id, &key, act);
    if dangerous(act) && redeemed.is_none() {
        return (409, json!({"ok": false, "error": format!("{} asks first: plan it (confirm: false), then confirm with its plan_id within {}s", act.word(), CONFIRM_TTL.as_secs())}));
    }
    let fresh = redeemed.filter(|(_, age)| *age < REUSE_PLAN).map(|(p, _)| p);
    if sh.live {
        let command = fresh.as_ref().map(|p| p.command.clone()).unwrap_or_else(|| format!("nimitz {} {target_s}", act.word()));
        let id = op_start(sh, act.word(), target_s, &command, if fresh.is_some() { "running" } else { "planning" });
        let sh2 = sh.clone();
        std::thread::spawn(move || run_op(&sh2, id, b, target, act, adopt_as, fresh));
        return (202, json!({"ok": true, "confirmed": true, "op": id, "message": format!("{command} ...")}));
    }
    // demo data: the plan made again, nothing runs
    let ctx = ctx(sh);
    let p = match plan_for(&ctx, &b, &target, act, adopt_as.as_ref()) {
        Ok(p) => p,
        Err(why) => return (409, json!({"ok": false, "error": format!("{}: not available. {why}", act.word())})),
    };
    if !p.plan.ok() {
        let first = p.plan.refusals.first().map(|i| format!("[{}] {}", i.code, i.message)).unwrap_or_default();
        return (409, json!({"ok": false, "error": format!("{}: refused. {first}", act.word()), "plan": plan_json(&p)}));
    }
    (200, json!({"ok": true, "confirmed": true, "demo": true, "message": format!("demo data: would run {}", p.command), "plan": plan_json(&p)}))
}

/// An act's op, on its own thread: plan it again when its plan is not fresh,
/// then run it and record the outcome (the action log, the op, a reload).
fn run_op(sh: &Arc<Shared>, id: u64, b: Arc<Bundle>, target: Target, act: Act, adopt_as: Option<Id>, fresh: Option<Pending>) {
    let ctx = ctx(sh);
    let p = match fresh {
        Some(p) => p,
        None => match plan_for(&ctx, &b, &target, act, adopt_as.as_ref()) {
            Ok(p) => p,
            Err(why) => return op_set(sh, id, "failed", &format!("{}: not available. {why}", act.word())),
        },
    };
    if !p.plan.ok() {
        let first = p.plan.refusals.first().map(|i| format!("[{}] {}", i.code, i.message)).unwrap_or_default();
        return op_set(sh, id, "failed", &format!("{}: refused. {first}", act.word()));
    }
    {
        let mut o = sh.ops.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(x) = o.list.iter_mut().find(|x| x.id == id) {
            x.command = p.command.clone();
        }
    }
    op_set(sh, id, "running", "");
    actions::log(&ctx.env, p.act.word(), &format!("{} (web)", p.command));
    if let Err(e) = actions::open_panes(&ctx, &p) {
        actions::log(&ctx.env, &format!("{} result", p.act.word()), &e);
        kick(sh);
        return op_set(sh, id, "failed", &format!("{}: {e}", p.act.word()));
    }
    let o = actions::apply(&ctx.env, &p);
    let (ok, mut msg) = actions::outcome_text(&p, &o);
    actions::log(&ctx.env, &format!("{} result", p.act.word()), &msg);
    // a member given a pane (open) is focused in Herdr: in Acto, its pane comes forward too
    if ok && act == Act::Open && matches!(target, Target::Member(_)) {
        msg.push_str(&acto_front(sh));
    }
    kick(sh);
    op_set(sh, id, if ok { "ok" } else { "failed" }, &msg);
}

/// `POST /api/message {member, text}`: `nimitz signal <id> -- <text>` (it
/// types into the member's tab, opening it first when it has none).
fn message(sh: &Arc<Shared>, v: &Value) -> (u16, Value) {
    let (Some(member), Some(text)) = (v.get("member").and_then(Value::as_str), v.get("text").and_then(Value::as_str)) else {
        return (400, json!({"ok": false, "error": "needs member and text"}));
    };
    let id = match parse_target(member) {
        Ok(Target::Member(id)) => id,
        _ => return (400, json!({"ok": false, "error": format!("{member:?} is not a member id")})),
    };
    let text = nimitz_mux::sanitize_text(text);
    if text.trim().is_empty() || text.len() > MAX_MESSAGE {
        return (400, json!({"ok": false, "error": format!("text: 1 to {MAX_MESSAGE} characters, no control characters")}));
    }
    let Some(b) = bundle(sh) else { return (503, json!({"ok": false, "error": "loading"})) };
    let Some(m) = actions::find_member(&b.snap, &id) else { return (404, json!({"ok": false, "error": format!("{id} is not in the snapshot")})) };
    if !crate::view::member_live(m) {
        return (409, json!({"ok": false, "error": format!("{id} is not running; a message never wakes it (start it first)")}));
    }
    let command = format!("nimitz signal {} {}", actions::quote(&id.0), actions::quote(&text));
    if !sh.live {
        return (200, json!({"ok": true, "demo": true, "message": format!("demo data: would run {command}")}));
    }
    let op = op_start(sh, "message", &id.0, &command, "running");
    let said = format!("Sending to {id}");
    let sh2 = sh.clone();
    std::thread::spawn(move || {
        let sh = &sh2;
        let bin = actions::nimitz_bin();
        let out = actions::cli_command(&sh.env, &bin).args(["signal", "--yes", &id.0, "--", &text]).stdin(std::process::Stdio::null()).output();
        let sent = format!("{id} (web): {text}");
        match out {
            Ok(o) if o.status.success() => {
                actions::log(&sh.env, "message", &sent);
                kick(sh);
                op_set(sh, op, "ok", &format!("Sent to {id}"));
            }
            Ok(o) => {
                let stderr = String::from_utf8_lossy(&o.stderr);
                let why = stderr.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("no output").to_string();
                actions::log(&sh.env, "message refused", &format!("{sent} ({why})"));
                op_set(sh, op, "failed", &format!("Not sent to {id}: {why}"));
            }
            Err(e) => {
                actions::log(&sh.env, "message failed", &format!("{sent} ({bin}: {e})"));
                op_set(sh, op, "failed", &format!("{bin}: {e}"));
            }
        }
    });
    (202, json!({"ok": true, "op": op, "message": said}))
}

/// `POST /api/jump {member}`: focus the member's pane (`jump_target`).
/// In Acto, the pane that shows Herdr comes forward too (after the Herdr
/// focus); what to add to the jump's message. No Acto: nothing.
fn acto_front(sh: &Shared) -> String {
    match crate::acto::focus_herdr_pane_bounded(crate::acto::herdr_session_of(&mux_vars(sh))) {
        Ok(Some(p)) => {
            actions::log(&sh.env, "focus acto", &p);
            format!(" (Acto pane {p})")
        }
        Ok(None) => String::new(),
        Err(e) => {
            actions::log(&sh.env, "focus acto failed", &e);
            format!("; Acto: {e}")
        }
    }
}

fn jump(sh: &Shared, v: &Value) -> (u16, Value) {
    let Some(member) = v.get("member").and_then(Value::as_str) else { return (400, json!({"ok": false, "error": "needs member"})) };
    let Some(b) = bundle(sh) else { return (503, json!({"ok": false, "error": "loading"})) };
    let pane_id = match parse_target(member) {
        Ok(Target::Member(id)) => match actions::find_member(&b.snap, &id) {
            Some(m) => m.pane.clone(),
            None => return (404, json!({"ok": false, "error": format!("{id} is not in the snapshot")})),
        },
        Ok(Target::Stowaway(sid)) => crate::data::pane_for(Some(&sid), &b.panes).map(|p| p.pane.pane_id.clone()),
        _ => return (400, json!({"ok": false, "error": format!("{member:?} is not a member id or stowaway:<session>")})),
    };
    let pane = match actions::jump_target(b.mux_caps, pane_id.as_deref(), &b.panes) {
        Ok(p) => p,
        Err(why) => return (409, json!({"ok": false, "error": why})),
    };
    if !sh.live {
        return (200, json!({"ok": true, "demo": true, "message": format!("demo data: would focus pane {}", pane.pane_id)}));
    }
    let ctx = ctx(sh);
    match ctx.mux.focus_now(&pane) {
        Ok(()) => {
            actions::log(&ctx.env, "focus", &pane.pane_id);
            let acto = acto_front(sh);
            (200, json!({"ok": true, "message": format!("Focused pane {}{acto}", pane.pane_id)}))
        }
        Err(e @ nimitz_mux::MuxError::Unfocused(_)) => {
            actions::log(&ctx.env, "focus", &pane.pane_id);
            let acto = acto_front(sh);
            (200, json!({"ok": true, "message": format!("Pane {}: {e}{acto}", pane.pane_id)}))
        }
        Err(e) => (500, json!({"ok": false, "error": format!("Could not focus {}: {e}", pane.pane_id)})),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn demo_shared() -> Arc<Shared> {
        let (tx, _rx) = mpsc::channel();
        let mut b = crate::fixtures::demo();
        crate::data::mark_panes(&mut b);
        let cur = Current { version: 1, json: Arc::new("{}".into()), bundle: Some(Arc::new(b)) };
        Arc::new(Shared {
            token: "t0k3n".into(),
            port: 7690,
            live: false,
            env: crate::fixtures::demo_env(),
            mux_vars: HashMap::new(),
            cur: Mutex::new(cur),
            changed: Condvar::new(),
            plans: Mutex::new(HashMap::new()),
            stop: AtomicBool::new(false),
            kick: Mutex::new(tx),
            ui_state: None,
            quick_mem: Default::default(),
            quick_write: Mutex::new(()),
            ops: Mutex::new(Ops::default()),
        })
    }

    #[test]
    fn ops_are_listed_moved_on_and_kept_in_bounds() {
        let sh = demo_shared();
        let a = op_start(&sh, "start", "MAIN/ARGOS", "nimitz start MAIN/ARGOS", "planning");
        let b = op_start(&sh, "message", "MAIN/ARGOS", "nimitz signal MAIN/ARGOS hi", "running");
        op_set(&sh, a, "running", "");
        op_set(&sh, a, "ok", "start: done");
        {
            let o = sh.ops.lock().unwrap();
            assert_eq!(o.version, 4, "each change is a new version for the event stream");
            let x = o.list.iter().find(|x| x.id == a).unwrap();
            assert_eq!((x.state, x.message.as_str()), ("ok", "start: done"));
            assert!(x.ended.is_some());
            assert!(o.list.iter().find(|x| x.id == b).unwrap().ended.is_none(), "still running");
        }
        for i in 0..OP_MAX + 5 {
            op_start(&sh, "start", &format!("MAIN/S{i}"), "nimitz start", "running");
        }
        assert_eq!(sh.ops.lock().unwrap().list.len(), OP_MAX, "the oldest go");
    }

    #[test]
    fn the_token_must_match_exactly() {
        assert!(token_ok(Some("abc"), "abc"));
        assert!(!token_ok(Some("abd"), "abc"));
        assert!(!token_ok(Some("ab"), "abc"));
        assert!(!token_ok(None, "abc"));
        assert!(!token_ok(Some(""), ""), "an empty token never matches");
        let t = new_token().unwrap();
        assert_eq!(t.len(), 32);
        assert_ne!(t, new_token().unwrap());
    }

    #[test]
    fn only_a_loopback_host_on_this_port() {
        for ok in ["127.0.0.1:7690", "localhost:7690", "LOCALHOST:7690", "[::1]:7690", "127.0.0.1", "localhost"] {
            assert!(host_ok(Some(ok), 7690), "{ok}");
        }
        for bad in ["evil.example:7690", "127.0.0.1:80", "127.0.0.1.evil.example:7690", "localhost.:7690", "[::1]:1", "10.0.0.5:7690", "", "[::1"] {
            assert!(!host_ok(Some(bad), 7690), "{bad}");
        }
        assert!(!host_ok(None, 7690), "no Host header");
    }

    #[test]
    fn query_params_decode() {
        assert_eq!(query_param("/api/events?t=ab%20c&x=1", "t").as_deref(), Some("ab c"));
        assert_eq!(query_param("/api/events?x=1", "t"), None);
        assert_eq!(query_param("/api/events", "t"), None);
        assert_eq!(query_param("/?t=%zz", "t").as_deref(), Some("%zz"));
    }

    #[test]
    fn targets_and_acts_parse() {
        assert_eq!(parse_target("MAIN/ARGOS/BOLT"), Ok(Target::Member(Id("MAIN/ARGOS/BOLT".into()))));
        assert_eq!(parse_target("fleet:MAIN"), Ok(Target::Fleet(Id("MAIN".into()))));
        assert_eq!(parse_target("squadron:MAIN/ARGOS"), Ok(Target::Squadron(Id("MAIN/ARGOS".into()))));
        assert_eq!(parse_target("stowaway:ee11ee11"), Ok(Target::Stowaway("ee11ee11".into())));
        for bad in ["", "main", "fleet:MAIN/ARGOS", "squadron:MAIN", "stowaway:", "stowaway:a b", "A/B/C/D"] {
            assert!(parse_target(bad).is_err(), "{bad}");
        }
        assert_eq!(parse_act("remove"), Ok(Act::ConfigRm));
        assert!(parse_act("rm -rf").is_err());
        assert!(dangerous(Act::Stop) && dangerous(Act::Rm) && dangerous(Act::ConfigRm) && dangerous(Act::Sweep));
        assert!(!dangerous(Act::Start) && !dangerous(Act::Open) && !dangerous(Act::Relaunch));
    }

    #[test]
    fn a_dangerous_act_runs_only_after_its_own_plan() {
        let sh = demo_shared();
        let stop = |confirm: bool, plan_id: Option<&str>| act(&sh, &json!({"target": "MAIN/ARGOS", "act": "stop", "confirm": confirm, "plan_id": plan_id}));
        // straight to confirm: refused
        let (code, v) = stop(true, None);
        assert_eq!(code, 409, "{v}");
        // a made-up plan id: refused
        assert_eq!(stop(true, Some("nope")).0, 409);
        // plan, then confirm with its id: runs (demo data: says what it would run)
        let (code, v) = stop(false, None);
        assert_eq!(code, 200, "{v}");
        assert_eq!(v["dangerous"], true);
        let id = v["plan_id"].as_str().unwrap().to_string();
        assert!(v["plan"]["command"].as_str().unwrap().starts_with("nimitz stop"));
        // another act or target cannot use it
        let (code, _) = act(&sh, &json!({"target": "MAIN/ARGOS", "act": "sweep", "confirm": true, "plan_id": id}));
        assert_eq!(code, 409);
        // (that spent it: plan again)
        let id = stop(false, None).1["plan_id"].as_str().unwrap().to_string();
        let (code, v) = stop(true, Some(&id));
        assert_eq!(code, 200, "{v}");
        assert_eq!(v["demo"], true);
        // once only
        assert_eq!(stop(true, Some(&id)).0, 409);
    }

    #[test]
    fn a_plan_id_expires() {
        let sh = demo_shared();
        let id = act(&sh, &json!({"target": "MAIN/ARGOS", "act": "stop"})).1["plan_id"].as_str().unwrap().to_string();
        sh.plans.lock().unwrap().get_mut(&id).unwrap().at = Instant::now() - CONFIRM_TTL - Duration::from_secs(1);
        assert_eq!(act(&sh, &json!({"target": "MAIN/ARGOS", "act": "stop", "confirm": true, "plan_id": id})).0, 409);
    }

    #[test]
    fn bad_requests_and_unavailable_acts() {
        let sh = demo_shared();
        assert_eq!(act(&sh, &json!({"act": "stop"})).0, 400);
        assert_eq!(act(&sh, &json!({"target": "MAIN", "act": "dance"})).0, 400);
        // LAB runs elsewhere: up is not open here
        let (code, v) = act(&sh, &json!({"target": "fleet:LAB", "act": "up"}));
        assert_eq!(code, 409, "{v}");
        assert_eq!(message(&sh, &json!({"member": "MAIN/ARGOS", "text": ""})).0, 400);
        assert_eq!(message(&sh, &json!({"member": "MAIN/NOPE/X", "text": "hi"})).0, 404);
        let (code, v) = message(&sh, &json!({"member": "MAIN/ARGOS", "text": "carry on"}));
        assert_eq!(code, 200, "{v}");
        assert!(v["message"].as_str().unwrap().contains("nimitz signal MAIN/ARGOS"));
        let (code, v) = jump(&sh, &json!({"member": "MAIN/ARGOS"}));
        assert_eq!(code, 200, "{v}");
        assert!(v["message"].as_str().unwrap().contains("p2"));
    }

    #[test]
    fn the_discovery_file_is_ours_alone() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("admiralty-web.json");
        assert_eq!(write_discovery(&p, "http://127.0.0.1:1/?t=x", 1, "x"), Ok(true));
        let v: Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
        assert_eq!(v["port"], 1);
        assert_eq!(v["pid"], std::process::id());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600);
        }
        // another process's file is left alone on exit
        remove_discovery(&p, std::process::id() + 1);
        assert!(p.exists());
        remove_discovery(&p, std::process::id());
        assert!(!p.exists());
    }
}
