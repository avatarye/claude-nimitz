//! Multiplexer adapters (contracts.md section 9). Owner: mux agent.
//! Only Herdr is built now; `None` is monitor-only.
use std::path::Path;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Caps {
    pub open: bool,
    pub focus: bool,
    pub type_text: bool,
    pub layout: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PaneRef {
    pub pane_id: String,
    pub tab_id: Option<String>,
    pub workspace_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pane {
    pub pane: PaneRef,
    pub session_id: Option<String>,
    pub title: String,
    pub cwd: String,
    /// the multiplexer's own state for the pane's agent (Herdr: working|blocked|done|idle|unknown)
    pub state: String,
    /// the session is read from the pane's `claude attach <job>` alone (no
    /// claim of Herdr's, one the foreground does not back, ignored, or one
    /// only the attach backs): typed into only while it runs exactly that attach
    /// (`runs_exact_attach`, read just before typing; R-24)
    pub inferred: bool,
}

/// One workspace of the multiplexer's shape (Herdr WorkspaceInfo).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShapeWorkspace {
    pub id: String,
    pub label: String,
    pub active_tab_id: String,
}

/// One tab of the shape (Herdr TabInfo).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShapeTab {
    pub id: String,
    pub workspace_id: String,
    pub label: String,
}

/// One pane of the shape: where it is, its folder, the agent Herdr sees in
/// it (`agents[]`: `agent_session.value` is the Claude session id) and what
/// runs in its foreground (`pane process-info`): `Some(argv)`, empty for an
/// idle shell; `None` when it could not be read (never typed into).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShapePane {
    pub pane: PaneRef,
    pub cwd: String,
    pub title: String,
    pub agent: Option<String>,
    /// the session the pane shows: Herdr's claim when its foreground backs
    /// it (`evidence::claim_backed`), else what the foreground runs
    /// (`evidence::session_of_unclaimed`; an unbacked claim is ignored)
    pub session_id: Option<String>,
    /// the multiplexer's own claim, backed or not (Herdr's hook names a pane
    /// by an inherited `HERDR_PANE_ID`); read only to tell the agent view
    /// from the attach it replaced (R-24): a claim no member owns on a
    /// pane inferred from its attach
    pub claimed: Option<String>,
    /// the multiplexer's state for the pane's agent (idle|working|blocked|done|unknown)
    pub state: String,
    pub foreground: Option<Vec<String>>,
    /// the pid of what runs in the foreground (`pane process-info`), when read
    pub foreground_pid: Option<i64>,
    /// `session_id` is read from the `claude attach <job>` alone (`Pane.inferred`)
    pub inferred: bool,
}

/// The whole shape at once (`herdr api snapshot` + `pane process-info` per
/// pane): what a restore matches members against.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shape {
    pub version: String,
    pub protocol: u64,
    pub workspaces: Vec<ShapeWorkspace>,
    pub tabs: Vec<ShapeTab>,
    pub panes: Vec<ShapePane>,
}

impl Shape {
    pub fn tab(&self, tab_id: &str) -> Option<&ShapeTab> {
        self.tabs.iter().find(|t| t.id == tab_id)
    }
    pub fn workspace(&self, ws_id: &str) -> Option<&ShapeWorkspace> {
        self.workspaces.iter().find(|w| w.id == ws_id)
    }
    /// The panes of a tab, in id order.
    pub fn panes_of(&self, tab_id: &str) -> Vec<&ShapePane> {
        let mut v: Vec<&ShapePane> = self.panes.iter().filter(|p| p.pane.tab_id.as_deref() == Some(tab_id)).collect();
        v.sort_by(|a, b| a.pane.pane_id.cmp(&b.pane.pane_id));
        v
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    /// a new tab in the workspace named here (created if missing)
    Tab { workspace: String, label: String },
    /// split next to an existing pane
    Split { next_to: PaneRef },
    /// a new workspace
    Workspace { label: String },
}

/// (tab label, command, cwd)
pub type TabPlan = (String, Vec<String>, std::path::PathBuf);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayoutPlan {
    /// workspace label -> [(tab label, command, cwd)]
    pub workspaces: Vec<(String, Vec<TabPlan>)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MuxError {
    Unsupported(&'static str),
    Failed(String),
    /// `focus` put the pane's workspace and tab in front, but focusing the
    /// pane itself failed (Herdr has not named it an agent yet: a pane that
    /// has just been opened). The pane is open and shown; not a failure of
    /// whatever opened it.
    Unfocused(String),
}

impl std::fmt::Display for MuxError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MuxError::Unsupported(what) => write!(f, "no multiplexer: {what} needs one (run inside Herdr)"),
            MuxError::Failed(m) => f.write_str(m),
            MuxError::Unfocused(m) => write!(f, "its pane is in front in its tab, but focusing it as an agent failed: {m}"),
        }
    }
}

pub trait Mux {
    fn name(&self) -> &'static str;
    fn caps(&self) -> Caps;
    fn panes(&self) -> Vec<Pane>;
    fn open(&self, cmd: &[String], cwd: &Path, place: Place) -> Result<PaneRef, MuxError>;
    fn focus(&self, pane: &PaneRef) -> Result<(), MuxError>;

