//! Where the TUI's data comes from. Everything is behind `DataSource` so tests
//! and previews inject fixtures, and the real binary reads nimitz-core and
//! nimitz-mux. The TUI itself never parses Claude Code files.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use nimitz_core::Snapshot;
use nimitz_mux::{Caps, Mux, Pane};

/// One refresh: the core snapshot plus what the multiplexer sees.
#[derive(Clone, Debug)]
pub struct Bundle {
    pub snap: Snapshot,
    pub panes: Vec<Pane>,
    /// "herdr" | "none" | fixture name
    pub mux_name: String,
    pub mux_caps: Caps,
    /// a quick first look (session files only, no `claude agents`); the full
    /// snapshot follows at once
    pub partial: bool,
    /// each fleet's knowledge base on this machine, by fleet id (a fleet not
    /// looked at yet has none: its bar shows no KB until it is)
    pub kb: BTreeMap<String, KbLook>,
}

/// A fleet's KB as the loader last looked at it: its clone's facts, or why
/// there is none (no `kb` in its settings, no clone here, another repo).
pub type KbLook = Result<nimitz_core::kb::Facts, nimitz_core::kb::Miss>;

/// How often the loader looks at a fleet's KB clone again (it runs git
/// there: never more often than this, and never on the draw path).
pub const KB_EVERY: Duration = Duration::from_secs(30);
/// A look still under way after this long is reported as broken (git that
/// does not answer: a folder on a mount that stopped responding).
pub const KB_STUCK: Duration = Duration::from_secs(60);

/// Each fleet's KB looks, shared with the threads that take them: the last
/// look and when it was taken, and the looks under way and since when.
#[derive(Default)]
pub struct KbLooks {
    pub done: HashMap<String, (Instant, KbLook)>,
    pub running: HashMap<String, Instant>,
}

/// One refresh at a time; the loader thread owns the source (it is built there,
/// so a multiplexer adapter never crosses threads).
pub trait DataSource {
    fn load(&mut self) -> Bundle;
}

// ------------------------------------------------------------------ fixtures

/// Serves a fixed Bundle (demo world or a JSON file); refreshes return it unchanged.
pub struct FixtureSource {
    pub bundle: Bundle,
}

impl DataSource for FixtureSource {
    fn load(&mut self) -> Bundle {
        self.bundle.clone()
    }
}

/// A fixture file: the Snapshot plus panes and mux capabilities, all JSON.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct FixtureFile {
    pub snapshot: Snapshot,
    #[serde(default)]
    pub panes: Vec<FixturePane>,
    #[serde(default)]
    pub mux_name: Option<String>,
    #[serde(default)]
    pub mux_open: bool,
    #[serde(default)]
    pub mux_focus: bool,
    #[serde(default)]
    pub mux_type_text: bool,
    #[serde(default)]
    pub mux_layout: bool,
    /// each fleet's KB, by fleet id: `{"Ok": {facts}}`, `{"Err": {"Absent": "why"}}` or `{"Err": {"Broken": "why"}}`
    #[serde(default)]
    pub kb: BTreeMap<String, KbLook>,
}

/// serde mirror of `nimitz_mux::Pane` (which has no serde derives).
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct FixturePane {
    pub pane_id: String,
    #[serde(default)]
    pub tab_id: Option<String>,
    #[serde(default)]
    pub workspace_id: Option<String>,
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub cwd: String,
    #[serde(default)]
    pub state: String,
}

impl From<FixturePane> for Pane {
    fn from(p: FixturePane) -> Pane {
        Pane {
            pane: nimitz_mux::PaneRef { pane_id: p.pane_id, tab_id: p.tab_id, workspace_id: p.workspace_id },
            session_id: p.session_id,
            title: p.title,
            cwd: p.cwd,
            state: p.state,
            inferred: false,
        }
    }
}

pub fn load_fixture_file(path: &PathBuf) -> Result<Bundle, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let f: FixtureFile = serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(Bundle {
        snap: f.snapshot,
        panes: f.panes.into_iter().map(Pane::from).collect(),
        mux_name: f.mux_name.unwrap_or_else(|| "fixture".into()),
        mux_caps: Caps { open: f.mux_open, focus: f.mux_focus, type_text: f.mux_type_text, layout: f.mux_layout },
        partial: false,
        kb: f.kb,
    })
}

// ------------------------------------------------------------------ the real thing

/// Reads nimitz-core's snapshot and the detected multiplexer's panes.
pub struct CoreSource {
    pub env: nimitz_core::env::Env,
    pub cache: nimitz_core::snapshot::Cache,
    pub mux: Box<dyn Mux>,
    /// the next load is the first: make it quick
    pub first: bool,
    /// each fleet's KB and when it was looked at (`KB_EVERY`), filled by
    /// one thread per look so a git that hangs never holds up a load
    pub kb: std::sync::Arc<std::sync::Mutex<KbLooks>>,
    /// the env the multiplexer is resolved from, the recorded Herdr server
    /// it was resolved against, and when (`recheck`)
    pub herdr: Option<(HashMap<String, String>, Option<nimitz_core::active::HerdrIdentity>, std::time::Instant)>,
    /// the multiplexer does not answer (`unreachable`): said on the
    /// machine, else a jump or a click finds no pane and nothing says why
    pub unreachable: Option<nimitz_core::Issue>,
}

