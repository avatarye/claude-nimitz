//! The last-known active set: `NIMITZ_STATE/active.json` (restore-scenarios.md
//! section 3). Which members were live at the last write, their status word,
//! whether a pane showed them and where (workspace, tab, pane: ids for the
//! fast path while the Herdr server lives, labels for after a restart, when
//! ids may change). A restore after a reboot brings that set back.
//!
//! Written on `status`, `layout`, `open`, `restore` (the whole set from the
//! snapshot and the mux) and by the hook's SessionStart (a member is live
//! now) and SessionEnd (it is not). One writer under `registry.lock`; a temp
//! file and a rename; no write when nothing but the clock changed.
use crate::env::Env;
use crate::types::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

pub const VERSION: u32 = 1;

/// Where a pane showed the member: ids (a fast path while the server lives)
/// and labels (what survives a Herdr restart).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub workspace_id: String,
    pub workspace: String,
    pub tab_id: String,
    pub tab: String,
    pub pane_id: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ActiveMember {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    pub session: String,
    /// the last status word: busy | idle | needs-you | unknown
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waiting_for: Option<String>,
    pub attached: bool,
    #[serde(default)]
    pub place: Option<Place>,
}

/// The Herdr server the set was recorded against (R-29): what the server
/// puts in a pane's env (`HERDR_SESSION`, `HERDR_SOCKET_PATH`), since the
/// only Herdr commands nimitz runs are the shape readers.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HerdrIdentity {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub socket: Option<String>,
}

impl HerdrIdentity {
    /// Another server than `rec` (R-29): a session name or a socket that both
    /// know and that differ. One side's unknown field never counts.
    pub fn other_than(&self, rec: &HerdrIdentity) -> bool {
        let differ = |a: &Option<String>, b: &Option<String>| a.is_some() && b.is_some() && a != b;
        let socket_differs = match (&self.socket, &rec.socket) {
            (Some(a), Some(b)) => !same_socket(a, b),
            _ => false,
        };
        differ(&self.session, &rec.session) || socket_differs
    }

    /// How a message names `rec` (the recorded server) and `self` (the
    /// caller's), by what tells them apart: the session names when those
    /// differ, else the sockets (one session name on two servers).
    pub fn told_apart(&self, rec: &HerdrIdentity) -> (String, String) {
        let label = |h: &HerdrIdentity, by_session: bool| match (&h.session, &h.socket) {
            (Some(s), _) if by_session => format!("session {s}"),
            (_, Some(k)) => format!("the server at {k}"),
            (Some(s), None) => format!("session {s}"),
            (None, None) => "another server".to_string(),
        };
        let by_session = self.session.is_some() && rec.session.is_some() && self.session != rec.session;
        (label(rec, by_session), label(self, by_session))
    }

    /// The servers of `servers` this identity may name: its socket (as the
    /// same file, whatever the spelling), its session name, and for a record
    /// with a socket and no session name (a pane of the default server has
    /// no `HERDR_SESSION`) the default server. Empty: not listed (a deleted
    /// session), or the identity names nothing.
    pub fn servers_in<'a>(&self, servers: &'a [Server]) -> Vec<&'a Server> {
        servers
            .iter()
            .filter(|s| {
                let by_socket = matches!((&self.socket, &s.socket), (Some(a), Some(b)) if same_socket(a, b));
                let by_name = self.session.as_ref() == Some(&s.name);
                let default = self.session.is_none() && self.socket.is_some() && s.default;
                by_socket || by_name || default
            })
            .collect()
    }

    /// How a message names it: its session, else its socket.
    pub fn label(&self) -> String {
        match (&self.session, &self.socket) {
            (Some(s), _) => format!("session {s}"),
            (None, Some(k)) => format!("the server at {k}"),
            (None, None) => "an unnamed server".to_string(),
        }
    }
}

/// A Herdr server as `herdr session list --json` reports it (Herdr 0.9).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Server {
    pub name: String,
    /// the default server (no `--session`)
    pub default: bool,
    pub running: bool,
    pub socket: Option<String>,
}

impl Server {
    /// The identity nimitz records for it: a named session by its name and
    /// socket, the default server by its socket alone (as its panes' env).
    pub fn identity(&self) -> HerdrIdentity {
        HerdrIdentity { session: (!self.default).then(|| self.name.clone()), socket: self.socket.clone() }
    }
}

/// Is the recorded server known to be down: listed and not running, or not
/// listed at all (its session was deleted)? A record that names nothing is
/// never down: nothing tells it apart.
pub fn down(rec: &HerdrIdentity, servers: &[Server]) -> bool {
    if rec.session.is_none() && rec.socket.is_none() {
        return false;
    }
    // (down only when nothing it may name runs: a doubt keeps the guard)
    !rec.servers_in(servers).iter().any(|s| s.running)
}