    /// `focus` with no waiting for the pane to be an agent: one that shows
    /// one already (a jump, a pane that shows the session). `focus` waits a
    /// moment for a pane that has just been given its attach.
    fn focus_now(&self, pane: &PaneRef) -> Result<(), MuxError> {
        self.focus(pane)
    }
    fn type_text(&self, pane: &PaneRef, text: &str) -> Result<(), MuxError>;
    fn layout(&self, plan: &LayoutPlan) -> Result<Vec<PaneRef>, MuxError>;

    /// Does its server answer (one cheap read-only call)? None: this
    /// adapter cannot say.
    fn reachable(&self) -> Option<bool> {
        None
    }

    /// The pane of the tab `place` names (a `Place::Tab`, by its label in its
    /// workspace, loosely), if that tab is open: its shell pane (the first
    /// pane whose foreground is a shell), else its first pane. A tab can hold
    /// a split that runs another program (a Yazi pane): never that one. An
    /// adapter that cannot list tabs knows no tab.
    fn tab(&self, place: &Place) -> Option<PaneRef> {
        let _ = place;
        None
    }

    /// What runs in the foreground of a pane's terminal: the argv of the
    /// foreground process, or empty for an idle shell. `Err` when it cannot be
    /// read (then nothing is typed into the pane).
    fn foreground(&self, pane: &PaneRef) -> Result<Vec<String>, MuxError> {
        let _ = pane;
        Err(MuxError::Unsupported("reading a pane's foreground"))
    }

    /// Every process of a pane's foreground: argv and pid, when known (the
    /// default: what `foreground` reads, no pid).
    fn foreground_procs(&self, pane: &PaneRef) -> Result<Vec<(Vec<String>, Option<i64>)>, MuxError> {
        self.foreground(pane).map(|a| if a.is_empty() { vec![] } else { vec![(a, None)] })
    }

    /// Run a command line in a pane's shell (`herdr pane run`). Only
    /// `attach` and a restore call it, and only into a pane whose foreground
    /// is a shell.
    fn run_in(&self, pane: &PaneRef, cmd: &[String]) -> Result<(), MuxError> {
        let _ = (pane, cmd);
        Err(MuxError::Unsupported("running a command in a pane"))
    }

    /// The whole shape: workspaces, tabs, panes, each pane's agent session
    /// and, with `foregrounds`, its foreground argv (`herdr api snapshot`,
    /// then `pane process-info` per pane). A restore reads it once with the
    /// foregrounds, then matches members against it; the active set needs
    /// only where the sessions show.
    fn shape(&self, foregrounds: bool) -> Result<Shape, MuxError> {
        let _ = foregrounds;
        Err(MuxError::Unsupported("reading the shape"))
    }

    /// Give a tab its full label (`herdr tab rename`): a restore claims a
    /// legacy short tab (`COMMODORE`) or a new workspace's unlabelled root tab.
    fn rename_tab(&self, tab_id: &str, label: &str) -> Result<(), MuxError> {
        let _ = (tab_id, label);
        Err(MuxError::Unsupported("renaming a tab"))
    }

    /// Close a pane (`herdr pane close`): `nimitz close` takes the panes that
    /// show a member, and only one whose foreground is the member's attach.
    fn close_pane(&self, pane: &PaneRef) -> Result<(), MuxError> {
        let _ = pane;
        Err(MuxError::Unsupported("closing a pane"))
    }
}

/// Is this the argv of a shell sitting at its prompt (nothing in the
/// foreground but the shell itself)? One list, core's (the restore planner
/// judges panes with the same rule).
pub use nimitz_core::restore::is_shell;

/// What a member's tab shows now (restore-scenarios.md, decision 5).
#[derive(Clone, Debug, PartialEq)]
pub enum TabState {
    /// a pane shows the member's session, or runs its exact attach already
    Shown(PaneRef),
    /// the tab is there and its pane is a plain shell: claim it
    Shell(PaneRef),
    /// the tab is there but its pane runs something else (another agent, a
    /// copy, the agent view, yazi): never typed into
    Taken { pane: PaneRef, running: String },
    /// no tab for it yet
    Missing,
}

/// Find the member's tab: a pane showing `session_id` anywhere (R1), else the
/// pane that already runs `cmd` (`claude attach <job>`, visible while it
/// runs), else the tab `place` names by its full label, judged by what its
/// pane runs. `Err` when the pane's foreground cannot be read: nothing is
/// typed into a pane nimitz cannot see into (R2).
pub fn tab_state(mux: &dyn Mux, cmd: &[String], place: &Place, session_id: Option<&str>) -> Result<TabState, MuxError> {
    if let Some(p) = session_id.and_then(|sid| mux.panes().into_iter().find(|p| p.session_id.as_deref() == Some(sid))) {
        return Ok(TabState::Shown(p.pane));
    }
    let Some(pane) = mux.tab(place) else { return Ok(TabState::Missing) };
    let fg = mux.foreground(&pane)?;
    if is_shell(&fg) {
        return Ok(TabState::Shell(pane));
    }
    // the same attach, by its program name and arguments (`claude attach <job>`)
    let same = cmd.len() > 1 && fg.len() == cmd.len() && fg[1..] == cmd[1..] && program_name(&fg[0]) == program_name(&cmd[0]);
    if same {
        return Ok(TabState::Shown(pane));
    }
    Ok(TabState::Taken { pane, running: fg.join(" ") })
}