/// How often a running Admiralty checks the Herdr server again: one that
/// went down since, or a record a `muster` moved, is seen within this.
pub const HERDR_EVERY: std::time::Duration = std::time::Duration::from_secs(30);

impl CoreSource {
    pub fn detect(vars: &HashMap<String, String>) -> CoreSource {
        let env = nimitz_core::env::Env::from_vars(vars);
        // outside a Herdr pane, the Herdr server the user's commands recorded
        // (`active::user_mux_vars`; a running one when that one is down,
        // `nimitz_mux::resolve`): Admiralty sees the leads' panes wherever it runs
        let resolved = nimitz_mux::resolve(&env, vars, true);
        let mux = nimitz_mux::detect(&resolved.vars);
        let rec = nimitz_core::active::load(&env).and_then(|a| a.herdr);
        let unreachable = unreachable(mux.as_ref(), &resolved);
        CoreSource { env, cache: nimitz_core::snapshot::Cache::default(), mux, first: false, kb: Default::default(), herdr: Some((vars.clone(), rec, std::time::Instant::now())), unreachable }
    }

    /// Resolve the Herdr server again when the record changed (a `muster`
    /// moved it) or `HERDR_EVERY` passed (its server may have gone down):
    /// Admiralty runs for days, and a server picked at its start can die.
    fn recheck(&mut self) {
        let Some((vars, rec, at)) = self.herdr.as_mut() else { return };
        let now = nimitz_core::active::load(&self.env).and_then(|a| a.herdr);
        if now == *rec && at.elapsed() < HERDR_EVERY {
            return;
        }
        let resolved = nimitz_mux::resolve(&self.env, vars, true);
        self.mux = nimitz_mux::detect(&resolved.vars);
        *rec = now;
        *at = std::time::Instant::now();
        self.unreachable = unreachable(self.mux.as_ref(), &resolved);
    }
}

/// The issue to show about the Herdr server: the recorded one is down
/// (the resolver's note: which one Admiralty uses instead, or that none
/// runs), else the one it uses does not answer (which herdr binary it
/// tried, or that none was found), with what to do.
fn unreachable(mux: &dyn Mux, resolved: &nimitz_mux::Resolved) -> Option<nimitz_core::Issue> {
    if let Some(note) = &resolved.note {
        return Some(nimitz_core::Issue { code: "mux.stale".into(), severity: nimitz_core::Severity::Warn, message: note.clone(), fix: Some("nimitz muster  # rebuilds the fleet's tabs where Herdr runs, and records that server".into()), id: None });
    }
    if mux.reachable() != Some(false) {
        return None;
    }
    let vars = &resolved.vars;
    let message = match nimitz_mux::resolve_herdr_bin(vars) {
        Some(bin) => format!("Herdr does not answer ({bin}): no pane is known, so a jump or a click finds none"),
        None => "no herdr binary was found (not on PATH, nor in ~/.local/bin): no pane is known, so a jump or a click finds none".to_string(),
    };
    Some(nimitz_core::Issue { code: "mux.unreachable".into(), severity: nimitz_core::Severity::Warn, message, fix: Some("start Herdr, or start Admiralty with herdr on PATH (or NIMITZ_HERDR_BIN=<path to herdr>)".into()), id: None })
}

/// Fold core's integrity check into the snapshot: each finding goes on the
/// member it names (or the fleet, or the machine), once.
pub fn merge_check(snap: &mut Snapshot, found: Vec<nimitz_core::Issue>) {
    let same = |a: &nimitz_core::Issue, b: &nimitz_core::Issue| a.code == b.code && a.id == b.id && a.message == b.message;
    let seen = |snap: &Snapshot, i: &nimitz_core::Issue| crate::view::all_issues(snap).into_iter().any(|x| same(x, i));
    for i in found {
        if seen(snap, &i) {
            continue;
        }
        let mut placed = false;
        if let Some(id) = i.id.clone() {
            for f in &mut snap.fleets {
                if f.id.fleet() != id.fleet() {
                    continue;
                }
                let on_member = f.members_mut().find(|m| m.id == id).map(|m| m.issues.push(i.clone())).is_some();
                if !on_member {
                    f.issues.push(i.clone());
                }
                placed = true;
                break;
            }
        }
        if !placed {
            snap.issues.push(i);
        }
    }
}

