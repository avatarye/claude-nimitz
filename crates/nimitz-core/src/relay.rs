//! Signals between machines (docs/design/cross-machine-signal.md).
//!
//! `nimitz signal F/SQ/SHIP@label` on one machine posts an envelope to the
//! Admiralty server of machine `label` over the tailnet (`POST /api/relay`
//! on that machine's Tailscale address, port `PORT`). The receiver delivers
//! it into the member's inbox there, as a local `signal` does, only when
//! the whole chain holds:
//!
//! - (a) the sending machine's nimitz verified the sender as a member (its
//!   own labels), before anything was sent;
//! - (b) the receiver proves the sending machine by Tailscale's own peer
//!   identity (`tailscale whois` on the connection's address), never by a
//!   claim in the envelope, and maps it to a machine of the fleet by its
//!   `hostname`;
//! - (d) fleet.toml lets that member run on that machine (a ship: a `dirs`
//!   entry for it; a lead: the machine is the fleet's).
//!
//! Any link that fails refuses the envelope, logged on the receiver; nothing
//! is delivered as unverified. Trust model: anything that runs as the user
//! on a machine of the fleet's tailnet is trusted, as it is on one machine
//! today. No token is added: none could be held by nimitz alone against the
//! user's own processes, and Tailscale already keeps every other device out.
//!
//! An envelope the target cannot take now (asleep, offline, no Admiralty)
//! waits in the sender's `NIMITZ_STATE/relay/out/`, tried again by this
//! machine's Admiralty (`drain`) until it is delivered, refused or a day
//! old; the sending member is told the outcome in its inbox.

use crate::env::Env;
use crate::{Id, Role};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The relay's port on each machine's Tailscale address.
pub const PORT: u16 = 7692;
/// How long an envelope is tried before it fails.
pub const EXPIRE_S: f64 = 24.0 * 3600.0;
/// The largest envelope a receiver reads.
pub const MAX_BODY: usize = 64 * 1024;
const CONNECT: Duration = Duration::from_secs(5);
const IO: Duration = Duration::from_secs(15);

/// One signal on its way to another machine.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Envelope {
    /// unique: `<from machine>-<16 random bytes hex>`
    pub id: String,
    /// the sending machine's label
    pub from_machine: String,
    /// the sending member, as the sending machine verified it
    pub from: String,
    /// the target member, and its machine's label
    pub to: String,
    pub to_machine: String,
    pub text: String,
    pub sent_at: f64,
}

/// An envelope as the sender keeps it while it waits.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Queued {
    #[serde(flatten)]
    pub envelope: Envelope,
    /// queued, delivered, failed
    pub state: String,
    #[serde(default)]
    pub tries: u32,
    #[serde(default)]
    pub last_try: Option<f64>,
    #[serde(default)]
    pub note: Option<String>,
}

/// What one try to send an envelope came to.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// the receiver put it into the member's inbox
    Delivered(String),
    /// the receiver refused it: final
    Refused(String),
    /// nobody answered (asleep, offline, no Admiralty, no Tailscale here): try again
    Unreachable(String),
}

// ------------------------------------------------------------------ tailscale

/// The Tailscale CLI: `NIMITZ_TAILSCALE`, else `tailscale` on PATH, else
/// where the macOS app (the App Store build has no CLI on PATH) or the
/// Windows installer puts it.
pub fn tailscale_cli(vars: &HashMap<String, String>) -> Option<String> {
    if let Some(v) = vars.get("NIMITZ_TAILSCALE").filter(|v| !v.is_empty()) {
        return Some(v.clone());
    }
    if let Some(p) = crate::env::which("tailscale") {
        return Some(p);
    }
    let fixed = if cfg!(target_os = "macos") {
        "/Applications/Tailscale.app/Contents/MacOS/Tailscale"
    } else if cfg!(windows) {
        r"C:\Program Files\Tailscale\tailscale.exe"
    } else {
        ""
    };
    (!fixed.is_empty() && Path::new(fixed).is_file()).then(|| fixed.to_string())
}

