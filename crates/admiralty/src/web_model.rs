//! The web GUI's view model (`admiralty serve`, `GET /api/model`): a pure
//! function from a refresh (`Bundle`, panes already matched by
//! `data::mark_panes`) and the clock to plain JSON. It derives nothing of its
//! own: status words, the crew roll-up, fleet and squadron states, issue
//! severity and which actions are open all come from `view`, `theme` and
//! `actions`, the TUI's own rules.

use nimitz_core::{Crew, Fleet, Issue, Member, Role, SessionInfo, Severity, Snapshot, Status, Task};
use serde::Serialize;

use std::collections::HashMap;

use crate::actions::{self, Act, Target};
use crate::usage::{Ctx, Usage};
use crate::data::Bundle;
use crate::theme;
use crate::view::{self, FleetState, Work};

/// Bumped when a field changes meaning or goes away (the page checks it).
pub const MODEL_VERSION: u32 = 1;

/// What the page needs besides the refresh.
#[derive(Clone, Debug, Default)]
pub struct Meta {
    /// actions run (false: demo or fixture data, plans only)
    pub live: bool,
    /// `demo`, `fixture`, `sandbox` or `live`
    pub mode: String,
    pub nimitz_version: Option<String>,
    /// each live session's model and context, by session id (`usage::CtxCache`)
    pub ctx: HashMap<String, Ctx>,
    /// the usage limits (`usage::read_usage`); none: absent
    pub usage: Option<Usage>,
    /// the quick switch slots, shared with the TUI (`1`..`0` → member path)
    pub quick: std::collections::BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Model {
    pub schema: u32,
    pub taken_at: f64,
    pub now: f64,
    pub machine: Option<String>,
    pub mode: String,
    pub live: bool,
    /// a quick first look (no `claude agents` yet); the full one follows
    pub partial: bool,
    pub mux: String,
    pub caps: CapsView,
    pub admiralty_version: String,
    pub nimitz_version: Option<String>,
    pub cc_version: Option<String>,
    pub compat_ok: bool,
    /// the 5-hour and 7-day limits from `$NIMITZ_HOME/usage.json`
    pub usage: Usage,
    pub totals: Totals,
    pub fleets: Vec<FleetView>,
    /// stowaways that no one fleet's folders hold
    pub unassigned: Vec<StowView>,
    /// every issue, each once, worst first (`view::all_issues`)
    pub issues: Vec<IssueView>,
    /// the quick switch slots, the TUI's own (`1`..`0` → member path)
    pub quick: std::collections::BTreeMap<String, String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct CapsView {
    pub open: bool,
    pub focus: bool,
    pub type_text: bool,
    pub layout: bool,
}

/// The status bar's counts (the TUI's `App::counts`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Totals {
    pub fleets: usize,
    pub live: usize,
    pub needs_you: usize,
    pub errors: usize,
    pub warnings: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FleetView {
    pub id: String,
    /// `FleetState` as a key: needs, broken, busy, idle, noadmiral, inactive, elsewhere
    pub state: &'static str,
    pub state_label: &'static str,
    pub on_machine: bool,
    pub dir: String,
    pub admiral: MemberView,
    pub squadrons: Vec<SquadronView>,
    pub stowaways: Vec<StowView>,
    /// the fleet's own issues (its members' sit on the members)
    pub issues: Vec<IssueView>,
    pub kb: Option<KbView>,
    pub acts: Vec<&'static str>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SquadronView {
    pub id: String,
    pub name: String,
    pub state: &'static str,
    pub state_label: &'static str,
    pub commodore: MemberView,
    pub ships: Vec<MemberView>,
    pub issues: Vec<IssueView>,
}

/// The model, context and output tokens come from the session's transcript
/// tail (`usage::CtxCache`); absent when it has none (not live, no
/// transcript yet). Cost is not collected: always absent.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MemberView {
    pub id: String,
    pub fleet: String,
    pub squadron: Option<String>,
    pub rank: &'static str,
    /// its own part of the name: ADMIRAL, COMMODORE, or the ship's name
    pub name: String,
    pub expected_name: String,
    /// the name its session runs under, when that differs (a drift, a copy)
    pub session_name: Option<String>,
    /// needs_you, busy, idle, stopped, parked, not_started, unknown
    pub status: &'static str,
    pub status_word: &'static str,
    pub live: bool,
    /// the TUI's DETAIL text: the question, the crew roll-up, the topic
    pub topic: String,
    pub age: String,
    pub ask: Option<AskView>,
    pub reasons: Vec<String>,
    pub pane: Option<String>,
    pub pane_state: Option<String>,
    pub session_id: Option<String>,
    pub short_id: Option<String>,
    pub cwd: Option<String>,
    pub effort: Option<String>,
    pub crew: Vec<CrewView>,
    pub tasks: Vec<TaskView>,
    /// other job rows of this identity (stale rows, copies)
    pub copies: usize,
    pub issues: Vec<IssueView>,
    pub worst: Option<&'static str>,
    pub legacy: bool,
    pub acts: Vec<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ctx_used: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ctx_window: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ctx_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tokens_out: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
}

/// What a member waits on: the session file's `waitingFor` (or the first
/// reason the status gives), sorted into a permission request or a question.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AskView {
    /// `permission`, `question` or `input`
    pub kind: &'static str,
    pub text: String,
    pub why: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CrewView {
    pub id: String,
    pub name: String,
    /// busy, idle, done, failed
    pub work: &'static str,
    pub about: String,
    pub age: String,
    /// done within the last `view::CREW_RECENT_S`
    pub recent: bool,
    /// folds into its member's `+N done` row, as in the TUI
    /// (`view::folded_crew_ids`, no name filter: the page applies its own)
    pub fold: bool,
    pub workflow: Option<String>,
    /// the agent type (Explore, general-purpose, ...)
    pub kind: Option<String>,
    /// from its own log, as a member's (absent until it has written one)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ctx_used: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ctx_window: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ctx_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tokens_out: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TaskView {
    pub id: String,
    pub subject: String,
    /// busy, done, pending
    pub work: &'static str,
    pub owner: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StowView {
    pub session_id: String,
    pub short_id: Option<String>,
    pub name: String,
    pub live: bool,
    pub state: Option<String>,
    pub age: String,
    pub cwd: String,
    pub kind: String,
    pub pane: Option<String>,
    pub issues: Vec<IssueView>,
    /// the first fix its issues give (`nimitz rm ...`, `nimitz adopt ...`)
    pub fix: Option<String>,
    pub legacy: bool,
    pub acts: Vec<&'static str>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct IssueView {
    pub code: String,
    /// error, warn, info
    pub severity: &'static str,
    pub message: String,
    pub fix: Option<String>,
    pub id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct KbView {
    /// ok, warn, error, none
    pub tone: &'static str,
    pub word: String,
    pub pages: Option<usize>,
    pub committed_age: Option<String>,
}

// ------------------------------------------------------------------ keys

pub fn status_key(s: Status) -> &'static str {
    match s {
        Status::NeedsYou => "needs_you",
        Status::Busy => "busy",
        Status::Idle => "idle",
        Status::Done => "done",
        Status::Stopped => "stopped",
        Status::Parked => "parked",
        Status::NotStarted => "not_started",
        Status::Unknown => "unknown",
    }
}

pub fn state_key(s: FleetState) -> &'static str {
    match s {
        FleetState::NeedsYou => "needs",
        FleetState::Broken => "broken",
        FleetState::Busy => "busy",
        FleetState::Idle => "idle",
        FleetState::NoAdmiral => "noadmiral",
        FleetState::Inactive => "inactive",
        FleetState::Elsewhere => "elsewhere",
    }
}

pub fn severity_key(s: Severity) -> &'static str {
    match s {
        Severity::Error => "error",
        Severity::Warn => "warn",
        Severity::Info => "info",
    }
}