/// Two socket paths that name one file: equal as written, or once both
/// resolve (a symlinked runtime dir, `..` in one of them). A path that does
/// not resolve (its server is gone) compares as written.
pub fn same_socket(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

/// The server a command falls back to when the recorded one is down: the
/// running default server, else the one running server; None when none or
/// several named ones run (nimitz cannot pick for the user).
pub fn fallback(servers: &[Server]) -> Option<&Server> {
    let running: Vec<&Server> = servers.iter().filter(|s| s.running).collect();
    running.iter().find(|s| s.default).copied().or_else(|| (running.len() == 1).then(|| running[0]))
}

/// Does the caller's command take its Herdr server from the record (a
/// member's command without an explicit choice, or the user's outside
/// Herdr)? Then a record whose server is down needs a fallback.
pub fn takes_record(vars: &HashMap<String, String>, user: bool) -> bool {
    let explicit = vars.get("NIMITZ_MUX").is_some_and(|m| !m.is_empty() && m != "auto") || vars.get("NIMITZ_HERDR_SESSION").is_some_and(|v| !v.is_empty());
    !explicit && (!user || from_record(vars))
}

/// `vars` (as `member_mux_vars` / `user_mux_vars` made them) pointed at
/// `server` instead of the recorded one; with none, no multiplexer.
pub fn mux_vars_for(vars: &HashMap<String, String>, server: Option<&Server>) -> HashMap<String, String> {
    let mut v = vars.clone();
    for k in ["NIMITZ_HERDR_SESSION", "NIMITZ_HERDR_SOCKET", "HERDR_SOCKET_PATH"] {
        v.remove(k);
    }
    match server {
        Some(s) => {
            v.insert("NIMITZ_MUX".into(), "herdr".into());
            if !s.default {
                v.insert("NIMITZ_HERDR_SESSION".into(), s.name.clone());
            }
            if let Some(k) = &s.socket {
                v.insert("NIMITZ_HERDR_SOCKET".into(), k.clone());
            }
        }
        None => {
            v.insert("NIMITZ_MUX".into(), "none".into());
        }
    }
    v
}

/// The recorded Herdr server, when `now` (the caller's: `herdr_identity`) is
/// another one: the fleet's tabs live there, not in the panes this caller
/// sees (R-29, issue #6).
pub fn elsewhere<'a>(set: Option<&'a ActiveSet>, now: Option<&HerdrIdentity>) -> Option<&'a HerdrIdentity> {
    let rec = set?.herdr.as_ref()?;
    now?.other_than(rec).then_some(rec)
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ActiveSet {
    pub version: u32,
    /// when it was written (epoch seconds)
    pub at: f64,
    #[serde(default)]
    pub machine: Option<String>,
    #[serde(default)]
    pub herdr: Option<HerdrIdentity>,
    /// the members live at the last write, by id
    #[serde(default)]
    pub members: BTreeMap<String, ActiveMember>,
    /// members the hook's SessionEnd took out of the set, as they were, with
    /// the end's time: after a reboot, the ones the machine's shutdown ended
    /// count as active again (`member`). An older nimitz ignores the field.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub ended: BTreeMap<String, Ended>,
}

/// A member the hook's SessionEnd took out of the set: its entry, and when.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Ended {
    pub at: f64,
    pub member: ActiveMember,
}

/// The ends of one shutdown: within this many seconds of the last SessionEnd
/// before the boot (a clean shutdown ends every live worker in the same
/// second, measured 2026-10-31 on Linux). A stop by hand earlier than that is
/// a stop.
pub const SHUTDOWN_WINDOW_S: f64 = 600.0;

/// An ended entry older than this goes at the next full write.
pub const ENDED_KEEP_S: f64 = 7.0 * 86400.0;

impl ActiveSet {
    /// The same set, the clock aside.
    fn same_as(&self, other: &ActiveSet) -> bool {
        self.version == other.version && self.machine == other.machine && self.herdr == other.herdr && self.members == other.members && self.ended == other.ended
    }

    /// Ended by the machine's shutdown before `boot`: the end came before the
    /// boot and within `SHUTDOWN_WINDOW_S` of the last end before it.
    fn ended_by_shutdown(&self, id: &str, boot: Option<f64>) -> Option<&ActiveMember> {
        let boot = boot?;
        let e = self.ended.get(id).filter(|e| e.at < boot)?;
        let last = self.ended.values().map(|e| e.at).filter(|t| *t < boot).fold(f64::MIN, f64::max);
        (e.at >= last - SHUTDOWN_WINDOW_S).then_some(&e.member)
    }

    /// The member as the set had it at the last look: live then, or taken out
    /// by a SessionEnd of the shutdown before this boot (`boot`: `Env.boot_s`),
    /// which a reboot's clean shutdown fires on every worker.
    pub fn member(&self, id: &str, boot: Option<f64>) -> Option<&ActiveMember> {
        self.members.get(id).or_else(|| self.ended_by_shutdown(id, boot))
    }

    /// The ids `member` answers for.
    pub fn ids(&self, boot: Option<f64>) -> Vec<String> {
        let mut v: Vec<String> = self.members.keys().cloned().collect();
        v.extend(self.ended.keys().filter(|id| !self.members.contains_key(*id) && self.ended_by_shutdown(id, boot).is_some()).cloned());
        v
    }
}

pub fn path(env: &Env) -> PathBuf {
    env.state.join("active.json")
}

/// The recorded set, if there is one that parses.
/// The multiplexer settings a member's own command (or a hook's delivery)
/// may use (plan-v4 section 13; acc-D F6). A member runs in whatever env its
/// job inherited (a daemon-restarted worker has the daemon's, the user's live
/// `HERDR_*` included), so that env alone never names a Herdr server: an
/// explicit `NIMITZ_MUX` or `NIMITZ_HERDR_SESSION` is taken as given; else the
/// server the user's own nimitz command recorded here, by its session name;
/// else the recorded default server's socket (`NIMITZ_HERDR_SOCKET`, set as
/// `HERDR_SOCKET_PATH` on every call); else no multiplexer.
pub fn member_mux_vars(env: &Env, vars: &HashMap<String, String>) -> HashMap<String, String> {
    let set = |k: &str| vars.get(k).is_some_and(|v| !v.is_empty());
    let explicit = vars.get("NIMITZ_MUX").is_some_and(|m| !m.is_empty() && m != "auto") || set("NIMITZ_HERDR_SESSION");
    let mut v = vars.clone();
    if explicit {
        return v;
    }
    // the inherited socket never counts; the recorded one names the server
    v.remove("HERDR_SOCKET_PATH");
    match load(env).and_then(|a| a.herdr) {
        Some(HerdrIdentity { session: Some(s), socket }) => {
            v.insert("NIMITZ_MUX".into(), "herdr".into());
            v.insert("NIMITZ_HERDR_SESSION".into(), s);
            // the child herdr inherits the process env (the inherited
            // HERDR_SOCKET_PATH included): name the recorded socket too, so
            // the two never disagree
            if let Some(sock) = socket {
                v.insert("NIMITZ_HERDR_SOCKET".into(), sock);
            }
        }
        // the default server (no session name): its recorded socket
        Some(HerdrIdentity { session: None, socket: Some(sock) }) => {
            v.insert("NIMITZ_MUX".into(), "herdr".into());
            v.insert("NIMITZ_HERDR_SOCKET".into(), sock);
        }
        _ => {
            v.insert("NIMITZ_MUX".into(), "none".into());
        }
    }
    v
}