/// The first Claude Code on which `/exit` inside `claude attach` re-execs
/// the attach client in place as `claude agents`, the agent view (measured:
/// e2e `e2e_agent_view_re_execs_as_claude_agents`). Below it, or with the
/// version unknown, an attach pane is never typed into.
pub const ATTACH_EXEC_SINCE: &str = "2.1.293";

pub use nimitz_core::compat::claude_version_in;
use nimitz_core::compat::process_version_or_machine as claude_version;

/// What a pane known by its attach runs, read just before typing into it.
#[derive(Clone, Debug, PartialEq)]
pub enum AttachCheck {
    /// exactly `claude attach <job>`, on a Claude Code at or past `ATTACH_EXEC_SINCE`
    Exact,
    /// that attach, on an older Claude Code: `/exit` there does not re-exec
    Older(String),
    /// that attach, on a Claude Code whose version cannot be read
    Unknown,
    /// something else (the agent view, a shell command, nothing)
    Other,
}

impl AttachCheck {
    /// Why nothing is typed into `pane`, for anything but `Exact`.
    pub fn refusal(&self, pane: &str, job: &str) -> String {
        match self {
            AttachCheck::Exact => format!("its pane {pane} runs `claude attach {job}`"),
            AttachCheck::Older(v) => format!("its pane {pane} runs `claude attach {job}` on Claude Code {v}, older than {ATTACH_EXEC_SINCE} that nimitz types into safely; reattach it (ctrl-z, then nimitz open <id>)"),
            AttachCheck::Unknown => format!("its pane {pane} runs `claude attach {job}` on a Claude Code whose version nimitz cannot read, so it does not type there; reattach it on a Claude Code {ATTACH_EXEC_SINCE} or newer"),
            AttachCheck::Other => format!("its pane {pane} no longer runs `claude attach {job}` (the agent view, or something else)"),
        }
    }
}

/// Does `pane` run exactly `claude attach <job>` right now: every non-shell
/// process of its foreground is that attach, on a Claude Code at or past
/// `ATTACH_EXEC_SINCE`? Read just before typing into a pane known by its
/// attach alone (`Pane.inferred`): on `/exit` the attach client re-execs in
/// place as `claude agents` (R-24), so the argv tells the live attach from
/// the view. A launcher that does not exec, an older or unknown version, or
/// anything else in the foreground: no (`attach_check` says which). The job
/// is its short id; the argv may carry the full id it begins. A window
/// stays: text typed while the user's `/exit` is on its way reaches the view
/// (`typed_into_view` tells).
pub fn runs_exact_attach(mux: &dyn Mux, pane: &PaneRef, job: &str) -> bool {
    attach_check(mux, pane, job) == AttachCheck::Exact
}

/// `runs_exact_attach`, with why not: the worst of the foreground's
/// non-shell processes (something else, then an unknown, then an older version).
pub fn attach_check(mux: &dyn Mux, pane: &PaneRef, job: &str) -> AttachCheck {
    let Ok(procs) = mux.foreground_procs(pane) else { return AttachCheck::Other };
    let names_job = |a: &str| !job.is_empty() && (a == job || a.strip_prefix(job).is_some_and(|rest| rest.starts_with('-')));
    let one = |(fg, pid): &(Vec<String>, Option<i64>)| {
        if !(fg.len() == 3 && fg[1] == "attach" && names_job(&fg[2])) {
            return AttachCheck::Other;
        }
        match claude_version(&fg[0], *pid) {
            Some(v) if nimitz_core::compat::at_least(&v, ATTACH_EXEC_SINCE) => AttachCheck::Exact,
            Some(v) => AttachCheck::Older(v),
            None => AttachCheck::Unknown,
        }
    };
    let rank = |c: &AttachCheck| match c {
        AttachCheck::Other => 0,
        AttachCheck::Unknown => 1,
        AttachCheck::Older(_) => 2,
        AttachCheck::Exact => 3,
    };
    procs.iter().filter(|(a, _)| !is_shell(a)).map(one).min_by_key(rank).unwrap_or(AttachCheck::Other)
}

/// After typing into an attach pane: did the text reach the agent view
/// instead (its foreground runs `claude agents` now)? Read after a moment,
/// for the `/exit` that raced the typing.
pub fn typed_into_view(mux: &dyn Mux, pane: &PaneRef) -> bool {
    std::thread::sleep(std::time::Duration::from_millis(300));
    mux.foreground_procs(pane).is_ok_and(|ps| ps.iter().any(|(a, _)| a.get(1).map(String::as_str) == Some("agents")))
}

fn program_name(p: &str) -> String {
    std::path::Path::new(p).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.to_string())
}

/// How `attach` showed a member.
#[derive(Clone, Debug, PartialEq)]
pub enum Attached {
    /// a pane showed it already: focused, nothing ran
    Focused(PaneRef),
    /// its tab's shell pane was claimed: the attach ran there, then focused
    Claimed(PaneRef),
    /// a new tab was opened with the attach
    Opened(PaneRef),
}

#[derive(Clone, Debug, PartialEq)]
pub enum AttachError {
    /// the member's tab runs something else: nothing was typed (`tab.taken`)
    Taken { pane: PaneRef, running: String },
    Mux(MuxError),
}

impl std::fmt::Display for AttachError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AttachError::Taken { pane, running } => write!(f, "its tab's pane {} runs `{running}`, not a shell; nothing was typed into it", pane.pane_id),
            AttachError::Mux(e) => e.fmt(f),
        }
    }
}