fn issue(i: &Issue) -> IssueView {
    IssueView { code: i.code.clone(), severity: severity_key(i.severity), message: i.message.clone(), fix: i.fix.clone(), id: i.id.as_ref().map(|x| x.0.clone()) }
}

/// The acts the page offers, as the words `/api/act` takes.
pub fn act_word(a: Act) -> &'static str {
    match a {
        Act::ConfigRm => "remove",
        Act::LayoutShips => "layout-ships",
        other => other.word(),
    }
}

fn open_acts(b: &Bundle, target: &Target, acts: &[Act]) -> Vec<&'static str> {
    acts.iter().filter(|a| actions::available(b.mux_caps, &b.snap, target, **a).is_ok()).map(|a| act_word(*a)).collect()
}

// ------------------------------------------------------------------ build

pub fn build(b: &Bundle, now: f64, meta: &Meta) -> Model {
    let snap = &b.snap;
    let fleets: Vec<FleetView> = snap.fleets.iter().map(|f| fleet_view(b, f, now, meta)).collect();
    let unassigned = snap.stowaways.iter().filter(|s| view::stowaway_tab(snap, s) == view::UNASSIGNED).map(|s| stow_view(b, s, now)).collect();
    Model {
        schema: MODEL_VERSION,
        taken_at: snap.taken_at,
        now,
        machine: snap.machine.clone(),
        mode: meta.mode.clone(),
        live: meta.live,
        partial: b.partial,
        mux: b.mux_name.clone(),
        caps: CapsView { open: b.mux_caps.open, focus: b.mux_caps.focus, type_text: b.mux_caps.type_text, layout: b.mux_caps.layout },
        admiralty_version: env!("CARGO_PKG_VERSION").to_string(),
        nimitz_version: meta.nimitz_version.clone(),
        cc_version: snap.cc_version.clone(),
        compat_ok: snap.compat_ok,
        usage: meta.usage.clone().unwrap_or(Usage { state: "absent", captured_at: None, five_hour: None, seven_day: None, note: String::new() }),
        totals: totals(snap),
        fleets,
        unassigned,
        issues: view::all_issues(snap).into_iter().map(issue).collect(),
        quick: meta.quick.clone(),
    }
}