fn ts(cli: &str, args: &[&str]) -> Result<String, String> {
    let out = std::process::Command::new(cli).args(args).stdin(std::process::Stdio::null()).output().map_err(|e| format!("{cli}: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(format!("tailscale {}: {}", args.join(" "), if err.is_empty() { format!("exit {}", out.status) } else { err }));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// This machine's Tailscale IPv4 address.
pub fn self_ip(cli: &str) -> Result<String, String> {
    ts(cli, &["ip", "-4"])?.lines().map(str::trim).find(|l| !l.is_empty()).map(str::to_string).ok_or_else(|| "tailscale ip -4: no address (is Tailscale up?)".into())
}

/// A node's machine name: the first label of its MagicDNS name (what
/// fleet.toml's `hostname` holds), lowercase.
fn node_name(dns: &str) -> String {
    dns.trim_end_matches('.').split('.').next().unwrap_or("").to_lowercase()
}

/// The tailnet address of the node named `hostname` (its MagicDNS name, or
/// its host name), and whether Tailscale sees it online.
pub fn peer_ip(cli: &str, hostname: &str) -> Result<(String, bool), String> {
    let v: Value = serde_json::from_str(&ts(cli, &["status", "--json"])?).map_err(|e| format!("tailscale status --json: {e}"))?;
    let want = hostname.to_lowercase();
    let nodes = v.get("Peer").and_then(Value::as_object).into_iter().flat_map(|m| m.values()).chain(v.get("Self"));
    for n in nodes {
        let dns = n.get("DNSName").and_then(Value::as_str).map(node_name).unwrap_or_default();
        let host = n.get("HostName").and_then(Value::as_str).unwrap_or("").to_lowercase();
        if dns == want || host == want {
            let ip = n.get("TailscaleIPs").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).find(|a| a.contains('.'));
            let online = n.get("Online").and_then(Value::as_bool).unwrap_or(true);
            return ip.map(|ip| (ip.to_string(), online)).ok_or_else(|| format!("tailnet node {hostname} has no IPv4 address"));
        }
    }
    Err(format!("no node named {hostname} in this machine's tailnet"))
}

/// Who is at `ip` on the tailnet, by Tailscale's own record: its machine name.
pub fn whois(cli: &str, ip: &str) -> Result<String, String> {
    let v: Value = serde_json::from_str(&ts(cli, &["whois", "--json", ip])?).map_err(|e| format!("tailscale whois: {e}"))?;
    let name = v.pointer("/Node/Name").and_then(Value::as_str).map(node_name).unwrap_or_default();
    if name.is_empty() {
        return Err(format!("tailscale whois {ip}: no node"));
    }
    Ok(name)
}

// ------------------------------------------------------------------ fleet

/// The fleet `id` belongs to, as this machine has it on disk.
fn fleet_of(env: &Env, id: &Id) -> Option<crate::FleetOnDisk> {
    crate::config::load_all(env).0.into_iter().find(|f| f.config.fleet == id.fleet())
}

/// The machines fleet.toml lets `id` run on: a ship's `dirs` labels, the
/// fleet's machines for a lead.
pub fn machines_of(f: &crate::FleetOnDisk, id: &Id) -> Vec<String> {
    match id.role() {
        Role::Ship => f
            .squadrons
            .iter()
            .filter(|(_, s)| Some(s.squadron.as_str()) == id.squadron())
            .flat_map(|(_, s)| s.ships.iter())
            .filter(|s| Some(s.name.as_str()) == id.0.rsplit('/').next())
            .flat_map(|s| s.dirs.keys().cloned())
            .filter(|l| f.config.machines.contains_key(l))
            .collect(),
        _ => f.config.machines.keys().cloned().collect(),
    }
}

/// The machine label of the fleet node named `host` (fleet.toml's `hostname`).
fn label_of_host(f: &crate::FleetOnDisk, host: &str) -> Option<String> {
    f.config.machines.iter().find(|(_, m)| m.hostname.eq_ignore_ascii_case(host)).map(|(l, _)| l.clone())
}

/// This machine's label in `id`'s fleet (fleet.toml's `[machines]`, by
/// this host's name): what an envelope names as its machine.
pub fn here(env: &Env, id: &Id) -> Option<String> {
    fleet_of(env, id)?.machine
}

/// Where a signal to `id` goes when it is not live here: `@label` when
/// given, else the one other machine fleet.toml lets it run on.
pub fn target_machine(env: &Env, id: &Id, explicit: Option<&str>) -> Result<String, String> {
    let f = fleet_of(env, id).ok_or_else(|| format!("{id}: no fleet {} on this machine", id.fleet()))?;
    let me = f.machine.clone().unwrap_or_default();
    let allowed = machines_of(&f, id);
    if let Some(l) = explicit {
        if !f.config.machines.contains_key(l) {
            return Err(format!("{l} is not a machine of fleet {} (fleet.toml [machines])", id.fleet()));
        }
        if !allowed.iter().any(|a| a == l) {
            return Err(format!("fleet.toml does not let {id} run on {l}"));
        }
        return Ok(l.to_string());
    }
    let others: Vec<&String> = allowed.iter().filter(|l| **l != me).collect();
    match others.as_slice() {
        [one] => Ok(one.to_string()),
        [] => Err(format!("{id} runs on no other machine (fleet.toml)")),
        many => Err(format!("{id} may run on {}: name one, {id}@<label>", many.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", "))),
    }
}

// ------------------------------------------------------------------ local delivery

/// Post `body` into the inbox of member `id`'s live session on this machine.
pub fn deliver_local(env: &Env, id: &Id, body: &str) -> Result<String, String> {
    let snap = crate::snapshot::snapshot(env, &mut crate::snapshot::Cache::default());
    let m = snap.fleets.iter().flat_map(|f| f.members()).find(|m| &m.id == id).ok_or_else(|| format!("{id} is not a member on this machine"))?;
    let s = m.session.as_ref().filter(|s| s.pid.is_some() && s.copy.is_none()).ok_or_else(|| format!("{id} is not live on this machine; a signal never wakes it"))?;
    crate::provider::delivery_gate(env, id, Some(s)).map_err(|i| i.message)?;
    let version = crate::inbox::receiver_version(env, s.pid, s.short_id.as_deref());
    if !crate::inbox::format_ok(version.as_deref()) {
        return Err(format!("{id} runs Claude Code {}, older than {} where nimitz verified the inbox line", version.as_deref().unwrap_or("(version unknown)"), crate::inbox::FORMAT_SINCE));
    }
    let pid = s.pid.unwrap_or_default();
    let socks = crate::inbox::candidates(env, &s.session_id, pid);
    crate::inbox::send(env, &socks, pid, body).map(|sock| format!("posted to {id}'s inbox {}", sock.display()))
}

// ------------------------------------------------------------------ receive

fn in_dir(env: &Env) -> PathBuf {
    env.state.join("relay").join("in")
}

fn log_in(env: &Env, line: &str) {
    let p = env.state.join("relay").join("in.log");
    let _ = std::fs::create_dir_all(p.parent().unwrap_or(Path::new(".")));
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
        let _ = writeln!(f, "{:.0} {line}", crate::evidence::now());
    }
}