impl From<MuxError> for AttachError {
    fn from(e: MuxError) -> Self {
        AttachError::Mux(e)
    }
}

/// Show a member in its tab: focus the pane that shows it (`TabState::Shown`),
/// run `cmd` (`claude attach <job>`) in its tab's shell pane (`Shell`), or
/// open the tab with `cmd` (`Missing`). A taken tab is an error and nothing is
/// typed (R2). The attach-a-lead step of `nimitz open`, `signal`, Admiralty's
/// `A` and a restore.
pub fn attach(mux: &dyn Mux, cmd: &[String], cwd: &Path, place: Place, session_id: Option<&str>) -> Result<Attached, AttachError> {
    match tab_state(mux, cmd, &place, session_id)? {
        TabState::Shown(p) => {
            shown(mux.focus_now(&p))?;
            Ok(Attached::Focused(p))
        }
        TabState::Shell(p) => {
            mux.run_in(&p, cmd)?;
            shown(mux.focus(&p))?;
            Ok(Attached::Claimed(p))
        }
        TabState::Taken { pane, running } => Err(AttachError::Taken { pane, running }),
        TabState::Missing => Ok(Attached::Opened(mux.open(cmd, cwd, place)?)),
    }
}

/// A focus of a pane that shows (or has just been given) the attach: a pane
/// left in front in its tab but not focused as an agent
/// (`MuxError::Unfocused`) is shown, which is all an attach needs.
fn shown(focused: Result<(), MuxError>) -> Result<(), MuxError> {
    match focused {
        Err(MuxError::Unfocused(_)) => Ok(()),
        r => r,
    }
}

pub mod fake;
pub mod herdr;
pub mod none;

/// Text that is safe to type into an agent's pane, and otherwise exactly what
/// the user typed: escape sequences (CSI, OSC, two-byte ESC) and every other
/// C0/C1 control and DEL removed; newlines, CRs and tabs become spaces
/// (Herdr's `agent prompt` has no paste mode, and a newline would submit
/// early). Spaces stay as typed, repeated or trailing.
pub fn strip_controls(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\u{1b}' => match it.next() {
                // CSI: parameters, then one final byte in @..~
                Some('[') => {
                    for d in it.by_ref() {
                        if ('@'..='~').contains(&d) {
                            break;
                        }
                    }
                }
                // OSC, DCS, PM, APC, SOS: up to BEL or ST (ESC \)
                Some(']') | Some('P') | Some('^') | Some('_') | Some('X') => {
                    while let Some(d) = it.next() {
                        if d == '\u{7}' || (d == '\u{1b}' && it.peek() == Some(&'\\')) {
                            if d == '\u{1b}' {
                                it.next();
                            }
                            break;
                        }
                    }
                }
                _ => {} // ESC + one char
            },
            '\n' | '\r' | '\t' => out.push(' '),
            c if c.is_control() => {} // other C0, DEL, C1 (incl. the 8-bit CSI)
            c => out.push(c),
        }
    }
    out
}

/// `strip_controls`, with runs of spaces collapsed and the ends trimmed: for
/// text built from words (a CLI's arguments), not for what a user typed.
pub fn sanitize_text(text: &str) -> String {
    let out = strip_controls(text);
    let mut collapsed = String::with_capacity(out.len());
    for w in out.split(' ').filter(|w| !w.is_empty()) {
        if !collapsed.is_empty() {
            collapsed.push(' ');
        }
        collapsed.push_str(w);
    }
    collapsed
}

/// The values `NIMITZ_MUX` may take.
pub const MUX_SETTINGS: [&str; 3] = ["auto", "herdr", "none"];

/// Is the `NIMITZ_MUX` value (if any) one we know?
pub fn valid_mux_setting(vars: &std::collections::HashMap<String, String>) -> Result<(), String> {
    match vars.get("NIMITZ_MUX").map(String::as_str) {
        None | Some("") => Ok(()),
        Some(v) if MUX_SETTINGS.contains(&v) => Ok(()),
        Some(v) => Err(format!("NIMITZ_MUX={v:?} is not a multiplexer setting; use one of: {}", MUX_SETTINGS.join(", "))),
    }
}

/// What to do when no multiplexer could open a pane: the cause, not a guess.
pub fn missing_mux_fix(vars: &std::collections::HashMap<String, String>) -> String {
    let herdr_env = vars.get("HERDR_ENV").map(String::as_str) == Some("1");
    match vars.get("NIMITZ_MUX").map(String::as_str) {
        Some("none") => "NIMITZ_MUX=none turns the multiplexer off: unset it, or set NIMITZ_MUX=auto".into(),
        _ if herdr_env && resolve_herdr_bin(vars).is_none() => {
            "HERDR_ENV=1 is set but no herdr binary was found: put herdr on PATH, or set NIMITZ_HERDR_BIN".into()
        }
        _ => "run nimitz inside Herdr (HERDR_ENV is not 1 here), or run nimitz status inside Herdr once so it records the server".into(),
    }
}

/// The waits of `focus` (ms): `NIMITZ_FOCUS_RETRY_MS`, a comma list (empty:
/// asked once), else `herdr::FOCUS_RETRY_MS`. Tests shorten it.
fn focus_retry_ms(vars: &std::collections::HashMap<String, String>) -> Vec<u64> {
    let Some(v) = vars.get("NIMITZ_FOCUS_RETRY_MS") else { return herdr::FOCUS_RETRY_MS.to_vec() };
    v.split(',').map(str::trim).filter(|x| !x.is_empty()).map(str::parse).collect::<Result<Vec<u64>, _>>().unwrap_or_else(|_| herdr::FOCUS_RETRY_MS.to_vec())
}