/// Does the user's command take its Herdr server from the record? Not inside
/// Herdr (`HERDR_ENV=1`), not with an explicit `NIMITZ_MUX` or
/// `NIMITZ_HERDR_SESSION`: anywhere else (a terminal, a launcher).
fn from_record(vars: &HashMap<String, String>) -> bool {
    let in_herdr = vars.get("HERDR_ENV").map(String::as_str) == Some("1");
    let explicit = vars.get("NIMITZ_MUX").is_some_and(|m| !m.is_empty() && m != "auto") || vars.get("NIMITZ_HERDR_SESSION").is_some_and(|v| !v.is_empty());
    !in_herdr && !explicit
}

/// The multiplexer settings the user's own command (nimitz, Admiralty) uses:
/// inside Herdr, or with an explicit choice, its env as it is; anywhere else
/// the Herdr server the user's own commands recorded here, as a member's
/// command does (`member_mux_vars`); with none recorded, no multiplexer.
/// Without this an Admiralty started outside a Herdr pane saw no pane at all
/// while a member's `nimitz status` saw every one.
pub fn user_mux_vars(env: &Env, vars: &HashMap<String, String>) -> HashMap<String, String> {
    if from_record(vars) {
        member_mux_vars(env, vars)
    } else {
        vars.clone()
    }
}

/// The fix for a Herdr nimitz could not read when the server came from the
/// record: which server it tried and how to start it. `None` when the env
/// named the server itself, or nothing is recorded.
pub fn recorded_server_fix(env: &Env, vars: &HashMap<String, String>) -> Option<String> {
    if !from_record(vars) {
        return None;
    }
    let h = load(env).and_then(|a| a.herdr)?;
    let (which, start) = match (&h.session, &h.socket) {
        (Some(s), _) => (format!("session {s}"), format!("start it (herdr --session {s})")),
        (None, Some(sock)) => (format!("socket {sock}"), "start Herdr".to_string()),
        (None, None) => ("the default server".to_string(), "start Herdr".to_string()),
    };
    Some(format!("the Herdr server recorded in active.json ({which}) is not reachable from here: {start}, or run nimitz inside Herdr"))
}

pub fn load(env: &Env) -> Option<ActiveSet> {
    let v = crate::evidence::first_json(&std::fs::read(path(env)).ok()?)?;
    // a set a newer nimitz wrote is not read (`formats::issues` says so)
    crate::formats::guard_json("active", &path(env), &v, "version").ok()?;
    serde_json::from_value(v).ok()
}

/// The Herdr identity of this process's env, when it runs inside Herdr.
/// None is "unknown": the set keeps what was recorded before.
pub fn herdr_identity(vars: &HashMap<String, String>) -> Option<HerdrIdentity> {
    let get = |k: &str| vars.get(k).filter(|v| !v.is_empty()).cloned();
    // a named session (`NIMITZ_HERDR_SESSION`, passed as `--session`) is the
    // identity whatever the pane env says; else the pane env, inside Herdr
    if let Some(s) = get("NIMITZ_HERDR_SESSION") {
        return Some(HerdrIdentity { session: Some(s), socket: None });
    }
    // a member's env is its launch env, or the daemon's after a respawn:
    // the user's live `HERDR_*`, whatever world its `NIMITZ_HOME` names
    // (acc-D F6). Only the user's own command records a pane env.
    if !matches!(crate::sessions::caller_from_env(vars), Caller::User) {
        return None;
    }
    if vars.get("HERDR_ENV").map(String::as_str) != Some("1") {
        return None;
    }
    Some(HerdrIdentity { session: get("HERDR_SESSION"), socket: get("HERDR_SOCKET_PATH") })
}

/// A pane that shows a session, with where it is (from the mux's shape).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    pub session_id: String,
    pub place: Place,
}

/// What the mux shows now: the panes with a session, and the ids of the
/// panes that show none (a recorded place whose pane is still there and
/// shows nothing else is kept: Herdr's agent detection lags an attach).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    pub shown: Vec<Shown>,
    pub empty_panes: Vec<String>,
}

fn status_word(s: Status) -> &'static str {
    match s {
        Status::Busy => "busy",
        Status::Idle => "idle",
        Status::NeedsYou => "needs-you",
        _ => "unknown",
    }
}

/// The set as the snapshot and the mux see it now: every live member, with
/// the pane that shows its conversation (any id of its job) when one does.
/// With no mux (`shown` None: a `status` over ssh), the places recorded
/// before (`prev`) stay for a member still on the same job. The recorded
/// Herdr identity stays whenever this call has none (`herdr` None: outside
/// Herdr, or a member's command): a look from outside Herdr forgets no tab.
pub fn from_snapshot(snap: &Snapshot, seen: Option<&Seen>, herdr: Option<HerdrIdentity>, prev: Option<&ActiveSet>) -> ActiveSet {
    from_snapshot_booted(snap, seen, herdr, prev, None)
}