fn safe_name(id: &str) -> bool {
    !id.is_empty() && id.len() <= 128 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// An envelope that came in from `remote_ip`: checked link by link, then
/// put into the member's inbox. The answer: an HTTP status and its JSON.
/// The same envelope twice (a sender that lost the answer) gets the first
/// answer again and is never delivered twice.
pub fn receive(env: &Env, vars: &HashMap<String, String>, remote_ip: &str, body: &[u8]) -> (u16, Value) {
    let refuse = |code: u16, why: String| {
        log_in(env, &format!("refused from {remote_ip}: {why}"));
        (code, json!({"ok": false, "error": why}))
    };
    let e: Envelope = match serde_json::from_slice(body) {
        Ok(e) => e,
        Err(err) => return refuse(400, format!("not an envelope: {err}")),
    };
    if !safe_name(&e.id) {
        return refuse(400, "a bad envelope id".into());
    }
    let seen = in_dir(env).join(format!("{}.json", e.id));
    if let Some(v) = std::fs::read(&seen).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) {
        let code = v.get("code").and_then(Value::as_u64).unwrap_or(200) as u16;
        return (code, v.get("answer").cloned().unwrap_or(Value::Null));
    }
    let (code, answer) = check_and_deliver(env, vars, remote_ip, &e);
    if code == 200 {
        log_in(env, &format!("delivered {} from {}@{} to {}", e.id, e.from, e.from_machine, e.to));
    } else {
        log_in(env, &format!("refused {} from {remote_ip} ({}@{} to {}): {}", e.id, e.from, e.from_machine, e.to, answer["error"].as_str().unwrap_or("")));
    }
    // a final answer is kept: a delivered or refused envelope is never tried again
    if code == 200 || code == 403 || code == 400 {
        let _ = crate::admiralty_web::write_private(&seen, &json!({"code": code, "answer": answer, "at": crate::evidence::now()}).to_string());
    }
    (code, answer)
}