/// `NIMITZ_MUX` override, else Herdr when `HERDR_ENV=1` and a herdr binary
/// resolves (`NIMITZ_HERDR_BIN`, else PATH), else NoMux. Pure in `vars`. (The
/// user's own command outside Herdr passes `active::user_mux_vars`, which
/// names the recorded server with `NIMITZ_MUX=herdr`.)
pub fn detect(vars: &std::collections::HashMap<String, String>) -> Box<dyn Mux> {
    match vars.get("NIMITZ_MUX").map(String::as_str) {
        Some("none") => return Box::new(none::NoMux),
        Some("herdr") => {
            // explicit override: take the configured binary even if it does not resolve yet
            let bin = resolve_herdr_bin(vars).unwrap_or_else(|| "herdr".into());
            return Box::new(herdr::Herdr { bin, session: herdr_session(vars), socket: vars.get("NIMITZ_HERDR_SOCKET").filter(|s| !s.is_empty()).cloned(), claude_home: nimitz_core::env::Env::from_vars(vars).claude_home, focus_retry_ms: focus_retry_ms(vars) });
        }
        // `auto` (the default) and unset: detect. An unknown name: safest is no mux
        // (the CLI refuses it first with `valid_mux_setting`).
        Some("auto") | Some("") | None => {}
        Some(_) => return Box::new(none::NoMux),
    }
    if vars.get("HERDR_ENV").map(String::as_str) == Some("1") {
        if let Some(bin) = resolve_herdr_bin(vars) {
            return Box::new(herdr::Herdr { bin, session: herdr_session(vars), socket: vars.get("NIMITZ_HERDR_SOCKET").filter(|s| !s.is_empty()).cloned(), claude_home: nimitz_core::env::Env::from_vars(vars).claude_home, focus_retry_ms: focus_retry_ms(vars) });
        }
    }
    Box::new(none::NoMux)
}

/// `NIMITZ_HERDR_SESSION`: the named Herdr session every herdr call gets as
/// `--session` (a test server; the checklist), so a live pane's inherited
/// socket is never the one spoken to. None: Herdr's own resolution.
pub fn herdr_session(vars: &std::collections::HashMap<String, String>) -> Option<String> {
    vars.get("NIMITZ_HERDR_SESSION").filter(|s| !s.is_empty()).cloned()
}

/// `NIMITZ_HERDR_BIN` (checked as a path when it has a `/`, else searched on
/// PATH under that name); else `herdr` on PATH; else the binary Herdr names
/// in its own panes (`HERDR_BIN_PATH`); else where Herdr installs itself
/// (`~/.local/bin`; on a Mac also Homebrew's `/opt/homebrew/bin` and
/// `/usr/local/bin`). A process started outside Herdr (over ssh, by a
/// service) often has a PATH without `~/.local/bin`: without the last step
/// every herdr call failed there, and Admiralty's web GUI knew no pane.
pub fn resolve_herdr_bin(vars: &std::collections::HashMap<String, String>) -> Option<String> {
    let explicit = vars.get("NIMITZ_HERDR_BIN").filter(|n| !n.is_empty());
    let name = explicit.map(String::as_str).unwrap_or("herdr");
    if name.contains('/') || name.contains(std::path::MAIN_SEPARATOR) {
        return executable(std::path::Path::new(name)).then(|| name.to_string());
    }
    let path = vars.get("PATH").map(String::as_str).unwrap_or("");
    let file = nimitz_core::os::exe_name(name);
    let on_path = std::env::split_paths(path).filter(|d| !d.as_os_str().is_empty()).map(|d| d.join(&file)).find(|p| executable(p));
    // (after PATH: an inherited HERDR_BIN_PATH may name an older herdr)
    let herdrs_own = || vars.get("HERDR_BIN_PATH").filter(|b| !b.is_empty()).map(std::path::PathBuf::from).filter(|b| executable(b));
    // where an installer puts it; `NIMITZ_HERDR_INSTALL_DIRS` (a PATH-style
    // list, empty: none) replaces them, so a sandbox or test never finds
    // this machine's own Herdr
    let installed = || {
        let dirs: Vec<std::path::PathBuf> = match vars.get("NIMITZ_HERDR_INSTALL_DIRS") {
            Some(list) => std::env::split_paths(list).filter(|d| !d.as_os_str().is_empty()).collect(),
            None => {
                let home = vars.get("HOME").filter(|h| !h.is_empty()).map(|h| std::path::Path::new(h).join(".local").join("bin"));
                let mac = cfg!(target_os = "macos").then(|| [std::path::PathBuf::from("/opt/homebrew/bin"), std::path::PathBuf::from("/usr/local/bin")]).into_iter().flatten();
                home.into_iter().chain(mac).collect()
            }
        };
        dirs.into_iter().map(|d| d.join(&file)).find(|p| executable(p))
    };
    on_path.or_else(|| explicit.is_none().then(|| herdrs_own().or_else(installed)).flatten()).map(|p| p.to_string_lossy().into_owned())
}