/// The TUI's top-bar counts (`App::counts`): stowaways are live sessions too.
pub fn totals(snap: &Snapshot) -> Totals {
    let mut live = snap.stowaways.iter().filter(|s| s.pid.is_some()).count();
    let mut need = 0;
    for f in &snap.fleets {
        for m in view::fleet_members(f) {
            live += view::member_live(m) as usize;
            need += (m.status == Status::NeedsYou) as usize;
        }
    }
    let issues = view::all_issues(snap);
    Totals {
        fleets: snap.fleets.len(),
        live,
        needs_you: need,
        errors: issues.iter().filter(|i| i.severity == Severity::Error).count(),
        warnings: issues.iter().filter(|i| i.severity == Severity::Warn).count(),
    }
}

fn fleet_view(b: &Bundle, f: &Fleet, now: f64, meta: &Meta) -> FleetView {
    let state = FleetState::of(f);
    let target = Target::Fleet(f.id.clone());
    FleetView {
        id: f.id.0.clone(),
        state: state_key(state),
        state_label: state.label(),
        on_machine: f.machine.is_some(),
        dir: f.dir.clone(),
        admiral: member_view(b, &f.admiral, now, meta),
        squadrons: f
            .squadrons
            .iter()
            .map(|sq| {
                let st = FleetState::of_squadron(f, sq);
                SquadronView {
                    id: sq.id.0.clone(),
                    name: sq.id.squadron().unwrap_or_default().to_string(),
                    state: state_key(st),
                    state_label: st.squadron_label(),
                    commodore: member_view(b, &sq.commodore, now, meta),
                    ships: sq.ships.iter().map(|m| member_view(b, m, now, meta)).collect(),
                    issues: sq.issues.iter().map(issue).collect(),
                }
            })
            .collect(),
        stowaways: b.snap.stowaways.iter().filter(|s| view::stowaway_tab(&b.snap, s) == f.id.0).map(|s| stow_view(b, s, now)).collect(),
        issues: f.issues.iter().map(issue).collect(),
        kb: b.kb.get(&f.id.0).map(|l| kb_view(l, now)),
        acts: open_acts(b, &target, &[Act::Up, Act::Restore, Act::Sweep, Act::Layout]),
    }
}

fn kb_view(look: &crate::data::KbLook, now: f64) -> KbView {
    use nimitz_core::kb::Miss;
    let kv = |tone, word: &str| KbView { tone, word: word.to_string(), pages: None, committed_age: None };
    match look {
        Err(Miss::Absent(_)) => kv("none", "none here"),
        Err(Miss::Broken(_)) => kv("error", "broken"),
        Ok(f) if f.op.is_some() => kv("error", "conflict"),
        Ok(f) if f.stray.is_some() => kv("error", "attributes"),
        Ok(f) if f.edits > 0 => kv("warn", &format!("{} edit{}", f.edits, if f.edits == 1 { "" } else { "s" })),
        Ok(f) if f.branch.is_none() => kv("warn", "detached"),
        Ok(f) if f.upstream.is_none() => kv("warn", "no upstream"),
        Ok(f) if f.ahead > 0 || f.behind > 0 => kv("warn", &format!("{} ahead, {} behind", f.ahead, f.behind)),
        Ok(f) => KbView { tone: "ok", word: "in step".into(), pages: Some(f.pages), committed_age: f.committed_at.map(|t| view::age_or_unknown(now - t)) },
    }
}