fn check_and_deliver(env: &Env, vars: &HashMap<String, String>, remote_ip: &str, e: &Envelope) -> (u16, Value) {
    let no = |code: u16, why: String| (code, json!({"ok": false, "error": why}));
    let (from, to) = (Id(e.from.clone()), Id(e.to.clone()));
    if !from.well_formed() || !to.well_formed() {
        return no(400, "a bad member id".into());
    }
    let Some(me) = here(env, &to) else { return no(404, format!("{to}: this machine is in no fleet {} here (fleet.toml [machines])", to.fleet())) };
    if e.to_machine != me {
        return no(403, format!("for {}, and this is {me}", e.to_machine));
    }
    // (b) the sending machine, by Tailscale's own record of the connection
    let Some(cli) = tailscale_cli(vars) else { return no(503, "no Tailscale CLI on the receiver".into()) };
    let host = match whois(&cli, remote_ip) {
        Ok(h) => h,
        Err(err) => return no(403, format!("the sender's tailnet node cannot be proved: {err}")),
    };
    let Some(f) = fleet_of(env, &from) else { return no(403, format!("no fleet {} on {me}", from.fleet())) };
    let Some(label) = label_of_host(&f, &host) else { return no(403, format!("tailnet node {host} is no machine of fleet {} (fleet.toml hostname)", from.fleet())) };
    if label != e.from_machine {
        return no(403, format!("the envelope says it comes from {}, but the connection is from {label} (tailnet node {host})", e.from_machine));
    }
    // (d) fleet.toml lets the sender run on that machine
    if !machines_of(&f, &from).contains(&label) {
        return no(403, format!("fleet.toml does not let {from} run on {label}"));
    }
    let quoted = crate::peers::neutralize(&e.text);
    // (the chain proved the sender: a lead is a verified lead)
    let standing = crate::peers::standing(Some(&from));
    let body = format!(
        "[nimitz signal] A message for {to}, relayed by nimitz from {from} on machine {label} (checked: {from} verified on {label}, the connection proved to be tailnet node {host}, fleet.toml lets {from} run there). {standing} To answer, nimitz signal {from}@{label} <text>. The message: {quoted}"
    );
    match deliver_local(env, &to, &body) {
        Ok(note) => (200, json!({"ok": true, "message": format!("{note} on {me}")})),
        Err(err) => no(404, err),
    }
}

// ------------------------------------------------------------------ send