impl DataSource for CoreSource {
    fn load(&mut self) -> Bundle {
        if std::mem::take(&mut self.first) {
            // `claude agents` (the slow part: it starts the CLI) is skipped: a
            // throwaway cache and no binary, so the real cache is untouched
            let mut quick = self.env.clone();
            quick.native_claude_bin = "/nonexistent/claude".into();
            quick.claude_bin = "/nonexistent/claude".into();
            let mut snap = nimitz_core::snapshot::snapshot(&quick, &mut nimitz_core::snapshot::Cache::default());
            snap.compat_ok = true; // not known yet: no warning until it is
            return Bundle { snap, panes: self.mux.panes(), mux_name: self.mux.name().to_string(), mux_caps: self.mux.caps(), partial: true, kb: BTreeMap::new() };
        }
        self.recheck();
        let mut snap = nimitz_core::snapshot::snapshot(&self.env, &mut self.cache);
        let mut found = nimitz_core::check::check(&self.env, &snap, None);
        for f in &snap.fleets {
            for m in crate::view::fleet_members(f) {
                found.extend(nimitz_core::sessions::session_issues(&self.env, m));
            }
        }
        merge_check(&mut snap, found);
        snap.issues.extend(self.unreachable.clone());
        let kb = self.kb_looks(&snap);
        Bundle {
            snap,
            panes: self.mux.panes(),
            mux_name: self.mux.name().to_string(),
            mux_caps: self.mux.caps(),
            partial: false,
            kb,
        }
    }
}

impl CoreSource {
    /// Each fleet's KB here, as last looked at. A look older than
    /// `KB_EVERY` starts a new one on its own thread (one per fleet at a
    /// time), so the load never waits on git: until it ends, the last look
    /// stands, and one still under way after `KB_STUCK` shows as broken. A
    /// fleet gone is forgotten.
    fn kb_looks(&mut self, snap: &Snapshot) -> BTreeMap<String, KbLook> {
        let now = Instant::now();
        let mut looks = self.kb.lock().unwrap_or_else(|p| p.into_inner());
        looks.done.retain(|k, _| snap.fleets.iter().any(|f| f.id.0 == *k));
        let mut out = BTreeMap::new();
        for f in &snap.fleets {
            let key = f.id.0.clone();
            let fresh = looks.done.get(&key).is_some_and(|(at, _)| now.duration_since(*at) < KB_EVERY);
            if !fresh && !looks.running.contains_key(&key) {
                if f.machine.is_none() {
                    looks.done.insert(key.clone(), (now, Err(nimitz_core::kb::Miss::Absent("the fleet does not run on this machine".to_string()))));
                } else {
                    looks.running.insert(key.clone(), now);
                    let (env, fleet, shared, k) = (self.env.clone(), f.id.fleet().to_string(), self.kb.clone(), key.clone());
                    std::thread::spawn(move || {
                        let look = nimitz_core::kb::look(&env, &fleet);
                        let mut l = shared.lock().unwrap_or_else(|p| p.into_inner());
                        l.running.remove(&k);
                        l.done.insert(k, (Instant::now(), look));
                    });
                }
            }
            let stuck = looks.running.get(&key).map(|since| now.duration_since(*since)).filter(|d| *d >= KB_STUCK);
            if let Some(d) = stuck {
                out.insert(key, Err(nimitz_core::kb::Miss::Broken(format!("git has not answered for {}s (a folder that does not respond?)", d.as_secs()))));
            } else if let Some((_, l)) = looks.done.get(&key) {
                out.insert(key, l.clone());
            }
        }
        out
    }
}

/// Match panes to members and mark a live member whose pane is blocked (at
/// an approval or a question) as needing you, and an idle one whose pane is
/// done (a finished turn nobody has looked at yet) as done. Every view of a refresh runs
/// this first: the TUI (`App::apply`) and the web model (`admiralty serve`).
pub fn mark_panes(b: &mut Bundle) {
    let panes = b.panes.clone();
    let mark = |m: &mut nimitz_core::Member| {
        if m.pane.is_none() {
            let sid = m.session.as_ref().map(|s| s.session_id.clone());
            m.pane = pane_for(sid.as_deref(), &panes).map(|p| p.pane.pane_id.clone());
        }
        let state = m.pane.as_deref().and_then(|id| panes.iter().find(|p| p.pane.pane_id == id)).map(|p| p.state.as_str()).unwrap_or("");
        let live = m.session.as_ref().map(|s| s.pid.is_some()).unwrap_or(false);
        if state == "blocked" && live && m.status != nimitz_core::Status::NeedsYou {
            m.status = nimitz_core::Status::NeedsYou;
            m.reasons.insert(0, "pane: blocked at an approval or a question (multiplexer)".into());
        } else if state == "done" && live && m.status == nimitz_core::Status::Idle {
            m.status = nimitz_core::Status::Done;
            m.reasons.insert(0, "pane: finished a turn nobody has looked at yet (multiplexer)".into());
        }
    };
    b.snap.fleets.iter_mut().flat_map(|f| f.members_mut()).for_each(mark);
}

/// The pane that shows a session: the one whose session (the adapter's
/// backed claim, else what its foreground runs: `herdr::shown`) is it. The
/// rule `nimitz status` uses, and the only one (#3): a pane is never matched
/// by its title and folder, so a lead's tab that runs the agent view
/// (`claude agents`, the lead's title still on it) shows no member.
pub fn pane_for<'a>(session_id: Option<&str>, panes: &'a [Pane]) -> Option<&'a Pane> {
    let id = session_id?;
    panes.iter().find(|p| p.session_id.as_deref() == Some(id))
}