/// The question a member waits on, sorted by its first word.
fn ask_view(m: &Member) -> Option<AskView> {
    if m.status != Status::NeedsYou {
        return None;
    }
    let waiting = m.session.as_ref().and_then(|s| s.waiting_for.clone());
    let text = waiting.clone().or_else(|| m.reasons.first().cloned()).unwrap_or_default();
    let lower = text.to_lowercase();
    let kind = if lower.starts_with("permission") || lower.starts_with("pane: blocked") {
        "permission"
    } else if lower.starts_with("question") {
        "question"
    } else {
        "input"
    };
    let text = text.strip_prefix("question: ").map(str::to_string).unwrap_or(text);
    // why: the evidence after the line the question came from
    let why = m.reasons.iter().find(|r| Some(*r) != waiting.as_ref() && **r != text).cloned();
    Some(AskView { kind, text, why })
}

/// The TUI's DETAIL cell for a member (`view::member_node`), as text: the
/// question for needs-you, else the busy crew, else the topic, else why an
/// unknown status is unknown; a row with nothing else shows its worst issue.
fn topic(m: &Member) -> String {
    if m.status == Status::NeedsYou {
        return m.session.as_ref().and_then(|s| s.waiting_for.clone()).or_else(|| m.reasons.first().cloned()).unwrap_or_default();
    }
    let running = m.crew.iter().filter(|c| c.running).count();
    if running > 0 {
        let failed = m.crew.iter().filter(|c| c.failed).count();
        return if failed > 0 { format!("{running} crew busy, {failed} failed") } else { format!("{running} crew busy") };
    }
    if let Some(t) = m.topic.clone().filter(|t| !t.is_empty()) {
        return t;
    }
    if let Some(r) = m.reasons.first().filter(|_| m.status == Status::Unknown) {
        return r.clone();
    }
    m.issues.iter().max_by_key(|i| i.severity).map(|i| i.message.clone()).unwrap_or_default()
}

fn crew_view(c: &Crew, now: f64, ctx: Option<&crate::usage::Ctx>, fold: bool) -> CrewView {
    let work = view::crew_work(c);
    CrewView {
        id: c.agent_id.clone(),
        name: view::crew_name(c),
        work: work.word(),
        about: c.description.clone().filter(|d| !d.is_empty()).unwrap_or_else(|| c.label.clone()),
        age: view::age_or_unknown(now - c.last_write),
        recent: matches!(work, Work::Busy | Work::Idle | Work::Failed) || now - c.last_write < view::CREW_RECENT_S,
        fold,
        workflow: c.workflow_name.clone().or_else(|| c.workflow.clone()),
        kind: c.agent_type.clone().filter(|k| !k.is_empty()),
        model: ctx.map(|x| x.model.clone()),
        ctx_used: ctx.map(|x| x.used),
        ctx_window: ctx.map(|x| x.window),
        ctx_pct: ctx.map(|x| x.pct),
        tokens_out: ctx.map(|x| x.tokens_out),
    }
}

fn task_view(t: &Task) -> TaskView {
    TaskView { id: t.id.clone(), subject: t.subject.clone(), work: view::task_work(t).word(), owner: t.owner.clone().filter(|o| !o.is_empty()) }
}

fn age_of(s: &SessionInfo, now: f64) -> String {
    match s.status_since.or(s.started_at) {
        Some(t) => view::age_or_unknown(now - t),
        None => "?".into(),
    }
}