/// Herdr's servers (`herdr session list --json`, Herdr 0.9), or None when
/// no herdr binary resolves or it cannot say (an older Herdr): unknown.
pub fn herdr_servers(vars: &std::collections::HashMap<String, String>) -> Option<Vec<nimitz_core::active::Server>> {
    let bin = resolve_herdr_bin(vars)?;
    // (it speaks to no server: none of an inherited pane env goes with it)
    let out = std::process::Command::new(&bin)
        .args(["session", "list", "--json"])
        .env_remove("HERDR_SESSION")
        .env_remove("HERDR_SOCKET_PATH")
        .env_remove("HERDR_CLIENT_SOCKET_PATH")
        .stdin(std::process::Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    parse_servers(&String::from_utf8_lossy(&out.stdout))
}

fn parse_servers(text: &str) -> Option<Vec<nimitz_core::active::Server>> {
    let v: serde_json::Value = serde_json::from_str(text.trim()).ok()?;
    let list = v.get("sessions")?.as_array()?;
    Some(
        list.iter()
            .filter_map(|s| {
                Some(nimitz_core::active::Server {
                    name: s.get("name")?.as_str()?.to_string(),
                    default: s.get("default").and_then(serde_json::Value::as_bool).unwrap_or(false),
                    running: s.get("running").and_then(serde_json::Value::as_bool).unwrap_or(false),
                    socket: s.get("socket_path").and_then(serde_json::Value::as_str).filter(|k| !k.is_empty()).map(String::from),
                })
            })
            .collect(),
    )
}

/// The Herdr server a command speaks to, with the record checked.
#[derive(Clone, Debug, Default)]
pub struct Resolved {
    /// the multiplexer settings to `detect` with
    pub vars: std::collections::HashMap<String, String>,
    /// the server `active.json` records, when Herdr says it is down (stopped,
    /// or its session deleted): the fleet's tabs died with it, so it is
    /// no guard (R-29) and a pane-making restore rebuilds elsewhere
    pub stale: Option<nimitz_core::active::HerdrIdentity>,
    /// the running server used instead of a down recorded one, for a command
    /// that takes its server from the record (a member's, or the user's
    /// outside Herdr)
    pub used: Option<nimitz_core::active::HerdrIdentity>,
    /// one line that says so, when a fallback was taken or none was found
    pub note: Option<String>,
}

/// The multiplexer settings for a command (`user`: the user's own, else a
/// member's), as `active::user_mux_vars` / `member_mux_vars` make them,
/// with the recorded Herdr server checked when it matters: only when the
/// command takes its server from the record, or the caller runs in another
/// Herdr session than the recorded one (where the R-29 guard would refuse).
/// Then the recorded server is asked one cheap thing, by its own name
/// (`Mux::reachable`); only when it does not answer does Herdr list its
/// servers (`herdr_servers`), to tell a server that is down (stopped, or
/// its session deleted) from one that failed otherwise. A recorded server
/// that is down is stale: a command that took it from the record uses the
/// running default server instead (else the one running server; else
/// none). A record whose server answers, or a Herdr that cannot say,
/// changes nothing.
pub fn resolve(env: &nimitz_core::env::Env, vars: &std::collections::HashMap<String, String>, user: bool) -> Resolved {
    use nimitz_core::active;
    let base = if user { active::user_mux_vars(env, vars) } else { active::member_mux_vars(env, vars) };
    let plain = Resolved { vars: base.clone(), ..Default::default() };
    let Some(rec) = active::load(env).and_then(|a| a.herdr).filter(|h| h.session.is_some() || h.socket.is_some()) else { return plain };
    let from_record = active::takes_record(vars, user);
    let elsewhere = active::herdr_identity(vars).is_some_and(|now| now.other_than(&rec));
    if !from_record && !elsewhere {
        return plain;
    }
    let probe = active::mux_vars_for(vars, Some(&active::Server { name: rec.session.clone().unwrap_or_default(), default: rec.session.is_none(), running: true, socket: rec.socket.clone() }));
    if detect(&probe).reachable() != Some(false) {
        return plain;
    }
    let Some(servers) = herdr_servers(vars) else { return plain };
    if !active::down(&rec, &servers) {
        return plain;
    }
    if !from_record {
        // the caller's own session runs; the recorded one is gone
        return Resolved { stale: Some(rec), ..plain };
    }
    let fb = active::fallback(&servers);
    let note = match fb {
        Some(s) => format!("the Herdr server active.json records ({}) is not running; this uses {}", rec.label(), s.identity().label()),
        None => format!("the Herdr server active.json records ({}) is not running, and no other Herdr server runs that nimitz can pick: no panes", rec.label()),
    };
    Resolved { vars: active::mux_vars_for(&base, fb), stale: Some(rec), used: fb.map(|s| s.identity()), note: Some(note) }
}

fn executable(p: &std::path::Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        p.metadata().map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0).unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        p.is_file()
    }
}