fn out_dir(env: &Env) -> PathBuf {
    env.state.join("relay").join("out")
}

pub fn new_envelope(from_machine: &str, from: &Id, to: &Id, to_machine: &str, text: &str) -> Result<Envelope, String> {
    let mut b = [0u8; 16];
    crate::os::random(&mut b).map_err(|e| format!("random: {e}"))?;
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    Ok(Envelope { id: format!("{from_machine}-{hex}"), from_machine: from_machine.into(), from: from.0.clone(), to: to.0.clone(), to_machine: to_machine.into(), text: text.into(), sent_at: crate::evidence::now() })
}

/// The relay's port: `NIMITZ_RELAY_PORT` (tests), else `PORT`.
pub fn port(vars: &HashMap<String, String>) -> u16 {
    vars.get("NIMITZ_RELAY_PORT").and_then(|p| p.parse().ok()).unwrap_or(PORT)
}

/// One try: find the target machine on the tailnet and post the envelope.
pub fn attempt(env: &Env, vars: &HashMap<String, String>, e: &Envelope) -> Outcome {
    let addr = match vars.get("NIMITZ_RELAY_ADDR").filter(|a| !a.is_empty()) {
        // tests: one address for every machine
        Some(a) => a.clone(),
        None => {
            let Some(cli) = tailscale_cli(vars) else { return Outcome::Unreachable("no Tailscale CLI on this machine".into()) };
            let Some(f) = fleet_of(env, &Id(e.to.clone())) else { return Outcome::Refused(format!("no fleet for {}", e.to)) };
            let Some(m) = f.config.machines.get(&e.to_machine) else { return Outcome::Refused(format!("{} is not a machine of the fleet", e.to_machine)) };
            match peer_ip(&cli, &m.hostname) {
                Ok((_, false)) => return Outcome::Unreachable(format!("{} ({}) is offline on the tailnet", e.to_machine, m.hostname)),
                Ok((ip, true)) => format!("{ip}:{}", port(vars)),
                Err(err) => return Outcome::Unreachable(err),
            }
        }
    };
    let body = serde_json::to_string(e).unwrap_or_default();
    match post(&addr, &body) {
        Ok((code, v)) if (200..300).contains(&code) => Outcome::Delivered(v.get("message").and_then(Value::as_str).unwrap_or("delivered").to_string()),
        Ok((code, v)) if (400..500).contains(&code) && code != 408 && code != 429 => Outcome::Refused(v.get("error").and_then(Value::as_str).map(str::to_string).unwrap_or(format!("HTTP {code}"))),
        Ok((code, v)) => Outcome::Unreachable(v.get("error").and_then(Value::as_str).map(str::to_string).unwrap_or(format!("HTTP {code}"))),
        Err(err) => Outcome::Unreachable(format!("{} at {addr}: {err}", e.to_machine)),
    }
}

/// `POST /api/relay` to `addr` (ip:port): its status and JSON.
fn post(addr: &str, body: &str) -> Result<(u16, Value), String> {
    use std::net::ToSocketAddrs;
    let sa = addr.to_socket_addrs().map_err(|e| e.to_string())?.next().ok_or("no address")?;
    let mut s = std::net::TcpStream::connect_timeout(&sa, CONNECT).map_err(|e| e.to_string())?;
    s.set_read_timeout(Some(IO)).map_err(|e| e.to_string())?;
    s.set_write_timeout(Some(IO)).map_err(|e| e.to_string())?;
    let req = format!("POST /api/relay HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
    s.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
    let mut buf = vec![];
    s.take(1 << 20).read_to_end(&mut buf).map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&buf);
    let code: u16 = text.split_whitespace().nth(1).and_then(|c| c.parse().ok()).ok_or("no HTTP status in the answer")?;
    let (head, rest) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let rest = if head.to_lowercase().contains("transfer-encoding: chunked") { dechunk(rest) } else { rest.to_string() };
    Ok((code, serde_json::from_str(rest.trim()).unwrap_or(Value::Null)))
}