pub fn member_view(b: &Bundle, m: &Member, now: f64, meta: &Meta) -> MemberView {
    let ctx = m.session.as_ref().filter(|s| s.pid.is_some()).and_then(|s| meta.ctx.get(&s.session_id));
    let target = Target::Member(m.id.clone());
    let mut acts = vec![Act::Start, Act::Open, Act::Stop, Act::Relaunch, Act::Sweep];
    if m.role == Role::Ship {
        acts.push(Act::ConfigRm);
    }
    let session_name = m.session.as_ref().map(|s| s.name.clone()).filter(|n| !n.is_empty() && *n != m.expected_name);
    let pane = m.pane.as_deref().and_then(|id| b.panes.iter().find(|p| p.pane.pane_id == id));
    let worst = m.issues.iter().map(|i| i.severity).max();
    MemberView {
        id: m.id.0.clone(),
        fleet: m.id.fleet().to_string(),
        squadron: m.id.squadron().map(str::to_string),
        rank: m.role.as_str(),
        name: view::short_name(&m.id),
        expected_name: m.expected_name.clone(),
        session_name,
        status: status_key(m.status),
        status_word: theme::status_word(m.status),
        live: view::member_live(m),
        topic: topic(m),
        age: m.session.as_ref().map(|s| age_of(s, now)).unwrap_or_default(),
        ask: ask_view(m),
        reasons: m.reasons.iter().take(4).cloned().collect(),
        pane: pane.map(|p| p.pane.pane_id.clone()),
        pane_state: pane.map(|p| p.state.clone()),
        session_id: m.session.as_ref().map(|s| s.session_id.clone()),
        short_id: m.session.as_ref().and_then(|s| s.short_id.clone()),
        cwd: m.session.as_ref().map(|s| s.cwd.clone()).filter(|c| !c.is_empty()).or_else(|| m.cwd.clone()),
        effort: m.effort.clone(),
        crew: {
            let folds = view::folded_crew_ids(&m.crew, now, "");
            m.crew
                .iter()
                .map(|c| crew_view(c, now, m.session.as_ref().and_then(|s| meta.ctx.get(&crate::usage::crew_key(&s.session_id, &c.agent_id))), folds.contains(&c.agent_id)))
                .collect()
        },
        tasks: m.tasks.iter().map(task_view).collect(),
        copies: m.extra_rows.len(),
        issues: m.issues.iter().map(issue).collect(),
        worst: worst.map(severity_key),
        legacy: view::is_legacy(&m.issues.iter().collect::<Vec<_>>()),
        acts: open_acts(b, &target, &acts),
        model: ctx.map(|c| c.model.clone()),
        ctx_used: ctx.map(|c| c.used),
        ctx_window: ctx.map(|c| c.window),
        ctx_pct: ctx.map(|c| c.pct),
        tokens_out: ctx.map(|c| c.tokens_out),
        cost_usd: None,
    }
}