#[cfg(test)]
mod tests {
    /// Off PATH (a process started over ssh), herdr is still found: the
    /// binary Herdr names in its panes, else where Herdr installs itself.
    #[cfg(unix)]
    #[test]
    fn herdr_is_found_off_path_where_herdr_installs_itself() {
        use std::os::unix::fs::PermissionsExt;
        let td = std::env::temp_dir().join(format!("nimitz-mux-herdr-bin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&td);
        let home = td.join("home");
        let bin = home.join(".local").join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let herdr = bin.join("herdr");
        std::fs::write(&herdr, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&herdr, std::fs::Permissions::from_mode(0o755)).unwrap();
        let v = |pairs: &[(&str, &str)]| pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<std::collections::HashMap<_, _>>();
        let h = home.to_string_lossy().into_owned();
        let want = Some(herdr.to_string_lossy().into_owned());
        assert_eq!(super::resolve_herdr_bin(&v(&[("PATH", "/usr/bin:/bin"), ("HOME", &h)])), want, "~/.local/bin");
        assert_eq!(super::resolve_herdr_bin(&v(&[("PATH", "/usr/bin:/bin"), ("HERDR_BIN_PATH", want.as_deref().unwrap())])), want, "Herdr's own pane names it");
        // (a Mac with Homebrew's herdr finds that one)
        if !cfg!(target_os = "macos") {
            assert_eq!(super::resolve_herdr_bin(&v(&[("PATH", "/usr/bin:/bin")])), None, "no home, nothing on PATH");
        }
        // an explicit name stays the user's choice: no guessing past it
        assert_eq!(super::resolve_herdr_bin(&v(&[("PATH", "/usr/bin:/bin"), ("HOME", &h), ("NIMITZ_HERDR_BIN", "herdr-dev")])), None);
        let _ = std::fs::remove_dir_all(&td);
    }

    #[test]
    fn herdr_session_list_reads_as_servers() {
        // herdr 0.9.3 `session list --json`
        let text = r#"{"sessions":[{"default":true,"name":"default","running":true,"session_dir":"/h","socket_path":"/h/herdr.sock"},{"default":false,"name":"old","running":false,"session_dir":"/h/sessions/old","socket_path":"/h/sessions/old/herdr.sock"}]}"#;
        let s = super::parse_servers(text).unwrap();
        assert_eq!(s.len(), 2);
        assert!(s[0].default && s[0].running && s[0].socket.as_deref() == Some("/h/herdr.sock"));
        assert!(!s[1].default && !s[1].running && s[1].name == "old");
        assert_eq!(super::parse_servers("not json"), None);
        assert_eq!(super::parse_servers(r#"{"other":1}"#), None);
    }

    #[test]
    fn the_claude_version_is_read_from_either_install_path() {
        assert_eq!(claude_version_in("/home/u/.local/share/claude/versions/2.1.293").as_deref(), Some("2.1.293"));
        assert_eq!(claude_version_in("/home/u/.local/share/claude/versions/2.1.293/claude").as_deref(), Some("2.1.293"));
        assert_eq!(claude_version_in("/opt/tools/claude-code/2.1.288.1000/claude").as_deref(), Some("2.1.288.1000"));
        assert_eq!(claude_version_in("/opt/tools/claude-code/2.1.288.1000/other"), None);
        // an npm install: its package.json, when it is there (#13)
        assert_eq!(claude_version_in("/nowhere/node_modules/@anthropic-ai/claude-code/cli.js"), None);
        let td = std::env::temp_dir().join(format!("nimitz-mux-npm-{}", std::process::id()));
        let root = td.join("node_modules/@anthropic-ai/claude-code");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("package.json"), r#"{"name": "@anthropic-ai/claude-code", "version": "2.1.312"}"#).unwrap();
        assert_eq!(claude_version_in(root.join("cli.js").to_str().unwrap()).as_deref(), Some("2.1.312"));
        assert_eq!(claude_version_in(root.join("bin").join("claude.exe").to_str().unwrap()).as_deref(), Some("2.1.312"));
        let _ = std::fs::remove_dir_all(&td);
        assert_eq!(claude_version_in("/home/u/.local/bin/claude"), None);
        assert_eq!(claude_version_in("claude"), None);
        // the build component compares componentwise
        assert!(nimitz_core::compat::at_least("2.1.294.1000", ATTACH_EXEC_SINCE));
        assert!(nimitz_core::compat::at_least("2.1.293.1", ATTACH_EXEC_SINCE));
        assert!(!nimitz_core::compat::at_least("2.1.288.1000", ATTACH_EXEC_SINCE));
    }

    /// A process's executable: `/proc/<pid>/exe` on Linux, `proc_pidpath` on macOS.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn the_executable_of_a_pid_is_read_on_this_os() {
        use nimitz_core::compat::exe_of;
        let me = std::env::current_exe().unwrap();
        let got = exe_of(std::process::id() as i64).expect("this process's executable");
        assert_eq!(std::fs::canonicalize(&got).unwrap(), std::fs::canonicalize(&me).unwrap());
    }

    use super::*;
    use std::collections::HashMap;

    /// (never this machine's own Herdr: no install folders unless a test names them)
    fn vars(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        let mut v: HashMap<String, String> = pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        v.entry("NIMITZ_HERDR_INSTALL_DIRS".into()).or_default();
        v
    }

    fn fake_bin_dir() -> tempdir::TempDir {
        let d = tempdir::TempDir::new();
        std::fs::write(d.path().join(nimitz_core::os::exe_name("herdr")), "#!/bin/sh\nexit 0\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(d.path().join("herdr"), std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        d
    }

    // minimal temp dir without a dev-dependency
    mod tempdir {
        pub struct TempDir(std::path::PathBuf);
        impl TempDir {
            pub fn new() -> Self {
                static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
                let p = std::env::temp_dir().join(format!(
                    "nimitz-mux-test-{}-{}",
                    std::process::id(),
                    N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                ));
                std::fs::create_dir_all(&p).unwrap();
                TempDir(p)
            }
            pub fn path(&self) -> &std::path::Path {
                &self.0
            }
        }
        impl Drop for TempDir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
    }

    #[test]
    fn detect_override_none_wins_over_herdr_env() {
        let d = fake_bin_dir();
        let v = vars(&[("NIMITZ_MUX", "none"), ("HERDR_ENV", "1"), ("PATH", d.path().to_str().unwrap())]);
        assert_eq!(detect(&v).name(), "none");
    }

    #[test]
    fn detect_override_herdr_without_env() {
        let v = vars(&[("NIMITZ_MUX", "herdr")]);
        let m = detect(&v);
        assert_eq!(m.name(), "herdr");
        assert!(m.caps().open && m.caps().focus && m.caps().type_text && m.caps().layout);
    }

    #[test]
    fn a_named_herdr_session_goes_on_every_call() {
        assert_eq!(herdr_session(&vars(&[("NIMITZ_HERDR_SESSION", "nimitz-e2e")])), Some("nimitz-e2e".into()));
        assert_eq!(herdr_session(&vars(&[("NIMITZ_HERDR_SESSION", "")])), None);
        assert_eq!(herdr::Herdr { bin: "herdr".into(), session: Some("nimitz-e2e".into()), socket: None, claude_home: "/x".into(), focus_retry_ms: vec![] }.argv(&["api", "snapshot"]), ["--session", "nimitz-e2e", "api", "snapshot"]);
        assert_eq!(herdr::Herdr { bin: "herdr".into(), session: None, socket: None, claude_home: "/x".into(), focus_retry_ms: vec![] }.argv(&["api", "snapshot"]), ["api", "snapshot"]);
    }

    #[test]
    fn sanitize_strips_controls_and_escapes() {
        assert_eq!(sanitize_text("x\u{3}\u{1b}[A\nsecond line"), "x second line");
        assert_eq!(sanitize_text("a\u{1b}]0;title\u{7}b\u{1b}]2;t\u{1b}\\c"), "abc");
        assert_eq!(sanitize_text("\u{9b}31m red\u{7f}\u{1b}c ok\t\r\n end  "), "31m red ok end");
        assert_eq!(sanitize_text("plain text, kept: [MAIN.ARGOS]-SHIP"), "plain text, kept: [MAIN.ARGOS]-SHIP");
        assert_eq!(sanitize_text("\u{1b}[31m"), "");
        assert_eq!(strip_controls("a  b \u{1b}[31mc\u{7}  "), "a  b c  ", "spaces as typed, controls gone");
    }

    #[test]
    fn detect_auto_is_detection() {
        let d = fake_bin_dir();
        let v = vars(&[("NIMITZ_MUX", "auto"), ("HERDR_ENV", "1"), ("PATH", d.path().to_str().unwrap())]);
        assert_eq!(detect(&v).name(), "herdr");
        assert!(valid_mux_setting(&v).is_ok());
        assert!(valid_mux_setting(&vars(&[("NIMITZ_MUX", "tmux")])).unwrap_err().contains("auto, herdr, none"));
    }

    #[test]
    fn the_fix_names_what_is_missing() {
        assert!(missing_mux_fix(&vars(&[("NIMITZ_MUX", "none"), ("HERDR_ENV", "1")])).contains("NIMITZ_MUX=none"));
        assert!(missing_mux_fix(&vars(&[("HERDR_ENV", "1"), ("PATH", "/nonexistent-dir-nimitz")])).contains("no herdr binary"));
        assert!(missing_mux_fix(&vars(&[])).contains("HERDR_ENV is not 1"));
    }

    #[test]
    fn detect_unknown_override_is_none() {
        let v = vars(&[("NIMITZ_MUX", "tmux"), ("HERDR_ENV", "1")]);
        assert_eq!(detect(&v).name(), "none");
    }

    #[test]
    fn detect_herdr_env_with_binary_on_path() {
        let d = fake_bin_dir();
        let v = vars(&[("HERDR_ENV", "1"), ("PATH", d.path().to_str().unwrap())]);
        assert_eq!(detect(&v).name(), "herdr");
    }

    #[test]
    fn detect_herdr_env_without_binary_is_none() {
        let v = vars(&[("HERDR_ENV", "1"), ("PATH", "/nonexistent-dir-nimitz")]);
        assert_eq!(detect(&v).name(), "none");
    }

    #[test]
    fn detect_no_env_is_none() {
        let d = fake_bin_dir();
        let v = vars(&[("PATH", d.path().to_str().unwrap())]);
        assert_eq!(detect(&v).name(), "none");
    }

    #[test]
    fn detect_nimitz_herdr_bin_path_override() {
        let d = fake_bin_dir();
        let bin = d.path().join(nimitz_core::os::exe_name("herdr"));
        let v = vars(&[("HERDR_ENV", "1"), ("NIMITZ_HERDR_BIN", bin.to_str().unwrap()), ("PATH", "")]);
        assert_eq!(detect(&v).name(), "herdr");
        let v = vars(&[("HERDR_ENV", "1"), ("NIMITZ_HERDR_BIN", "/nonexistent/herdr"), ("PATH", "")]);
        assert_eq!(detect(&v).name(), "none");
    }
}