/// `from_snapshot`, knowing when the machine booted (`Env.boot_s`): a member
/// taken out by a SessionEnd of the shutdown before the boot is taken down,
/// as one a power cut took down is (`ActiveSet::member`). The ended entries
/// are carried over but for the members live or back in the set now, the
/// ones that will never count again (before the boot, not the shutdown's)
/// and the ones older than `ENDED_KEEP_S`.
pub fn from_snapshot_booted(snap: &Snapshot, seen: Option<&Seen>, herdr: Option<HerdrIdentity>, prev: Option<&ActiveSet>, boot: Option<f64>) -> ActiveSet {
    let mut members = BTreeMap::new();
    let all = snap.fleets.iter().flat_map(|f| f.members());
    for m in all {
        let Some(s) = m.session.as_ref() else { continue };
        if s.pid.is_none() {
            // a member the machine or a crash took down (parked, no retire line
            // and no SessionEnd) was live at the loss: it stays in the set, as
            // recorded, until a restore or a stop settles it (R-08). One the
            // daemon retired, or that was stopped, goes.
            let taken_down = m.status == Status::Parked && !m.reasons.iter().any(|r| r.contains("the daemon retired it"));
            if let Some(p) = prev.and_then(|p| p.member(&m.id.0, boot)).filter(|p| taken_down && s.short_id.is_some() && p.job == s.short_id) {
                members.insert(m.id.0.clone(), p.clone());
            }
            continue;
        }
        let ids: Vec<&str> = std::iter::once(s.session_id.as_str()).chain(s.birth_id.as_deref()).collect();
        let before = prev.and_then(|p| p.members.get(&m.id.0)).filter(|p| s.short_id.is_some() && p.job == s.short_id);
        let (attached, place) = match seen {
            Some(seen) => {
                let place = seen
                    .shown
                    .iter()
                    .find(|p| ids.contains(&p.session_id.as_str()))
                    .map(|p| p.place.clone())
                    .or_else(|| before.and_then(|p| p.place.clone()).filter(|pl| seen.empty_panes.contains(&pl.pane_id)));
                (place.is_some(), place)
            }
            None => match before {
                Some(p) => (p.attached, p.place.clone()),
                None => (false, None),
            },
        };
        members.insert(m.id.0.clone(), ActiveMember { job: s.short_id.clone(), session: s.session_id.clone(), status: status_word(m.status).into(), waiting_for: s.waiting_for.clone(), attached, place });
    }
    // an identity that names no server (`HERDR_ENV` alone) never replaces a
    // recorded one: an empty record would disarm the R-29 guard for good
    let rec = prev.and_then(|p| p.herdr.clone());
    let herdr = match herdr {
        Some(h) if h.session.is_none() && h.socket.is_none() && rec.is_some() => rec,
        h => h.or(rec),
    };
    let now = crate::evidence::now();
    let ended = prev
        .map(|p| {
            p.ended
                .iter()
                .filter(|(id, e)| !members.contains_key(*id) && e.at >= now - ENDED_KEEP_S && !boot.is_some_and(|b| e.at < b && p.ended_by_shutdown(id, boot).is_none()))
                .map(|(id, e)| (id.clone(), e.clone()))
                .collect()
        })
        .unwrap_or_default();
    ActiveSet { version: VERSION, at: now, machine: snap.machine.clone(), herdr, members, ended }
}

/// Write `set` under the registry lock (temp file, rename). Ok(false) when
/// the file already says the same (only the clock would move).
pub fn write(env: &Env, mut set: ActiveSet) -> std::io::Result<bool> {
    crate::registry::with_lock(env, None, || write_locked(env, &mut set))?
}

fn write_locked(env: &Env, set: &mut ActiveSet) -> std::io::Result<bool> {
    // never written over a set a newer nimitz wrote (`version` above `VERSION`)
    if let Some(t) = std::fs::read(path(env)).ok().and_then(|b| crate::formats::guard_json_bytes("active", &path(env), &b, "version").err()) {
        return Err(std::io::Error::other(t.to_string()));
    }
    if let Some(old) = load(env) {
        if old.same_as(set) {
            return Ok(false);
        }
    }
    set.version = VERSION;
    set.at = crate::evidence::now();
    let text = serde_json::to_string_pretty(set).map_err(std::io::Error::other)?;
    crate::config::atomic_write(&path(env), &text)?;
    Ok(true)
}

/// How long a hook waits for the lock: a hook never hangs a session; a lost
/// note is made good by the next `status`.
const HOOK_BUDGET: std::time::Duration = std::time::Duration::from_secs(1);

/// The hook's SessionStart of a member: it is live now. A member already in
/// the set keeps its place and `attached` when the job is the same (an
/// attach client follows the job across `/clear`); otherwise it starts
/// unattached, status `idle`, until the next full write.
pub fn note_start(env: &Env, id: &Id, job: Option<&str>, session_id: &str) -> std::io::Result<bool> {
    crate::registry::with_lock(env, Some(HOOK_BUDGET), || {
        let mut set = load(env).unwrap_or_default();
        let prev = set.members.remove(&id.0);
        set.ended.remove(&id.0);
        let same_job = prev.as_ref().map(|p| job.is_some() && p.job.as_deref() == job).unwrap_or(false);
        let keep = prev.filter(|_| same_job);
        set.members.insert(
            id.0.clone(),
            ActiveMember {
                job: job.map(String::from),
                session: session_id.to_string(),
                status: "idle".into(),
                waiting_for: None,
                attached: keep.as_ref().map(|p| p.attached).unwrap_or(false),
                place: keep.and_then(|p| p.place),
            },
        );
        if set.machine.is_none() {
            set.machine = crate::registry::machine_label(env);
        }
        write_locked(env, &mut set)
    })?
}