fn stow_view(b: &Bundle, s: &SessionInfo, now: f64) -> StowView {
    let issues = view::stowaway_issues(&b.snap, s);
    let target = Target::Stowaway(s.session_id.clone());
    let pane = crate::data::pane_for(Some(&s.session_id), &b.panes).map(|p| p.pane.pane_id.clone());
    StowView {
        session_id: s.session_id.clone(),
        short_id: s.short_id.clone(),
        name: if s.name.is_empty() { s.short_id.clone().unwrap_or_else(|| s.session_id.chars().take(8).collect()) } else { s.name.clone() },
        live: s.pid.is_some(),
        state: s.state.clone(),
        age: age_of(s, now),
        cwd: s.cwd.clone(),
        kind: s.kind.clone(),
        pane,
        fix: issues.iter().find_map(|i| i.fix.clone()),
        legacy: view::is_legacy(&issues),
        issues: issues.into_iter().map(issue).collect(),
        acts: open_acts(b, &target, &[Act::Open, Act::Rm, Act::Adopt]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures;

    fn demo_model() -> Model {
        let mut b = fixtures::demo();
        crate::data::mark_panes(&mut b);
        let ctx = fixtures::demo_ctx(&b.snap);
        build(&b, fixtures::NOW, &Meta { live: false, mode: "demo".into(), nimitz_version: Some("0.0.0".into()), ctx, usage: None, quick: Default::default() })
    }

    fn members(m: &Model) -> Vec<&MemberView> {
        let mut v = vec![];
        for f in &m.fleets {
            v.push(&f.admiral);
            for sq in &f.squadrons {
                v.push(&sq.commodore);
                v.extend(sq.ships.iter());
            }
        }
        v
    }

    #[test]
    fn every_fleet_rank_and_status_of_the_demo_is_there() {
        let m = demo_model();
        assert_eq!(m.schema, MODEL_VERSION);
        assert_eq!(m.fleets.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), ["MAIN", "FORGE", "LAB"]);
        let all = members(&m);
        for rank in ["admiral", "commodore", "ship"] {
            assert!(all.iter().any(|x| x.rank == rank), "no {rank}");
        }
        let mut b = fixtures::demo();
        crate::data::mark_panes(&mut b);
        let want: std::collections::BTreeSet<&str> = b.snap.fleets.iter().flat_map(|f| f.members()).map(|x| status_key(x.status)).collect();
        let got: std::collections::BTreeSet<&str> = all.iter().map(|x| x.status).collect();
        assert_eq!(want, got);
        // the demo covers every status but parked
        for s in ["needs_you", "busy", "idle", "stopped", "not_started", "unknown"] {
            assert!(got.contains(s), "the demo shows {s}: {got:?}");
        }
        // the status words are the TUI's own
        for x in &all {
            assert!(!x.status_word.is_empty());
        }
        assert_eq!(m.fleets[2].state, "elsewhere");
        assert!(!m.fleets[2].on_machine);
    }

    #[test]
    fn a_blocked_pane_needs_you_with_a_permission_ask() {
        let m = demo_model();
        let kits = members(&m).into_iter().find(|x| x.id == "MAIN/KITS").expect("the KITS commodore");
        assert_eq!(kits.status, "needs_you");
        let ask = kits.ask.as_ref().expect("an ask");
        assert_eq!(ask.kind, "permission");
        assert_eq!(kits.pane.as_deref(), Some("p3"));
        let pipe = members(&m).into_iter().find(|x| x.ask.as_ref().is_some_and(|a| a.kind == "question")).expect("a question");
        assert!(!pipe.ask.as_ref().unwrap().text.starts_with("question:"));
        assert_eq!(m.totals.needs_you, members(&m).iter().filter(|x| x.status == "needs_you").count());
        assert_eq!(m.fleets[0].state, "needs");
    }

    #[test]
    fn stowaways_issues_kb_and_totals() {
        let m = demo_model();
        let stow: Vec<&StowView> = m.fleets.iter().flat_map(|f| f.stowaways.iter()).chain(m.unassigned.iter()).collect();
        assert_eq!(stow.len(), fixtures::demo().snap.stowaways.len());
        assert!(stow.iter().any(|s| s.live) && stow.iter().any(|s| !s.live));
        assert!(stow.iter().any(|s| s.legacy), "the legacy lead");
        assert!(stow.iter().all(|s| s.fix.is_some()), "each demo stowaway has an issue with a fix");
        // dead stowaways can be removed, live ones adopted
        assert!(stow.iter().filter(|s| !s.live).all(|s| s.acts.contains(&"rm")));
        assert!(stow.iter().all(|s| s.acts.contains(&"adopt")));
        // every issue code once, worst first
        assert!(!m.issues.is_empty());
        let rank = |s: &str| match s {
            "error" => 2,
            "warn" => 1,
            _ => 0,
        };
        assert!(m.issues.windows(2).all(|w| rank(w[0].severity) >= rank(w[1].severity)));
        assert_eq!(m.totals.errors, m.issues.iter().filter(|i| i.severity == "error").count());
        assert_eq!(m.totals.fleets, 3);
        assert_eq!(m.fleets[0].kb.as_ref().map(|k| k.tone), Some("ok"));
        assert_eq!(m.fleets[1].kb.as_ref().map(|k| k.tone), Some("warn"));
        assert_eq!(m.fleets[2].kb.as_ref().map(|k| k.tone), Some("none"));
    }

    #[test]
    fn crew_tasks_acts_and_absent_phase_two_fields() {
        let m = demo_model();
        let all = members(&m);
        assert!(all.iter().any(|x| !x.crew.is_empty()));
        assert!(all.iter().flat_map(|x| x.crew.iter()).any(|c| c.work == "busy"));
        assert!(all.iter().any(|x| !x.tasks.is_empty()));
        // a live member can be stopped, a stopped one started
        assert!(all.iter().filter(|x| x.live).all(|x| x.acts.contains(&"stop")));
        assert!(all.iter().filter(|x| x.status == "stopped").all(|x| x.acts.contains(&"start")));
        // only a ship is removed from the config alone
        assert!(all.iter().filter(|x| x.rank != "ship").all(|x| !x.acts.contains(&"remove")));
        // a fleet elsewhere cannot be brought up here
        assert!(!m.fleets[2].acts.contains(&"up"));
        assert!(m.fleets[0].acts.contains(&"up"));
        let json = serde_json::to_value(&m).unwrap();
        // a live member carries its transcript's model and context; a stopped one none
        let live = all.iter().find(|x| x.live).unwrap();
        assert!(live.model.is_some() && live.ctx_pct.is_some() && live.ctx_window == Some(crate::usage::window_of(live.model.as_deref().unwrap(), 0)));
        assert!(all.iter().filter(|x| !x.live).all(|x| x.model.is_none() && x.ctx_pct.is_none()));
        for k in ["cost_usd", "tokens_in", "context_pct"] {
            assert!(json["fleets"][0]["admiral"].get(k).is_none(), "{k}: not collected, absent");
        }
        // no usage.json: the ring is still drawn, empty
        assert_eq!(json["usage"]["state"], "absent");
        assert_eq!(json["fleets"][0]["squadrons"][0]["commodore"]["rank"], "commodore");
    }

    #[test]
    fn the_model_is_pure() {
        assert_eq!(demo_model(), demo_model());
    }

    fn crew(id: &str, parent: Option<&str>, running: bool, age_s: f64, workflow: Option<&str>) -> Crew {
        Crew {
            agent_id: id.into(),
            parent_id: parent.map(String::from),
            label: id.into(),
            agent_type: Some("general-purpose".into()),
            description: Some(id.into()),
            teammate: false,
            running,
            failed: false,
            last_write: fixtures::NOW - age_s,
            workflow: workflow.map(String::from),
            workflow_name: None,
            phase: None,
        }
    }

    /// The crew the page folds into a member's `+N done` are the TUI's: done
    /// over 30 min ago, a nested crew with its parent, a running child keeps
    /// its old parent out, a Workflow run as one (one recent agent keeps the
    /// whole run out).
    #[test]
    fn crew_fold_as_the_tuis_plus_n_done() {
        let mut b = fixtures::demo();
        crate::data::mark_panes(&mut b);
        let h = 3600.0;
        let mut id = String::new();
        for f in &mut b.snap.fleets {
            for sq in &mut f.squadrons {
                for m in &mut sq.ships {
                    if m.crew.iter().any(|c| c.agent_id == "sa-1") {
                        m.crew.extend([
                            crew("recent", None, false, 600.0, None),
                            crew("old-a", None, false, 3.0 * h, None),
                            crew("old-a-kid", Some("old-a"), false, 4.0 * h, None),
                            crew("old-b", None, false, 5.0 * h, None),
                            crew("old-b-kid", Some("old-b"), true, 10.0, None),
                            crew("wf-old-1", None, false, 2.0 * h, Some("wf_old")),
                            crew("wf-old-2", None, false, 3.0 * h, Some("wf_old")),
                            crew("wf-mix-1", None, false, 2.0 * h, Some("wf_mix")),
                            crew("wf-mix-2", None, false, 60.0, Some("wf_mix")),
                        ]);
                        id = m.id.0.clone();
                    }
                }
            }
        }
        let model = build(&b, fixtures::NOW, &Meta { live: false, mode: "demo".into(), nimitz_version: None, ctx: HashMap::new(), usage: None, quick: Default::default() });
        let m = members(&model).into_iter().find(|x| x.id == id).expect("the ship");
        let folds: std::collections::BTreeSet<&str> = m.crew.iter().filter(|c| c.fold).map(|c| c.id.as_str()).collect();
        // sa-3 is the demo's own crew done 40 min ago
        assert_eq!(folds, ["old-a", "old-a-kid", "sa-3", "wf-old-1", "wf-old-2"].into(), "{folds:?}");
        // the TUI's count of `+N done` entries: old-a, sa-3 and the run wf_old
        let src = b.snap.fleets.iter().flat_map(crate::view::fleet_members).find(|x| x.id.0 == id).unwrap();
        assert_eq!(crate::view::folded_crew(&src.crew, fixtures::NOW, ""), 3);
        // every member of the demo: the page folds what the TUI folds
        for x in b.snap.fleets.iter().flat_map(crate::view::fleet_members) {
            let want = crate::view::folded_crew_ids(&x.crew, fixtures::NOW, "");
            let got: std::collections::HashSet<String> = members(&model).into_iter().find(|v| v.id == x.id.0).map(|v| v.crew.iter().filter(|c| c.fold).map(|c| c.id.clone()).collect()).unwrap_or_default();
            assert_eq!(got, want, "{}", x.id.0);
        }
    }
}