fn dechunk(s: &str) -> String {
    let (mut out, mut rest) = (String::new(), s);
    while let Some((size, after)) = rest.split_once("\r\n") {
        let n = usize::from_str_radix(size.trim(), 16).unwrap_or(0);
        if n == 0 || after.len() < n {
            break;
        }
        out.push_str(&after[..n]);
        rest = after[n..].trim_start_matches("\r\n");
    }
    out
}

/// Keep an envelope to try again.
pub fn queue(env: &Env, e: &Envelope, why: &str) -> Result<PathBuf, String> {
    let q = Queued { envelope: e.clone(), state: "queued".into(), tries: 1, last_try: Some(crate::evidence::now()), note: Some(why.into()) };
    write_queued(env, &q)
}

fn write_queued(env: &Env, q: &Queued) -> Result<PathBuf, String> {
    let p = out_dir(env).join(format!("{}.json", q.envelope.id));
    crate::admiralty_web::write_private(&p, &serde_json::to_string_pretty(q).unwrap_or_default())?;
    Ok(p)
}

/// Every envelope this machine still holds (queued, or ended and not yet cleared).
pub fn outbox(env: &Env) -> Vec<Queued> {
    let mut v: Vec<Queued> = std::fs::read_dir(out_dir(env))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| serde_json::from_slice(&std::fs::read(e.path()).ok()?).ok())
        .collect();
    v.sort_by(|a, b| a.envelope.sent_at.total_cmp(&b.envelope.sent_at));
    v
}

/// Try every queued envelope again (this machine's Admiralty, every 30 s).
/// One that ends (delivered, refused, a day old) is removed, and its sender
/// told in its inbox. Returns how many ended.
pub fn drain(env: &Env, vars: &HashMap<String, String>) -> usize {
    let mut ended = 0;
    for mut q in outbox(env).into_iter().filter(|q| q.state == "queued") {
        let e = q.envelope.clone();
        let outcome = attempt(env, vars, &e);
        q.tries += 1;
        q.last_try = Some(crate::evidence::now());
        let end = match &outcome {
            Outcome::Delivered(m) => Some(format!("was delivered ({m})")),
            Outcome::Refused(why) => Some(format!("was refused by {}: {why}; nothing was delivered", e.to_machine)),
            Outcome::Unreachable(why) if crate::evidence::now() - e.sent_at > EXPIRE_S => Some(format!("could not be delivered in a day ({why}); it is dropped")),
            Outcome::Unreachable(why) => {
                q.note = Some(why.clone());
                let _ = write_queued(env, &q);
                None
            }
        };
        if let Some(how) = end {
            ended += 1;
            let _ = std::fs::remove_file(out_dir(env).join(format!("{}.json", e.id)));
            let body = format!("[nimitz] Your signal to {}@{}, queued at {:.0}, {how}.", e.to, e.to_machine, e.sent_at);
            let _ = deliver_local(env, &Id(e.from.clone()), &body);
        }
    }
    ended
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_node_name_is_its_magicdns_names_first_label() {
        assert_eq!(node_name("west-mac.tailnet-x.ts.net."), "west-mac");
        assert_eq!(node_name("East-Box-Server"), "east-box-server");
    }

    #[test]
    fn a_chunked_answer_is_read_whole() {
        assert_eq!(dechunk("7\r\n{\"a\":1}\r\n0\r\n\r\n"), "{\"a\":1}");
    }

    #[test]
    fn envelope_ids_are_file_safe() {
        let e = new_envelope("west-mac", &Id("F/SQ/A".into()), &Id("F/SQ/B".into()), "far-rack", "hi").unwrap();
        assert!(safe_name(&e.id) && e.id.starts_with("west-mac-"), "{}", e.id);
        assert!(!safe_name("../x") && !safe_name(""));
    }
}