/// The hook's SessionEnd of a member: it is not live any more (a `claude
/// stop`, `/stop`, an exit, a clean shutdown; the daemon's retire fires none,
/// and `status` catches that). Only the entry for that session (or job)
/// goes, into `ended` with the time.
pub fn note_end(env: &Env, id: &Id, session_id: &str, job: Option<&str>) -> std::io::Result<bool> {
    crate::registry::with_lock(env, Some(HOOK_BUDGET), || {
        let Some(mut set) = load(env) else { return Ok(false) };
        let gone = match set.members.get(&id.0) {
            Some(m) => m.session == session_id || (job.is_some() && m.job.as_deref() == job),
            None => false,
        };
        if !gone {
            return Ok(false);
        }
        // kept as it was, with the end's time: after a reboot, an end of the
        // machine's shutdown still counts as active (`ActiveSet::member`)
        if let Some(m) = set.members.remove(&id.0) {
            set.ended.insert(id.0.clone(), Ended { at: crate::evidence::now(), member: m });
        }
        write_locked(env, &mut set)
    })?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::tests::test_env;

    fn member(job: &str, sid: &str) -> ActiveMember {
        ActiveMember { job: Some(job.into()), session: sid.into(), status: "idle".into(), waiting_for: None, attached: false, place: None }
    }

    /// The user's own command outside Herdr (no HERDR_ENV) reaches the Herdr
    /// server the user recorded; inside Herdr, or with an explicit choice,
    /// its env decides; with nothing recorded, no multiplexer.
    #[test]
    fn a_user_command_outside_herdr_uses_the_recorded_server() {
        let (_td, env) = test_env();
        let v = |pairs: &[(&str, &str)]| pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<HashMap<_, _>>();
        // nothing recorded: no multiplexer
        assert_eq!(user_mux_vars(&env, &v(&[])).get("NIMITZ_MUX").map(String::as_str), Some("none"));
        let set = ActiveSet { version: VERSION, at: 1.0, machine: None, herdr: Some(HerdrIdentity { session: Some("NIMITZ".into()), socket: Some("/s/herdr.sock".into()) }), members: BTreeMap::new(), ended: BTreeMap::new() };
        write(&env, set).unwrap();
        let out = user_mux_vars(&env, &v(&[]));
        assert_eq!((out.get("NIMITZ_MUX").map(String::as_str), out.get("NIMITZ_HERDR_SESSION").map(String::as_str)), (Some("herdr"), Some("NIMITZ")));
        // inside Herdr: the pane's own server (env unchanged)
        let pane = v(&[("HERDR_ENV", "1"), ("HERDR_SESSION", "other")]);
        assert_eq!(user_mux_vars(&env, &pane), pane);
        // an explicit choice stands
        let none = v(&[("NIMITZ_MUX", "none")]);
        assert_eq!(user_mux_vars(&env, &none), none);
    }

    #[test]
    fn a_set_a_newer_nimitz_wrote_is_not_read_nor_written_over() {
        let (_td, env) = test_env();
        std::fs::create_dir_all(&env.state).unwrap();
        let raw = serde_json::json!({"version": VERSION + 1, "at": 1.0, "members": {"F": {"session": "s", "status": "idle", "attached": false}}}).to_string();
        std::fs::write(path(&env), &raw).unwrap();
        assert!(load(&env).is_none());
        let set = ActiveSet { version: VERSION, at: 1.0, machine: None, herdr: None, members: BTreeMap::new(), ended: BTreeMap::new() };
        assert!(write(&env, set).unwrap_err().to_string().contains("update nimitz here"));
        assert_eq!(std::fs::read_to_string(path(&env)).unwrap(), raw);
    }

    #[test]
    fn write_is_atomic_and_skips_an_unchanged_set() {
        let (_td, env) = test_env();
        assert!(load(&env).is_none());
        let mut set = ActiveSet { version: VERSION, at: 1.0, machine: Some("m1".into()), herdr: None, members: BTreeMap::new(), ended: BTreeMap::new() };
        set.members.insert("F".into(), member("j1", "s1"));
        assert!(write(&env, set.clone()).unwrap());
        let back = load(&env).expect("written");
        assert_eq!(back.members, set.members);
        assert!(back.at > 1.0, "the clock is nimitz's, not the caller's");
        assert!(!path(&env).with_extension("tmp").exists());
        // the same set again: no write
        let before = std::fs::read(path(&env)).unwrap();
        assert!(!write(&env, set.clone()).unwrap());
        assert_eq!(std::fs::read(path(&env)).unwrap(), before);
        // a change: written
        set.members.get_mut("F").unwrap().attached = true;
        assert!(write(&env, set).unwrap());
        assert!(load(&env).unwrap().members["F"].attached);
    }

    #[test]
    fn the_hook_notes_a_start_and_an_end_and_keeps_the_place_across_a_wake() {
        let (_td, env) = test_env();
        let id = Id::commodore("F", "SQ");
        let place = Place { workspace_id: "w3".into(), workspace: "F.SQ".into(), tab_id: "w3:t1".into(), tab: "F.SQ.COMMODORE".into(), pane_id: "w3:p1".into() };
        let mut set = ActiveSet::default();
        set.members.insert(id.0.clone(), ActiveMember { attached: true, place: Some(place.clone()), ..member("j1", "s1") });
        assert!(write(&env, set).unwrap());
        // a stop: gone; a SessionEnd of another session of the id: untouched
        assert!(!note_end(&env, &id, "other", None).unwrap());
        assert!(load(&env).unwrap().members.contains_key(&id.0));
        assert!(note_end(&env, &id, "s1", None).unwrap());
        assert!(!load(&env).unwrap().members.contains_key(&id.0));
        assert!(!note_end(&env, &id, "s1", None).unwrap(), "already gone");
        // a wake of the same job: live again; the place is forgotten (nobody
        // records a tab for it until the next full write)
        assert!(note_start(&env, &id, Some("j1"), "s1").unwrap());
        let m = load(&env).unwrap().members[&id.0].clone();
        assert_eq!((m.job.as_deref(), m.status.as_str(), m.attached, m.place.is_none()), (Some("j1"), "idle", false, true));
        // a /clear under the same job keeps the attached state and the place
        let mut set = load(&env).unwrap();
        set.members.get_mut(&id.0).unwrap().attached = true;
        set.members.get_mut(&id.0).unwrap().place = Some(place.clone());
        write(&env, set).unwrap();
        assert!(note_start(&env, &id, Some("j1"), "s2").unwrap());
        let m = load(&env).unwrap().members[&id.0].clone();
        assert_eq!((m.session.as_str(), m.attached, m.place.as_ref()), ("s2", true, Some(&place)));
        // another job for the id: a fresh entry
        assert!(note_start(&env, &id, Some("j2"), "s3").unwrap());
        let m = load(&env).unwrap().members[&id.0].clone();
        assert_eq!((m.job.as_deref(), m.attached, m.place.is_none()), (Some("j2"), false, true));
        // the same again: nothing to write
        assert!(!note_start(&env, &id, Some("j2"), "s3").unwrap());
    }

    fn snap_member(id: &Id, status: Status, reasons: &[&str], job: &str, sid: &str, live: bool) -> Member {
        let s = SessionInfo {
            session_id: sid.into(),
            short_id: Some(job.into()),
            pid: live.then_some(1),
            kind: "background".into(),
            state: None,
            status: live.then(|| "idle".into()),
            waiting_for: None,
            started_at: None,
            status_since: None,
            name: id.name(),
            cwd: "/f".into(),
            labels: BTreeMap::new(),
            birth_id: None,
            entrypoint: None,
            pinned: false,
            copy: None,
            terminal: None,
        };
        Member { id: id.clone(), role: id.role(), expected_name: id.name(), cwd: Some("/f".into()), status, topic: None, reasons: reasons.iter().map(|r| r.to_string()).collect(), session: Some(s), extra_rows: vec![], crew: vec![], tasks: vec![], issues: vec![], pane: None, pane_local: false, effort: None }
    }

    /// A SessionEnd keeps the entry as ended; after a reboot the shutdown's
    /// ends count as active again, a stop well before them and one after the
    /// boot do not; a start takes the entry out of `ended`.
    #[test]
    fn an_end_of_the_shutdown_before_the_boot_counts_as_active() {
        let (_td, env) = test_env();
        let (s1, s2, s3) = (Id::ship("F", "SQ", "S1"), Id::ship("F", "SQ", "S2"), Id::ship("F", "SQ", "S3"));
        let mut set = ActiveSet::default();
        for (id, j) in [(&s1, "j1"), (&s2, "j2"), (&s3, "j3")] {
            set.members.insert(id.0.clone(), member(j, &format!("x{j}")));
        }
        write(&env, set).unwrap();
        for (id, j) in [(&s1, "j1"), (&s2, "j2"), (&s3, "j3")] {
            assert!(note_end(&env, id, &format!("x{j}"), Some(j)).unwrap());
        }
        let mut set = load(&env).unwrap();
        assert!(set.members.is_empty() && set.ended.len() == 3);
        let t = set.ended[&s1.0].at;
        set.ended.get_mut(&s2.0).unwrap().at = t - 3600.0; // a stop an hour before the shutdown
        set.ended.get_mut(&s3.0).unwrap().at = t + 100.0; // a stop after the boot
        let boot = Some(t + 50.0);
        assert_eq!(set.member(&s1.0, boot).map(|m| m.job.as_deref()), Some(Some("j1")));
        assert!(set.member(&s2.0, boot).is_none() && set.member(&s3.0, boot).is_none());
        assert!(set.member(&s1.0, None).is_none(), "no boot known: no end counts");
        assert_eq!(set.ids(boot), vec![s1.0.clone()]);
        write(&env, set).unwrap();
        // a full write drops the entries that will never count (S2)
        let snap = Snapshot { taken_at: 0.0, machine: None, fleets: vec![], stowaways: vec![], issues: vec![], cc_version: None, compat_ok: true };
        let next = from_snapshot_booted(&snap, None, None, load(&env).as_ref(), boot);
        assert_eq!(next.ended.keys().cloned().collect::<Vec<_>>(), vec![s1.0.clone(), s3.0.clone()]);
        // a start: out of `ended`
        note_start(&env, &s1, Some("j1"), "xj1").unwrap();
        let set = load(&env).unwrap();
        assert!(set.members.contains_key(&s1.0) && !set.ended.contains_key(&s1.0));
    }

    #[test]
    fn a_member_taken_down_by_the_machine_stays_in_the_set_a_retired_one_goes() {
        let adm = Id::admiral("F");
        let (s1, s2) = (Id::ship("F", "SQ", "S1"), Id::ship("F", "SQ", "S2"));
        let place = Place { workspace_id: "w3".into(), workspace: "F.SQ".into(), tab_id: "w3:t2".into(), tab: "F.SQ.S1".into(), pane_id: "w3:p2".into() };
        let mut prev = ActiveSet::default();
        prev.members.insert(s1.0.clone(), ActiveMember { attached: true, place: Some(place.clone()), status: "busy".into(), ..member("j1", "x1") });
        prev.members.insert(s2.0.clone(), member("j2", "x2"));
        prev.members.insert(adm.0.clone(), member("j0", "x0"));
        // after the loss: S1 parked with no retire line (the machine went down), S2 retired by the daemon, the admiral live
        let fleet = Fleet {
            id: adm.clone(),
            dir: "/f".into(),
            machine: Some("m1".into()),
            admiral: snap_member(&adm, Status::Idle, &["session file: status idle"], "j0", "x0", true),
            squadrons: vec![Squadron {
                id: Id::commodore("F", "SQ"),
                commodore: snap_member(&Id::commodore("F", "SQ"), Status::NotStarted, &[], "j9", "x9", false),
                ships: vec![
                    snap_member(&s1, Status::Parked, &["job row j1 with no live pid (state working)", "parked: no SessionEnd (retired, crashed or stopped with the machine); a start wakes it"], "j1", "x1", false),
                    snap_member(&s2, Status::Parked, &["job row j2 with no live pid (state done)", "parked: the daemon retired it (bg retire j2: settled, idle 61m); a start wakes it"], "j2", "x2", false),
                ],
                issues: vec![],
            }],
            issues: vec![],
        };
        let snap = Snapshot { taken_at: 0.0, machine: Some("m1".into()), fleets: vec![fleet], stowaways: vec![], issues: vec![], cc_version: None, compat_ok: true };
        let seen = Seen { shown: vec![], empty_panes: vec!["w3:p2".into()] };
        let set = from_snapshot(&snap, Some(&seen), None, Some(&prev));
        assert_eq!(set.members.keys().cloned().collect::<Vec<_>>(), vec![adm.0.clone(), s1.0.clone()], "S2 (retired) is out; S1 (taken down) stays");
        assert_eq!(set.members[&s1.0].place.as_ref(), Some(&place), "with its recorded place and status");
        assert_eq!(set.members[&s1.0].status, "busy");
        assert!(!set.members[&adm.0].attached, "the live admiral shows in no pane now");
        // the same with no previous set: only the live member
        let fresh = from_snapshot(&snap, Some(&seen), None, None);
        assert_eq!(fresh.members.keys().cloned().collect::<Vec<_>>(), vec![adm.0.clone()]);
    }

    #[test]
    fn herdr_identity_comes_from_the_pane_env_only_inside_herdr() {
        let v = |pairs: &[(&str, &str)]| pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<HashMap<_, _>>();
        assert_eq!(herdr_identity(&v(&[("HERDR_SESSION", "NIMITZ")])), None);
        let h = herdr_identity(&v(&[("HERDR_ENV", "1"), ("HERDR_SESSION", "NIMITZ"), ("HERDR_SOCKET_PATH", "/s/herdr.sock")])).unwrap();
        assert_eq!((h.session.as_deref(), h.socket.as_deref()), (Some("NIMITZ"), Some("/s/herdr.sock")));
        assert_eq!(herdr_identity(&v(&[("HERDR_ENV", "1")])), Some(HerdrIdentity::default()));
        let h = herdr_identity(&v(&[("HERDR_ENV", "1"), ("HERDR_SESSION", "NIMITZ"), ("NIMITZ_HERDR_SESSION", "nimitz-e2e")])).unwrap();
        assert_eq!((h.session.as_deref(), h.socket), (Some("nimitz-e2e"), None), "the named session wins over the pane env");
    }

    /// Acc-D F6: a daemon-respawned member inherits the daemon's env, the
    /// user's live `HERDR_*`, in whatever world its labels name. A member's
    /// command never records that as the set's Herdr identity: unknown,
    /// and the set keeps what the user's own command recorded.
    #[test]
    fn a_members_inherited_herdr_env_is_no_identity_and_the_recorded_one_stays() {
        let v = |pairs: &[(&str, &str)]| pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<HashMap<_, _>>();
        let pane = [("HERDR_ENV", "1"), ("HERDR_SESSION", "NIMITZ"), ("HERDR_SOCKET_PATH", "/s/herdr.sock")];
        let member = [("NIMITZ_ID", "F/SQ/S1"), ("NIMITZ_ROLE", "ship")];
        assert_eq!(herdr_identity(&v(&[pane.as_slice(), member.as_slice()].concat())), None);
        assert_eq!(herdr_identity(&v(&[pane.as_slice(), &[("NIMITZ_ID", "F"), ("NIMITZ_ROLE", "admiral")]].concat())), None, "a lead too");
        assert_eq!(herdr_identity(&v(&[pane.as_slice(), &[("NIMITZ_ID", "F/SQ/S1")]].concat())), None, "partial labels: not the user either");
        let named = herdr_identity(&v(&[pane.as_slice(), member.as_slice(), &[("NIMITZ_HERDR_SESSION", "nimitz-e2e")]].concat())).unwrap();
        assert_eq!(named.session.as_deref(), Some("nimitz-e2e"), "a named session is explicit, whoever runs");
        // the set: a member's write (herdr None), with a mux seen or not, keeps the recorded identity
        let recorded = HerdrIdentity { session: Some("NIMITZ".into()), socket: Some("/s/herdr.sock".into()) };
        let prev = ActiveSet { herdr: Some(recorded.clone()), ..Default::default() };
        let snap = Snapshot { taken_at: 0.0, machine: Some("m1".into()), fleets: vec![], stowaways: vec![], issues: vec![], cc_version: None, compat_ok: true };
        let seen = Seen::default();
        assert_eq!(from_snapshot(&snap, Some(&seen), None, Some(&prev)).herdr.as_ref(), Some(&recorded));
        assert_eq!(from_snapshot(&snap, None, None, Some(&prev)).herdr.as_ref(), Some(&recorded));
        assert_eq!(from_snapshot(&snap, Some(&seen), None, None).herdr, None, "nothing recorded, nothing known");
        let other = HerdrIdentity { session: Some("nimitz-e2e".into()), socket: None };
        assert_eq!(from_snapshot(&snap, Some(&seen), Some(other.clone()), Some(&prev)).herdr.as_ref(), Some(&other), "a known identity replaces the recorded one");
        assert_eq!(from_snapshot(&snap, Some(&seen), Some(HerdrIdentity::default()), Some(&prev)).herdr.as_ref(), Some(&recorded), "one that names nothing does not (issue #6)");
        assert_eq!(from_snapshot(&snap, Some(&seen), Some(HerdrIdentity::default()), None).herdr, Some(HerdrIdentity::default()), "with nothing recorded it is the record");
    }

    /// Issue #6: another server is a field both sides know and that differs;
    /// `elsewhere` names the recorded one then, and only then.
    #[test]
    fn another_herdr_server_is_a_known_field_that_differs() {
        let id = |s: Option<&str>, k: Option<&str>| HerdrIdentity { session: s.map(Into::into), socket: k.map(Into::into) };
        let rec = id(Some("NIMITZ"), Some("/s/a.sock"));
        assert!(id(Some("work"), None).other_than(&rec));
        assert!(id(None, Some("/s/b.sock")).other_than(&rec));
        assert!(!id(Some("NIMITZ"), Some("/s/a.sock")).other_than(&rec));
        assert!(!id(None, None).other_than(&rec), "an unknown field never counts");
        assert!(!id(Some("work"), None).other_than(&id(None, Some("/s/a.sock"))), "nothing both know");
        let set = ActiveSet { herdr: Some(rec.clone()), ..Default::default() };
        assert_eq!(elsewhere(Some(&set), Some(&id(Some("work"), None))), Some(&rec));
        assert_eq!(elsewhere(Some(&set), Some(&rec)), None);
        assert_eq!(elsewhere(Some(&set), None), None, "a member's command or one outside Herdr");
        assert_eq!(elsewhere(Some(&ActiveSet::default()), Some(&id(Some("work"), None))), None, "nothing recorded");
        assert_eq!(elsewhere(None, Some(&id(Some("work"), None))), None);
        // messages name what tells them apart
        assert_eq!(id(Some("work"), Some("/s/b.sock")).told_apart(&rec), ("session NIMITZ".to_string(), "session work".to_string()));
        assert_eq!(id(Some("NIMITZ"), Some("/s/b.sock")).told_apart(&rec), ("the server at /s/a.sock".to_string(), "the server at /s/b.sock".to_string()), "one name, two servers");
    }

    /// A recorded server Herdr lists as stopped, or no longer lists, is
    /// down; the fallback is the running default, else the one running
    /// server, never a guess among several.
    #[test]
    fn a_recorded_server_herdr_lists_stopped_or_not_at_all_is_down() {
        let id = |s: Option<&str>, k: Option<&str>| HerdrIdentity { session: s.map(Into::into), socket: k.map(Into::into) };
        let srv = |n: &str, d: bool, r: bool, k: &str| Server { name: n.into(), default: d, running: r, socket: Some(k.into()) };
        let servers = vec![srv("default", true, true, "/h/herdr.sock"), srv("work", false, true, "/h/sessions/work/herdr.sock"), srv("old", false, false, "/h/sessions/old/herdr.sock")];
        assert!(!down(&id(Some("work"), Some("/h/sessions/work/herdr.sock")), &servers));
        assert!(!down(&id(None, Some("/h/herdr.sock")), &servers), "the default server, by its socket");
        assert!(!down(&id(Some("work"), None), &servers), "by name alone");
        assert!(down(&id(Some("old"), None), &servers), "listed, stopped");
        assert!(down(&id(Some("NIMITZ"), Some("/h/sessions/NIMITZ/herdr.sock")), &servers), "deleted: not listed");
        assert!(!down(&id(None, None), &servers), "a record that names nothing");
        // a doubt keeps the guard: a running entry by any field it names
        assert!(!down(&id(Some("work"), Some("/h/sessions/old/herdr.sock")), &servers), "its name runs, though its socket is a stopped one's");
        assert!(!down(&id(None, Some("/elsewhere/herdr.sock")), &servers), "a socket-only record is the default server, which runs");
        // one socket, two spellings (a symlinked runtime dir)
        let td = tempfile::tempdir().unwrap();
        let real = td.path().join("real");
        std::fs::create_dir_all(&real).unwrap();
        std::fs::write(real.join("herdr.sock"), "").unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&real, td.path().join("link")).unwrap();
            let (r, l) = (real.join("herdr.sock").to_string_lossy().into_owned(), td.path().join("link").join("herdr.sock").to_string_lossy().into_owned());
            assert!(same_socket(&r, &l));
            assert!(!id(Some("work"), Some(&l)).other_than(&id(Some("work"), Some(&r))), "the same file is the same server");
            let listed = vec![srv("work", false, true, &r)];
            assert!(!down(&id(None, Some(&l)), &listed), "by its socket's file");
            assert!(!down(&id(Some("x"), Some(&l)), &listed), "matched by the socket's file, though the name differs");
        }
        assert_eq!(fallback(&servers).map(|s| s.name.as_str()), Some("default"));
        let named = vec![srv("work", false, true, "/w"), srv("old", false, false, "/o")];
        assert_eq!(fallback(&named).map(|s| s.name.as_str()), Some("work"), "the one running server");
        let two = vec![srv("a", false, true, "/a"), srv("b", false, true, "/b")];
        assert_eq!(fallback(&two), None, "two named servers: no guess");
        assert_eq!(servers[0].identity(), id(None, Some("/h/herdr.sock")));
        assert_eq!(servers[1].identity(), id(Some("work"), Some("/h/sessions/work/herdr.sock")));
        // the settings for a fallback: the recorded server's go
        let v = |pairs: &[(&str, &str)]| pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<HashMap<_, _>>();
        let rec = v(&[("NIMITZ_MUX", "herdr"), ("NIMITZ_HERDR_SESSION", "NIMITZ"), ("NIMITZ_HERDR_SOCKET", "/h/sessions/NIMITZ/herdr.sock"), ("PATH", "/bin")]);
        let to_default = mux_vars_for(&rec, Some(&servers[0]));
        assert_eq!(to_default.get("NIMITZ_HERDR_SESSION"), None);
        assert_eq!(to_default.get("NIMITZ_HERDR_SOCKET").map(String::as_str), Some("/h/herdr.sock"));
        assert_eq!(to_default.get("PATH").map(String::as_str), Some("/bin"));
        assert_eq!(mux_vars_for(&rec, Some(&servers[1])).get("NIMITZ_HERDR_SESSION").map(String::as_str), Some("work"));
        assert_eq!(mux_vars_for(&rec, None).get("NIMITZ_MUX").map(String::as_str), Some("none"));
        // who takes the server from the record
        assert!(takes_record(&v(&[]), false), "a member without an explicit choice");
        assert!(!takes_record(&v(&[("NIMITZ_MUX", "herdr")]), false), "an explicit one");
        assert!(takes_record(&v(&[]), true), "the user outside Herdr");
        assert!(!takes_record(&v(&[("HERDR_ENV", "1")]), true), "the user inside Herdr: the pane's own");
    }
}
