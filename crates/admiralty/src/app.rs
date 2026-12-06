//! App state and keys. No terminal here: the run loop feeds keys and data in
//! and carries out the `Effect`s that come back, so tests drive `App` directly.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use nimitz_core::{Id, Issue, Member, Outcome, Role, Severity, Status};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::style::Style;

use crate::actions::{self, Act, Ctx, MessagePlan, Pending, Target};
use crate::data::Bundle;
use crate::forms::{Form, FormKey};
use crate::theme::{bold, mono, st, Icons, ASCII, NERD};
use crate::view::{all_issues, build_nodes, flatten, FleetState, Kind, Row, Section, View};

/// One line of the `!` list.
#[derive(Clone, Debug)]
pub struct NeedItem {
    pub row_id: String,
    pub name: String,
    pub age: String,
    pub text: String,
}

#[derive(Clone, Debug)]
pub enum MenuAction {
    Act(Act),
    NewFleet,
    NewSquadron(String),
    NewShip(String, String),
    EditShip(Id),
    EditFleet(String),
    EditSquadron(Id),
    MachineRm(String),
    /// adopt this session as this identity (from a `legacy` issue's fix)
    AdoptAs(String, String),
    /// `m`: type a message into the member's pane
    Message,
}

#[derive(Clone, Debug)]
pub struct MenuItem {
    pub key: char,
    pub label: String,
    pub enabled: Result<(), String>,
    pub action: MenuAction,
}

impl MenuItem {
    /// The key that runs it from the list: its own (`a`, `A`, `u`, `D`, `m`),
    /// else `x` and its menu key.
    pub fn main_key(&self) -> String {
        match &self.action {
            MenuAction::Act(a) => a.main_key(),
            MenuAction::Message => "m".into(),
            _ => format!("x {}", self.key),
        }
    }
}

/// Rows of a member's output, as the message panel draws them.
pub type OutputRows = std::rc::Rc<Vec<ratatui::text::Line<'static>>>;

pub enum Modal {
    Help { scroll: usize },
    /// `f`: which fleet states are shown
    FleetFilter { sel: usize },
    Needs { items: Vec<NeedItem>, sel: usize },
    /// `i`: every issue, worst first
    Issues { sel: usize },
    /// `detail`: the row's detail panel sits beside the list (`x`, not `c`)
    Menu { title: String, items: Vec<MenuItem>, sel: usize, detail: bool },
    Confirm(Pending),
    /// `output`: the member's last output, shown above the box when it has
    /// one; `back`: rows scrolled up from its end
    Message { plan: MessagePlan, text: String, output: Option<String>, back: usize },
    Form(Box<Form>),
    /// `space`: find a member or stowaway in every fleet
    Finder(Box<crate::finder::Finder>),
}

pub enum Effect {
    Quit,
    Refresh,
    /// open the plan's panes, then apply it on a worker thread
    Run(Pending),
    /// edit the focused form field in `$EDITOR`
    Editor,
    /// `M`: the terminal's mouse capture on or off
    Mouse(bool),
}

pub struct Toast {
    pub msg: String,
    pub style: Style,
    pub at: Instant,
}

/// What sticks between runs.
#[derive(serde::Serialize, serde::Deserialize, Default, PartialEq, Clone, Debug)]
pub struct Saved {
    /// the file's format (`nimitz_core::formats`, `admiralty-ui`; absent = 1)
    #[serde(default = "first_format")]
    pub format: u32,
    pub expanded: HashMap<String, bool>,
    pub filter: String,
    pub fleet_states: Vec<bool>,
    pub flagged_only: bool,
    pub show_stowaways: bool,
    // `split` (the side or bottom detail pane before 0.3.1) is no longer kept;
    // a saved state that has it still loads (unknown fields are ignored)
    /// the fleet tab shown (a fleet id, or view::UNASSIGNED)
    #[serde(default)]
    pub tab: Option<String>,
    /// status motion on (`v` turns it off; `NIMITZ_NO_ANIM=1` or `NO_COLOR` keep it off)
    #[serde(default = "on")]
    pub anim: bool,
    /// the finder's toggles (format 2, #14)
    #[serde(default)]
    pub finder: crate::finder::Toggles,
    /// the quick switch slots, by key (`1` .. `9`, `0`): a member's path
    #[serde(default)]
    pub quick: BTreeMap<String, String>,
}

/// The ten quick switch keys, in the order the list shows them.
pub const QUICK_KEYS: [char; 10] = ['1', '2', '3', '4', '5', '6', '7', '8', '9', '0'];

/// A saved state file this Admiralty reads (`None`: none there, it does not
/// read, or a newer Admiralty wrote it).
fn read_saved(path: &std::path::Path) -> Option<Saved> {
    let bytes = std::fs::read(path).ok()?;
    nimitz_core::formats::artifact("admiralty-ui").is_some_and(|a| a.guard_file(path, &bytes).is_ok()).then_some(())?;
    serde_json::from_slice(&bytes).ok()
}

/// The quick switch slots in a saved state file (`None`: none there, it
/// does not read, or a newer Admiralty wrote it).
pub fn read_quick(path: &std::path::Path) -> Option<BTreeMap<String, String>> {
    read_saved(path).map(|s| s.quick)
}

/// Put a member in one quick switch slot of a saved state file, or empty
/// the slot (`None`), keeping the rest of the file; the member leaves any
/// other slot. The web GUI shares the TUI's slots this way. A file a newer
/// Admiralty wrote, or one that does not read, is left alone. Returns the
/// slots now.
pub fn write_quick(path: &std::path::Path, slot: char, member: Option<&str>) -> Result<BTreeMap<String, String>, String> {
    if !QUICK_KEYS.contains(&slot) {
        return Err(format!("no quick switch slot {slot:?} (1 to 9, 0)"));
    }
    let mut v: serde_json::Value = match std::fs::read(path) {
        Ok(bytes) => {
            if !nimitz_core::formats::artifact("admiralty-ui").is_some_and(|a| a.guard_file(path, &bytes).is_ok()) {
                return Err(format!("{} is not this Admiralty's to write", path.display()));
            }
            serde_json::from_slice::<Saved>(&bytes).map_err(|e| format!("{} does not read: {e}", path.display()))?;
            serde_json::from_slice(&bytes).map_err(|e| e.to_string())?
        }
        // none yet: the TUI's own defaults, so the TUI reads it as its own
        Err(_) => serde_json::to_value(Saved::fresh()).map_err(|e| e.to_string())?,
    };
    let mut quick: BTreeMap<String, String> = serde_json::from_value(v["quick"].take()).unwrap_or_default();
    if let Some(m) = member {
        quick.retain(|_, p| p != m);
        quick.insert(slot.to_string(), m.to_string());
    } else {
        quick.remove(&slot.to_string());
    }
    v["quick"] = serde_json::to_value(&quick).map_err(|e| e.to_string())?;
    let bytes = serde_json::to_vec_pretty(&v).map_err(|e| e.to_string())?;
    actions::write_atomic(path, &bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(quick)
}

/// The slot a digit key names (`1` the first, `0` the tenth).
pub fn quick_slot(c: char) -> usize {
    QUICK_KEYS.iter().position(|k| *k == c).unwrap_or(0)
}

fn state_mtime(path: &std::path::Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(path).ok()?.modified().ok()
}

impl Saved {
    /// A new App's sticky state (what `App::new` starts from).
    pub fn fresh() -> Saved {
        Saved {
            format: nimitz_core::formats::current("admiralty-ui"),
            fleet_states: vec![true; 7],
            show_stowaways: true,
            anim: true,
            ..Default::default()
        }
    }
}

fn on() -> bool {
    true
}

fn first_format() -> u32 {
    1
}

/// Pasted text as one line: every line break a space (a newline typed into a
/// pane would submit early; a one-line field has no place for it).
pub fn one_line(text: &str) -> String {
    text.replace("\r\n", " ").replace(['\n', '\r'], " ")
}

/// A local date and time to the minute: the clock at the right of the
/// second status row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wall {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
}

impl Wall {
    /// The machine's local time now (`None`: the C library cannot say).
    #[cfg(unix)]
    pub fn now() -> Option<Wall> {
        // SAFETY: localtime_r fills the tm it is given from the time it is
        // given, and returns null when it cannot
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        let t = unsafe { libc::time(std::ptr::null_mut()) };
        if unsafe { libc::localtime_r(&t, &mut tm) }.is_null() {
            return None;
        }
        Some(Wall { year: tm.tm_year + 1900, month: (tm.tm_mon + 1) as u8, day: tm.tm_mday as u8, hour: tm.tm_hour as u8, minute: tm.tm_min as u8 })
    }

    /// The machine's local time now.
    #[cfg(windows)]
    pub fn now() -> Option<Wall> {
        // SAFETY: GetLocalTime fills the SYSTEMTIME it is given
        let mut st: windows_sys::Win32::Foundation::SYSTEMTIME = unsafe { std::mem::zeroed() };
        unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut st) };
        Some(Wall { year: st.wYear as i32, month: st.wMonth as u8, day: st.wDay as u8, hour: st.wHour as u8, minute: st.wMinute as u8 })
    }

    /// `2026-10-14 15:42`
    pub fn full(&self) -> String {
        format!("{:04}-{:02}-{:02} {:02}:{:02}", self.year, self.month, self.day, self.hour, self.minute)
    }

    /// `10-14 15:42`
    pub fn short(&self) -> String {
        format!("{:02}-{:02} {:02}:{:02}", self.month, self.day, self.hour, self.minute)
    }

    /// `15:42`
    pub fn time(&self) -> String {
        format!("{:02}:{:02}", self.hour, self.minute)
    }
}

pub struct App {
    /// the rows the last draw put on screen (`None` before the first draw):
    /// the animation ticks only for an animated row among them
    pub shown_rows: Option<Vec<usize>>,
    /// the user's choice: status motion on (`v`; saved)
    pub anim: bool,
    /// the live loop runs the motion (`run::run` sets it; tests and `dump` never do)
    pub anim_live: bool,
    /// the environment keeps the motion off (`NIMITZ_NO_ANIM=1`, `NO_COLOR`)
    pub anim_env_off: bool,
    /// the animation frame, advanced only by the live loop
    pub anim_frame: u64,
    /// each squadron's status rank (theme order), to see one get worse
    sq_rank: HashMap<String, u8>,
    /// squadrons whose status got worse, and the frame it happened
    sq_flash: HashMap<String, u64>,
    /// rows and columns at the bottom and the right that the terminal never
    /// shows: Herdr's plugin overlay sizes the terminal to the whole tab and
    /// draws its border inside it (`ADMIRALTY_INSET`, set by the plugin's
    /// watch.sh); nothing is drawn there
    pub inset: (u16, u16),
    pub ctx: Ctx,
    /// the env `ctx.mux` is resolved from, the recorded Herdr server it was
    /// resolved against, and when (`follow_herdr`): live Admiralty only
    pub herdr_follow: Option<(HashMap<String, String>, Option<nimitz_core::active::HerdrIdentity>, Instant)>,
    pub bundle: Option<Bundle>,
    pub rows: Vec<Row>,
    pub cursor: usize,
    /// first visible line of the frame list
    pub scroll: usize,
    pub expanded: HashMap<String, bool>,
    pub filter: String,
    pub editing_filter: bool,
    pub show_stowaways: bool,
    pub flagged_only: bool,
    pub fleet_states: [bool; 7],
    /// the finder's toggles, as the user left them (kept)
    pub finder: crate::finder::Toggles,
    /// the fleet tab shown (a fleet id, or view::UNASSIGNED); fixed up on each rebuild
    pub tab: Option<String>,
    pub modal: Option<Modal>,
    pub toast: Option<Toast>,
    pub icons: &'static Icons,
    /// fixtures: a frozen clock so ages never move
    pub fixed_now: Option<f64>,
    /// fixtures: the local date and time the status row shows, frozen
    pub fixed_wall: Option<Wall>,
    /// the version of the `nimitz` Admiralty runs (`nimitz --version`, read
    /// once off the UI thread: `read_nimitz_version`); `None` until it is
    /// read, `?` when the binary does not answer
    pub nimitz_version: std::sync::Arc<std::sync::Mutex<Option<String>>>,
    /// how often the live loop refreshes (`--interval`; the status row shows it)
    pub interval: std::time::Duration,
    pub state_path: Option<PathBuf>,
    /// an action running on the worker thread
    pub busy: Option<String>,
    /// lines the actions menu's detail panel is scrolled down (ctrl-e /
    /// ctrl-y, PgDn / PgUp); 0 on a new row and each time the menu opens
    pub detail_scroll: usize,
    /// the scrolling popup as last drawn: the most rows it scrolls, the rows
    /// it shows
    pub panel_rows: std::cell::Cell<(usize, usize)>,
    /// what the last draw put where (`crate::mouse`)
    pub hits: std::cell::RefCell<crate::mouse::Hits>,
    /// mouse capture on (`ADMIRALTY_MOUSE=0` starts it off; `M` turns it over;
    /// off, the terminal's own drag-to-select works)
    pub mouse: bool,
    /// the last click, for a double click
    pub(crate) last_click: Option<(crate::mouse::Spot, Instant)>,
    /// the click being handled was queued behind other input: it makes no
    /// double click
    pub mouse_burst: bool,
    /// the message panel's output as rows, kept for its (text, width): wrapped
    /// once, not on every draw
    output_cache: std::cell::RefCell<Option<((u64, usize), OutputRows)>>,
    /// `view::tabs` of the bundle, made once per refresh: it resolves folders
    /// on disk for every stowaway, too slow for every draw
    tab_list: Vec<String>,
    detail_for: Option<String>,
    pub page: usize,
    last_g: Option<Instant>,
    last_saved: Option<Saved>,
    /// the state file is not this Admiralty's to write: a newer one wrote it
    /// (its `format`), or it does not read; it is left as it is
    state_kept: bool,
    /// when the state file last changed as this app saw it: a later change
    /// is another writer's (the web GUI's quick switch), read in by `sync_quick`
    state_seen: Option<std::time::SystemTime>,
    /// the quick switch slots (`QUICK_KEYS` order): a member each, or none (kept)
    pub quick: [Option<Id>; 10],
    /// `#` was pressed on this member: the next key picks its slot
    pub marking: Option<Id>,
}

/// A row's name where its context is missing (a toast): a
/// member's full expected name (`[F.SQ]-NAME`; the row may show its own part,
/// or a drifted session's name), else the row's own name.
fn full_name(r: &Row) -> String {
    match (&r.node.member, r.node.kind) {
        (Some(id), Kind::Member(_)) => id.name(),
        _ => r.node.name.clone(),
    }
}

/// A row by its path, as the bars and the `x` panel name it (`MAIN`,
/// `MAIN/ARGOS`, `MAIN/ARGOS/BOLT`); a row with none by its name.
fn path_name(r: &Row) -> String {
    match (&r.node.member, r.node.kind) {
        (Some(id), Kind::Member(_) | Kind::FleetBand | Kind::SquadronBand) => id.0.clone(),
        _ => r.node.name.clone(),
    }
}

/// Lines PgDn / PgUp scroll the detail under the actions menu.
const DETAIL_PAGE: usize = 5;

/// The keys, in sections (the help panel draws them in this order).
pub const HELP: &[(&str, &[(&str, &str)])] = &[
    (
        "Move",
        &[
            ("tab / shift-tab", "next / previous fleet tab (each fleet, then unassigned stowaways)"),
            ("alt-1 - 0", "fleet tab N (ctrl too, outside Herdr)"),
            ("j / k", "down / up"),
            ("h / l", "fold or go to parent / unfold or go to first child"),
            ("gg / G", "top / bottom"),
            ("ctrl-d / ctrl-u", "half page down / up"),
            ("J / K", "next / previous row with a pane"),
            ("z", "fold / unfold; on a member with crew done over 30 min ago: show / hide them (+N done)"),
        ],
    ),
    (
        "Find",
        &[
            ("space", "find a member or stowaway in every fleet by its path, name or status (fuzzy, as fzf; all terms must match); enter puts the cursor on it, ctrl-o jumps to its pane"),
            ("  in the finder", "ctrl-a only rows with a pane (on at first) / ctrl-t match the topic too / ctrl-s hide stowaways / ctrl-f this fleet only / ctrl-l ships only; the header shows each and what it hides; kept"),
            ("/  n / N", "filter by name, in every fleet; next / previous match"),
            ("!", "everything waiting on you (enter: its row; ctrl-o: its pane)"),
            ("i", "every issue, with its fix command (enter: its row; ctrl-o: its pane)"),
            ("f / F", "filter squadrons by state / flagged rows only"),
            ("I", "show / hide stowaways"),
        ],
    ),
    (
        "Quick switch",
        &[
            ("1 - 0", "quick switch: jump to the pane of the member in that slot (a click on the slot too)"),
            ("# then 1 - 0", "put the selected member in that quick switch slot (# then backspace: take it out)"),
        ],
    ),
    (
        "Act on the selected row",
        &[
            ("enter", "jump to the row's pane; a member with none: a pane for it (nimitz open <id>, confirms); else fold / unfold"),
            ("a", "start it: nimitz start <id> (confirms)"),
            ("u", "up: start everything this fleet runs here, parked ships too (nimitz start F/... --parked; confirms)"),
            ("A", "a pane for it, focused: nimitz open <id> (one that shows it: jump there)"),
            ("x", "actions: start, open, stop, relaunch (restart), sweep, rm, adopt, remove, message; on a fleet: up, R bring the fleet back, layout, machines; the row's detail beside them (ctrl-e / ctrl-y or PgDn / PgUp scroll it)"),
            ("m", "message: its last output, then a box typed into its pane (nimitz signal <id> <text>)"),
            ("y", "yank the session id (in i: the fix command)"),
        ],
    ),
    (
        "Configure",
        &[
            ("c / e / D", "create fleet, squadron, ship / edit it / remove from config (a fleet or squadron with everything in it: nimitz fleet rm F/...; confirms)"),
        ],
    ),
    (
        "General",
        &[
            ("v", "status motion on / off (spinners for busy, a pulse for needs you; saved; NIMITZ_NO_ANIM=1 or NO_COLOR keep it off)"),
            ("R", "refresh now"),
            ("M", "mouse on / off (off, the terminal selects text again; on, shift-drag does in most terminals; ADMIRALTY_MOUSE=0 starts it off)"),
            ("mouse", "click selects, double-click is enter; a fold marker folds; a fleet tab shows it; the wheel scrolls. In a popup: click an entry, double-click it, wheel; a click outside closes what esc closes safely (never a confirm or a form); only y or enter runs a plan"),
            ("esc", "close what is open (a dialog, the / name filter); with nothing open and nothing running, quit"),
            ("? / q", "these keys (? or esc closes them) / quit"),
        ],
    ),
];

/// Every key in the help, its sections flattened.
pub fn help_keys() -> Vec<(&'static str, &'static str)> {
    HELP.iter().flat_map(|(_, keys)| keys.iter().copied()).collect()
}

impl App {
    /// Read the `nimitz` binary's version once, on a thread of its own (the
    /// status row shows it when it is there; a binary that does not answer,
    /// or not within 5 s, leaves it unknown: `?`).
    pub fn read_nimitz_version(&self) {
        let slot = self.nimitz_version.clone();
        let late = self.nimitz_version.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(5));
            if let Ok(mut s) = late.lock() {
                s.get_or_insert_with(|| "?".to_string());
            }
        });
        std::thread::spawn(move || {
            let bin = crate::actions::nimitz_bin();
            let out = std::process::Command::new(&bin).arg("--version").stdin(std::process::Stdio::null()).output();
            // `nimitz 0.7.3`; `?` when it does not answer so
            let text = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
            let v = text.split_whitespace().nth(1).unwrap_or("?");
            if let Ok(mut s) = slot.lock() {
                *s = Some(v.to_string());
            }
        });
    }

    pub fn new(ctx: Ctx, state_path: Option<PathBuf>, ascii: bool) -> App {
        let mut app = App {
            ctx,
            herdr_follow: None,
            bundle: None,
            anim: true,
            anim_live: false,
            anim_env_off: false,
            anim_frame: 0,
            sq_rank: HashMap::new(),
            sq_flash: HashMap::new(),
            inset: (0, 0),
            shown_rows: None,
            rows: vec![],
            cursor: 0,
            scroll: 0,
            expanded: HashMap::new(),
            filter: String::new(),
            editing_filter: false,
            show_stowaways: true,
            flagged_only: false,
            fleet_states: [true; 7],
            finder: crate::finder::Toggles::default(),
            tab: None,
            modal: None,
            toast: None,
            icons: if ascii { &ASCII } else { &NERD },
            fixed_now: None,
            fixed_wall: None,
            nimitz_version: Default::default(),
            interval: std::time::Duration::from_secs(2),
            state_path,
            busy: None,
            detail_scroll: 0,
            panel_rows: Default::default(),
            hits: Default::default(),
            mouse: true,
            last_click: None,
            mouse_burst: false,
            output_cache: Default::default(),
            tab_list: vec![],
            detail_for: None,
            page: 20,
            last_g: None,
            last_saved: None,
            state_kept: false,
            state_seen: None,
            quick: Default::default(),
            marking: None,
        };
        app.restore();
        app
    }

    pub fn now(&self) -> f64 {
        self.fixed_now.unwrap_or_else(nimitz_core::evidence::now)
    }

    /// The local date and time the status row shows (`None`: no clock).
    pub fn wall(&self) -> Option<Wall> {
        self.fixed_wall.or_else(Wall::now)
    }

    pub fn monitor_only(&self) -> bool {
        !self.bundle.as_ref().map(|b| b.mux_caps.open).unwrap_or(false)
    }

    // ---------------------------------------------------------------- sticky state

    fn saved(&self) -> Saved {
        Saved {
            format: nimitz_core::formats::current("admiralty-ui"),
            expanded: self.expanded.clone(),
            filter: self.filter.clone(),
            fleet_states: self.fleet_states.to_vec(),
            flagged_only: self.flagged_only,
            show_stowaways: self.show_stowaways,
            tab: self.tab.clone(),
            anim: self.anim,
            finder: self.finder,
            quick: QUICK_KEYS.iter().zip(&self.quick).filter_map(|(k, id)| Some((k.to_string(), id.as_ref()?.0.clone()))).collect(),
        }
    }

    /// The animation frame to draw (`None`: still): the live loop runs it and
    /// the user has not turned it off.
    pub fn frame(&self) -> Option<u64> {
        // still under a dialog (the spinners around it would jump once a second)
        (self.anim_live && self.anim && self.modal.is_none()).then_some(self.anim_frame)
    }

    /// Does anything on screen move? (The live loop ticks only then.)
    pub fn moving(&self) -> bool {
        self.motion_step().is_some()
    }

    /// Every how many frames something on screen changes: 1 (a spinner, the
    /// needs-you pulse, a bar's pulse while it lasts), 4 (only a shell wait's
    /// slow glyph), or `None` (nothing moves, a dialog covers the list, or
    /// the motion is off).
    pub fn motion_step(&self) -> Option<u64> {
        use crate::view::Anim;
        let f = self.frame()?;
        if self.modal.is_some() {
            return None;
        }
        let mut step = None;
        let in_view = |i: usize| self.shown_rows.as_ref().is_none_or(|s| s.contains(&i));
        for (_, r) in self.rows.iter().enumerate().filter(|(i, _)| in_view(*i)) {
            match r.node.anim {
                Anim::Spin | Anim::SpinDim | Anim::Pulse => return Some(1),
                Anim::Flash(from) if f.saturating_sub(from) < 10 => return Some(1),
                Anim::Dots => step = Some(4),
                _ => {}
            }
        }
        step
    }

    fn restore(&mut self) {
        let Some(path) = &self.state_path else { return };
        let Ok(bytes) = std::fs::read(path) else { return };
        // its stamp first, leniently: a newer Admiralty's state (or one that
        // does not read) is neither read nor written over; this one starts
        // from its defaults and keeps them to itself
        let stamp_ok = nimitz_core::formats::artifact("admiralty-ui").is_some_and(|a| a.guard_file(path, &bytes).is_ok());
        let Some(s) = serde_json::from_slice::<Saved>(&bytes).ok().filter(|_| stamp_ok) else {
            self.state_kept = true;
            return;
        };
        self.expanded = s.expanded.clone();
        self.filter = s.filter.clone();
        if s.fleet_states.len() == self.fleet_states.len() {
            self.fleet_states.copy_from_slice(&s.fleet_states);
        }
        self.flagged_only = s.flagged_only;
        self.show_stowaways = s.show_stowaways;
        self.tab = s.tab.clone();
        self.anim = s.anim;
        self.finder = s.finder;
        for (i, k) in QUICK_KEYS.iter().enumerate() {
            self.quick[i] = s.quick.get(&k.to_string()).map(|p| Id(p.clone()));
        }
        self.last_saved = Some(s);
        self.state_seen = state_mtime(path);
    }

    /// Take in quick switch slots another writer (the web GUI) saved since
    /// this app last read or wrote the file, unless this app changed its own
    /// slots since its last save (then its own are saved next).
    pub fn sync_quick(&mut self) {
        let Some(path) = self.state_path.as_ref().filter(|_| !self.state_kept) else { return };
        let seen = state_mtime(path);
        if seen.is_none() || seen == self.state_seen {
            return;
        }
        self.state_seen = seen;
        let Some(file) = read_saved(path) else { return };
        // compared with what this app last saved (nothing saved yet: none)
        let mine = self.saved().quick;
        let base = self.last_saved.as_ref().map(|s| s.quick.clone()).unwrap_or_default();
        if mine != base || base == file.quick {
            return;
        }
        for (i, k) in QUICK_KEYS.iter().enumerate() {
            self.quick[i] = file.quick.get(&k.to_string()).map(|p| Id(p.clone()));
        }
        match self.last_saved.as_mut() {
            Some(last) => last.quick = file.quick,
            None => self.last_saved = Some(file),
        }
    }

    /// Save the sticky state when it changed.
    pub fn persist(&mut self) {
        self.sync_quick();
        let now = self.saved();
        if self.last_saved.as_ref() == Some(&now) {
            return;
        }
        let Some(path) = self.state_path.as_ref().filter(|_| !self.state_kept) else { return };
        if actions::write_atomic(path, &serde_json::to_vec_pretty(&now).unwrap_or_default()).is_ok() {
            self.state_seen = state_mtime(path);
            self.last_saved = Some(now);
        }
    }

    // ---------------------------------------------------------------- data

    /// Take a refresh: match panes to members, mark blocked panes as needing you.
    /// Keep the multiplexer actions go through (a jump, an open, a typed
    /// line) on the Herdr server the panes are read from: resolved again
    /// from `vars` when the record changes or `HERDR_EVERY` passed, as the
    /// data source does (`CoreSource::recheck`).
    pub fn follow_herdr(&mut self, vars: HashMap<String, String>) {
        let rec = nimitz_core::active::load(&self.ctx.env).and_then(|a| a.herdr);
        self.herdr_follow = Some((vars, rec, Instant::now()));
    }

    fn recheck_herdr(&mut self) {
        let Some((vars, rec, at)) = self.herdr_follow.as_mut() else { return };
        let now = nimitz_core::active::load(&self.ctx.env).and_then(|a| a.herdr);
        if now == *rec && at.elapsed() < crate::data::HERDR_EVERY {
            return;
        }
        self.ctx.mux = nimitz_mux::detect(&nimitz_mux::resolve(&self.ctx.env, vars, true).vars);
        *rec = now;
        *at = Instant::now();
    }

    pub fn apply(&mut self, mut b: Bundle) {
        self.recheck_herdr();
        crate::data::mark_panes(&mut b);
        // a squadron that got worse since the last full look (a warning, an
        // error or needs you; idle to busy is just work): its bar pulses once.
        // The quick first look has no check issues: it is not compared, and
        // the first full look only learns the ranks.
        self.sq_flash.retain(|_, from| self.anim_frame.saturating_sub(*from) < 10);
        if !b.partial {
            let mut now = HashMap::new();
            for f in &b.snap.fleets {
                for sq in &f.squadrons {
                    let rank = crate::view::squadron_rank_of(sq);
                    let id = format!("SQ:{}", sq.id.0);
                    if rank >= 2 && self.sq_rank.get(&id).is_some_and(|old| rank > *old) {
                        self.sq_flash.insert(id.clone(), self.anim_frame);
                    }
                    now.insert(id, rank);
                }
            }
            // (a squadron gone is forgotten: one made again starts fresh)
            self.sq_rank = now;
        }
        if let Some(Modal::Finder(fd)) = self.modal.as_mut() {
            fd.set_snapshot(&b.snap, &b.panes);
        }
        self.tab_list = crate::view::tabs(&b.snap);
        self.bundle = Some(b);
        self.sync_quick();
        self.rebuild();
    }

    pub fn rebuild(&mut self) {
        let keep = self.rows.get(self.cursor).map(|r| r.node.id.clone());
        let now = self.now();
        let Some(b) = &self.bundle else { return };
        // the tab shown must exist: else the first one
        let tabs = if self.tab_list.is_empty() { crate::view::tabs(&b.snap) } else { self.tab_list.clone() };
        if !self.tab.as_ref().is_some_and(|t| tabs.contains(t)) {
            self.tab = tabs.first().cloned();
        }
        let view = View {
            filter: &self.filter,
            flagged_only: self.flagged_only,
            fleet_states: self.fleet_states,
            show_stowaways: self.show_stowaways,
            panes: &b.panes,
            icons: self.icons,
            now,
            tab: self.tab.as_deref(),
            kb: &b.kb,
        };
        let nodes = build_nodes(&b.snap, &view);
        self.rows = flatten(&nodes, &self.expanded);
        // a squadron whose status got worse pulses its bar once
        for r in self.rows.iter_mut().filter(|r| r.section == Section::SquadronBand) {
            if let Some(from) = self.sq_flash.get(&r.node.id) {
                r.node.anim = crate::view::Anim::Flash(*from);
            }
        }
        if let Some(id) = keep {
            if let Some(i) = self.rows.iter().position(|r| r.node.id == id) {
                self.cursor = i;
            }
        }
        self.cursor = self.cursor.min(self.rows.len().saturating_sub(1));
    }

    pub fn current(&self) -> Option<&Row> {
        self.rows.get(self.cursor)
    }

    /// What the selected row is about.
    pub fn target(&self) -> Target {
        let Some(r) = self.current() else { return Target::None };
        match (r.node.kind, &r.node.member) {
            (Kind::FleetBand, Some(id)) => Target::Fleet(id.clone()),
            (Kind::SquadronBand, Some(id)) => Target::Squadron(id.clone()),
            (Kind::Member(_), Some(id)) => Target::Member(id.clone()),
            (Kind::Stowaway, _) => r.node.session_id.clone().map(Target::Stowaway).unwrap_or(Target::None),
            (Kind::ExtraRow, Some(owner)) => {
                Target::ExtraRow { owner: owner.clone(), session_id: r.node.session_id.clone().unwrap_or_default() }
            }
            _ => Target::None,
        }
    }

    /// The fleet the selected row is in.
    pub fn current_fleet(&self) -> Option<String> {
        let r = self.current()?;
        if let Some(id) = &r.node.member {
            return Some(id.fleet().to_string());
        }
        self.rows[..=self.cursor].iter().rev().find(|r| r.section == Section::FleetBand).and_then(|r| r.node.member.as_ref()).map(|i| i.fleet().to_string())
    }

    pub fn current_squadron(&self) -> Option<(String, String)> {
        let id = self.current()?.node.member.clone()?;
        id.squadron().map(|sq| (id.fleet().to_string(), sq.to_string()))
    }

    pub fn notify(&mut self, msg: impl Into<String>, style: Style) {
        self.toast = Some(Toast { msg: msg.into(), style, at: Instant::now() });
    }

    /// Put the cursor on the row with this id, showing its tab first when the
    /// row lives on another one.
    pub fn goto_id(&mut self, id: &str) -> bool {
        if !self.rows.iter().any(|r| r.node.id == id) {
            if let Some(t) = self.tab_of_row(id).filter(|t| Some(t) != self.tab.as_ref()) {
                self.tab = Some(t);
                self.rebuild();
            }
        }
        if let Some(i) = self.rows.iter().position(|r| r.node.id == id) {
            self.cursor = i;
            true
        } else {
            false
        }
    }

    /// The tab a row id belongs to: its stowaway's tab (`SW:<sid>`), else the
    /// fleet its id names (`F:F`, `M:F/SQ/X`, `C:F/SQ/X:crew`, ...).
    pub fn tab_of_row(&self, row_id: &str) -> Option<String> {
        let (kind, rest) = row_id.split_once(':')?;
        let b = self.bundle.as_ref()?;
        if kind == "SW" {
            return b.snap.stowaways.iter().find(|s| s.session_id == rest).map(|s| crate::view::stowaway_tab(&b.snap, s));
        }
        let fleet = rest.split([':', '/']).next()?;
        let _ = b;
        self.tabs().into_iter().find(|t| t == fleet)
    }

    /// Show a row by id even if a filter or a fold hides it.
    pub fn reveal(&mut self, row_id: &str, member: Option<&Id>) {
        // a row on another tab: show that tab
        let tab = member.map(|id| id.fleet().to_string()).or_else(|| self.tab_of_row(row_id));
        if tab.is_some() && tab != self.tab {
            self.tab = tab;
            self.rebuild();
        }
        if let Some(id) = member {
            self.expanded.insert(format!("F:{}", id.fleet()), true);
            if let Some(sq) = id.squadron() {
                self.expanded.insert(format!("SQ:{}/{sq}", id.fleet()), true);
            }
            if let Some(b) = &self.bundle {
                if let Some(f) = b.snap.fleets.iter().find(|f| f.id.fleet() == id.fleet()) {
                    self.fleet_states[FleetState::of(f).index()] = true;
                }
            }
        }
        // the folds opened (and the caller's filters eased) show only after a
        // rebuild; only then do `/` and flagged-only go, and only when they hide it
        self.rebuild();
        if !self.goto_id(row_id) {
            self.filter.clear();
            self.flagged_only = false;
            self.rebuild();
            self.goto_id(row_id);
        }
    }

    /// The finder's enter: the cursor on this member or stowaway, whatever
    /// hides it now (another tab, a fold, the `/` filter, the state filter,
    /// hidden stowaways). False when it is not in the list at all.
    pub fn land(&mut self, row_id: &str, member: Option<&Id>) -> bool {
        if row_id.starts_with("SW:") {
            self.show_stowaways = true;
            self.expanded.insert("STOW".into(), true);
        }
        if let (Some(id), Some(b)) = (member.filter(|id| id.squadron().is_some()), &self.bundle) {
            let sq = b.snap.fleets.iter().filter(|f| f.id.fleet() == id.fleet()).flat_map(|f| f.squadrons.iter().map(move |s| (f, s))).find(|(_, s)| s.id.squadron() == id.squadron());
            if let Some((f, s)) = sq {
                self.fleet_states[FleetState::of_squadron(f, s).index()] = true;
            }
        }
        self.reveal(row_id, member);
        self.current().is_some_and(|r| r.node.id == row_id)
    }

    /// The tabs as the view has them now.
    pub fn tabs(&self) -> Vec<String> {
        match &self.bundle {
            Some(_) if !self.tab_list.is_empty() => self.tab_list.clone(),
            Some(b) => crate::view::tabs(&b.snap),
            None => vec![],
        }
    }

    /// Show tab `i` (wrapping), cursor on its first row.
    fn show_tab(&mut self, i: i64) {
        let tabs = self.tabs();
        if tabs.is_empty() {
            return;
        }
        let i = i.rem_euclid(tabs.len() as i64) as usize;
        if self.tab.as_deref() != Some(tabs[i].as_str()) {
            self.tab = Some(tabs[i].clone());
            self.cursor = 0;
            self.rebuild();
        }
    }

    /// Show the tab named `tab` (a fleet id, or view::UNASSIGNED), if it exists.
    pub fn show_fleet(&mut self, tab: &str) -> bool {
        match self.tabs().iter().position(|t| t == tab) {
            Some(i) => {
                self.show_tab(i as i64);
                true
            }
            None => false,
        }
    }

    fn step_tab(&mut self, by: i64) {
        let tabs = self.tabs();
        let at = self.tab.as_ref().and_then(|t| tabs.iter().position(|x| x == t)).unwrap_or(0) as i64;
        self.show_tab(at + by);
    }

    fn set_expanded(&mut self, id: &str, open: bool) {
        self.expanded.insert(id.to_string(), open);
        self.rebuild();
    }

    fn depth(r: &Row) -> usize {
        match r.section {
            Section::FleetBand | Section::StowBand => 0,
            Section::SquadronBand => 1,
            _ => 2 + r.prefix.chars().count() / 3,
        }
    }

    fn fold(&mut self) {
        let Some(r) = self.current().cloned() else { return };
        if r.expanded {
            self.set_expanded(&r.node.id, false);
        } else {
            let d = Self::depth(&r);
            if d > 0 {
                if let Some(i) = (0..self.cursor).rev().find(|&i| Self::depth(&self.rows[i]) < d) {
                    self.cursor = i;
                }
            }
        }
    }

    fn unfold(&mut self) {
        let Some(r) = self.current().cloned() else { return };
        if r.node.children.is_empty() {
            return;
        }
        if !r.expanded {
            self.set_expanded(&r.node.id, true);
        } else if self.cursor + 1 < self.rows.len() {
            self.cursor += 1;
        }
    }

    /// `z`: open or close the `+N done` row of the member the cursor is
    /// in (its own row, a crew row, or the fold); kept in the saved state.
    fn toggle_crew_fold(&mut self) {
        let Some(id) = self.current().map(|r| r.node.id.clone()) else { return };
        // member ids never hold a `:` (config: [A-Z0-9_] parts joined by `/`)
        let member = if let Some(m) = id.strip_prefix("M:").or_else(|| id.strip_prefix("CF:")) {
            m.to_string()
        } else if let Some((m, _)) = id.strip_prefix("C:").or_else(|| id.strip_prefix("WF:")).and_then(|r| r.split_once(':')) {
            m.to_string()
        } else {
            self.notify("z: put the cursor on a member or its crew", st(mono::WARN));
            return;
        };
        let now = self.now();
        let q = self.filter.trim().to_lowercase();
        let count = |q: &str| self.bundle.as_ref().and_then(|b| b.snap.fleets.iter().flat_map(crate::view::fleet_members).find(|m| m.id.0 == member).map(|m| crate::view::folded_crew(&m.crew, now, q))).unwrap_or(0);
        if count(&q) == 0 && count("") > 0 {
            self.notify(format!("the filter shows every old crew of {member}; esc clears it"), st(mono::COMMENT));
            return;
        }
        if count("") == 0 {
            self.notify(format!("{member} has no crew done over {} min ago", (crate::view::CREW_RECENT_S / 60.0) as u64), st(mono::COMMENT));
            return;
        }
        let fold = crate::view::crew_fold_id(&member);
        let mrow = format!("M:{member}");
        let member_open = self.rows.iter().find(|r| r.node.id == mrow).map(|r| r.expanded).unwrap_or(false);
        // a collapsed member opens with its fold, so the fold is in view
        let open = !member_open || !self.expanded.get(&fold).copied().unwrap_or(false);
        if open {
            self.expanded.insert(mrow, true);
        }
        self.expanded.insert(fold.clone(), open);
        self.rebuild();
        // closed with the cursor inside it: the cursor goes to the fold row
        if !open && !self.rows.iter().any(|r| r.node.id == id) {
            self.goto_id(&fold);
        }
    }

    /// `z`: fold or unfold the row (as `space` did before the finder); on a
    /// member with old crew, or on a crew row, the member's `+N done`.
    fn fold_key(&mut self) {
        let Some(r) = self.current().cloned() else { return };
        let id = &r.node.id;
        let old_crew = id.strip_prefix("M:").is_some_and(|m| {
            let now = self.now();
            self.bundle.as_ref().and_then(|b| b.snap.fleets.iter().flat_map(crate::view::fleet_members).find(|x| x.id.0 == m).map(|x| crate::view::folded_crew(&x.crew, now, "") > 0)).unwrap_or(false)
        });
        if old_crew || (r.node.children.is_empty() && (id.starts_with("M:") || id.starts_with("C:") || id.starts_with("WF:"))) {
            self.toggle_crew_fold();
        } else if !r.node.children.is_empty() {
            self.toggle();
        } else {
            self.notify("z: nothing to fold here", st(mono::COMMENT));
        }
    }

    pub(crate) fn toggle(&mut self) {
        if let Some(r) = self.current().cloned() {
            if !r.node.children.is_empty() {
                self.set_expanded(&r.node.id, !r.expanded);
            }
        }
    }

    fn step_where(&mut self, dir: i64, pred: impl Fn(&Row) -> bool) -> bool {
        let hits: Vec<usize> = self.rows.iter().enumerate().filter(|(_, r)| pred(r)).map(|(i, _)| i).collect();
        if hits.is_empty() {
            return false;
        }
        let c = self.cursor;
        self.cursor = if dir > 0 {
            *hits.iter().find(|&&i| i > c).unwrap_or(&hits[0])
        } else {
            *hits.iter().rev().find(|&&i| i < c).unwrap_or(hits.last().unwrap())
        };
        true
    }

    // ---------------------------------------------------------------- lists

    pub fn issues(&self) -> Vec<Issue> {
        self.bundle.as_ref().map(|b| all_issues(&b.snap).into_iter().cloned().collect()).unwrap_or_default()
    }

    pub fn needs(&self) -> Vec<NeedItem> {
        let Some(b) = &self.bundle else { return vec![] };
        let now = self.now();
        let mut out = vec![];
        for f in &b.snap.fleets {
            for m in crate::view::fleet_members(f) {
                if m.status == Status::NeedsYou {
                    let s = m.session.as_ref();
                    let since = s.and_then(|s| s.status_since).or(s.and_then(|s| s.started_at));
                    out.push(NeedItem {
                        row_id: format!("M:{}", m.id.0),
                        name: m.expected_name.clone(),
                        age: since.map(|t| crate::theme::age(now - t)).unwrap_or_default(),
                        text: s.and_then(|s| s.waiting_for.clone()).or_else(|| m.reasons.first().cloned()).unwrap_or_default(),
                    });
                }
            }
        }
        out
    }

    fn member(&self, id: &Id) -> Option<&Member> {
        self.bundle.as_ref().and_then(|b| actions::find_member(&b.snap, id))
    }

    /// `output` as rows `width` wide, made by `make` once for that text and width.
    pub fn output_rows(&self, output: &str, width: usize, make: fn(&str, usize) -> Vec<ratatui::text::Line<'static>>) -> OutputRows {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        output.hash(&mut h);
        let key = (h.finish(), width);
        let mut cache = self.output_cache.borrow_mut();
        match &*cache {
            Some((k, rows)) if *k == key => rows.clone(),
            _ => {
                let rows = std::rc::Rc::new(make(output, width));
                *cache = Some((key, rows.clone()));
                rows
            }
        }
    }

    /// Ask before `p` runs, from the top of its plan.
    fn confirm(&mut self, p: Pending) {
        self.detail_scroll = 0;
        self.modal = Some(Modal::Confirm(p));
    }

    /// What member `id` last wrote, from its session's transcript.
    fn last_output(&self, id: &Id) -> Option<String> {
        let s = self.member(id)?.session.as_ref()?;
        let cwd = Some(s.cwd.as_str()).filter(|c| !c.is_empty());
        nimitz_core::evidence::last_output(&nimitz_core::evidence::transcript(&self.ctx.env, &mut Default::default(), cwd, &s.session_id)?)
    }

    /// Where `m` would go for the selected row.
    pub fn message_plan(&self) -> Result<MessagePlan, String> {
        let b = self.bundle.as_ref().ok_or("loading")?;
        actions::plan_message(b.mux_caps, &b.snap, &b.panes, &self.target())
    }

    pub fn available(&self, act: Act) -> Result<(), String> {
        let b = self.bundle.as_ref().ok_or("loading")?;
        actions::available(b.mux_caps, &b.snap, &self.target(), act)
    }

    /// The `legacy` issue's fix on the selected row, as (session, identity):
    /// `nimitz adopt <sid> <id>`.
    pub fn legacy_adopt(&self) -> Option<(String, String)> {
        let b = self.bundle.as_ref()?;
        let issues: Vec<Issue> = match self.target() {
            Target::Member(id) => actions::find_member(&b.snap, &id).map(|m| m.issues.clone()).unwrap_or_default(),
            Target::Stowaway(sid) => b.snap.stowaways.iter().find(|s| s.session_id == sid).map(|s| crate::view::stowaway_issues(&b.snap, s).into_iter().cloned().collect()).unwrap_or_default(),
            _ => vec![],
        };
        issues.iter().filter(|i| i.code == "legacy").find_map(|i| {
            let w: Vec<&str> = i.fix.as_deref()?.split_whitespace().collect();
            match w.as_slice() {
                ["nimitz", "adopt", sid, id] => Some((sid.to_string(), id.to_string())),
                _ => None,
            }
        })
    }

    /// Every action of the selected row, in one order, each enabled or with
    /// the reason it is not: the action menu (`x`) lists it, and the detail
    /// panel's ACTIONS block (`w`) shows the same list with each entry's own
    /// key (`MenuItem::main_key`). The fleet-wide entries (up, restore,
    /// layout, a machine's removal) are on a fleet's row (`Target::Fleet`).
    pub fn row_actions(&self) -> Vec<MenuItem> {
        let fleet = match self.target() {
            Target::Fleet(id) => Some(id),
            _ => None,
        };
        let act = |a: Act| MenuItem { key: a.key(), label: a.label().into(), enabled: self.available(a), action: MenuAction::Act(a) };
        let mut v: Vec<MenuItem> = Act::MENU.iter().filter(|a| **a != Act::Up || fleet.is_some()).map(|a| act(*a)).collect();
        if let Some((sid, id)) = self.legacy_adopt() {
            if let Some(it) = v.iter_mut().find(|i| i.key == Act::Adopt.key()) {
                it.label = format!("adopt this legacy session as {id}");
                it.enabled = Ok(());
                it.action = MenuAction::AdoptAs(sid, id);
            }
        }
        let (label, enabled) = match self.message_plan() {
            Ok(p) => (format!("message {} in its pane", p.to), Ok(())),
            Err(why) => ("message: type into its pane".to_string(), Err(why)),
        };
        v.push(MenuItem { key: 'm', label, enabled, action: MenuAction::Message });
        if let Some(id) = fleet {
            v.extend([Act::Restore, Act::Layout, Act::LayoutShips].map(act));
            v.push(MenuItem { key: 'M', label: "remove a machine from this fleet".into(), enabled: Ok(()), action: MenuAction::MachineRm(id.0) });
        }
        v
    }

    /// The action menu (`x`) for the selected row: `row_actions`.
    /// `x`: the row's actions, its detail in a panel beside them.
    pub fn open_actions(&mut self) {
        let title = self.current().map(path_name).unwrap_or_default();
        self.detail_scroll = 0;
        self.modal = Some(Modal::Menu { title: format!("actions: {title}"), items: self.action_menu(), sel: 0, detail: true });
    }

    pub fn action_menu(&self) -> Vec<MenuItem> {
        self.row_actions()
    }

    /// The create menu (`c`) for where the cursor is.
    pub fn create_menu(&self) -> Vec<MenuItem> {
        let mut v = vec![MenuItem { key: 'f', label: "new fleet".into(), enabled: Ok(()), action: MenuAction::NewFleet }];
        match self.current_fleet() {
            Some(f) => v.push(MenuItem { key: 's', label: format!("new squadron in {f}"), enabled: Ok(()), action: MenuAction::NewSquadron(f) }),
            None => v.push(MenuItem { key: 's', label: "new squadron".into(), enabled: Err("select a fleet first".into()), action: MenuAction::NewFleet }),
        }
        match self.current_squadron() {
            Some((f, sq)) => v.push(MenuItem { key: 'p', label: format!("new ship in {f}/{sq}"), enabled: Ok(()), action: MenuAction::NewShip(f, sq) }),
            None => v.push(MenuItem { key: 'p', label: "new ship".into(), enabled: Err("select a squadron first".into()), action: MenuAction::NewFleet }),
        }
        let (label, edit) = match self.edit_action() {
            Ok((l, a)) => (l, Ok(a)),
            Err(e) => ("edit".to_string(), Err(e)),
        };
        v.push(MenuItem {
            key: 'e',
            label,
            enabled: edit.as_ref().map(|_| ()).map_err(|e| e.clone()),
            action: edit.unwrap_or(MenuAction::NewFleet),
        });
        v
    }

    /// What `e` edits on the selected row.
    pub fn edit_action(&self) -> Result<(String, MenuAction), String> {
        match self.target() {
            Target::Member(id) if id.role() == Role::Ship => Ok((format!("edit ship {id}"), MenuAction::EditShip(id))),
            Target::Squadron(id) => Ok((format!("edit squadron {id}"), MenuAction::EditSquadron(id))),
            Target::Member(id) if id.role() == Role::Commodore => Ok((format!("edit squadron {id}"), MenuAction::EditSquadron(id))),
            Target::Fleet(id) => Ok((format!("edit fleet {id}"), MenuAction::EditFleet(id.0))),
            Target::Member(id) if id.role() == Role::Admiral => Ok((format!("edit fleet {id}"), MenuAction::EditFleet(id.0))),
            _ => Err("select a fleet, squadron or ship to edit it".into()),
        }
    }

    fn machine_of(&self, fleet: &str) -> String {
        self.bundle
            .as_ref()
            .and_then(|b| b.snap.fleets.iter().find(|f| f.id.fleet() == fleet))
            .and_then(|f| f.machine.clone())
            .or_else(|| self.bundle.as_ref().and_then(|b| b.snap.machine.clone()))
            .unwrap_or_else(|| "this-machine".into())
    }

    fn open_form(&mut self, mut form: Form) {
        if let Some(b) = &self.bundle {
            form.validate(&self.ctx.env, &b.snap);
        }
        self.modal = Some(Modal::Form(Box::new(form)));
    }

    fn open_or_say(&mut self, f: Result<Form, String>) {
        match f {
            Ok(f) => self.open_form(f),
            Err(e) => self.notify(format!("edit: {e}"), st(mono::WARN)),
        }
    }

    fn run_menu(&mut self, a: MenuAction) -> Option<Effect> {
        match a {
            MenuAction::Act(act) => self.start_act(act),
            MenuAction::NewFleet => {
                let f = Form::new_fleet(&self.ctx.env);
                self.open_form(f);
                None
            }
            MenuAction::NewSquadron(f) => {
                self.open_form(Form::new_squadron(&f));
                None
            }
            MenuAction::NewShip(f, sq) => {
                let m = self.machine_of(&f);
                self.open_form(Form::new_ship(&f, &sq, &m));
                None
            }
            MenuAction::EditShip(id) => {
                let m = self.machine_of(id.fleet());
                let f = Form::edit_ship(&self.ctx.env, &id, &m);
                self.open_or_say(f);
                None
            }
            MenuAction::EditFleet(f) => {
                let f = Form::edit_fleet(&self.ctx.env, &f);
                self.open_or_say(f);
                None
            }
            MenuAction::EditSquadron(id) => {
                let f = Form::edit_squadron(&self.ctx.env, &id);
                self.open_or_say(f);
                None
            }
            MenuAction::MachineRm(f) => {
                let m = self.machine_of(&f);
                self.open_form(Form::machine_rm(&f, &m));
                None
            }
            MenuAction::AdoptAs(sid, id) => {
                let short: String = sid.chars().take(8).collect();
                self.open_form(Form::adopt(&sid, &short, &id));
                None
            }
            MenuAction::Message => {
                match self.message_plan() {
                    Ok(plan) => {
                        let output = self.last_output(&plan.id);
                        self.modal = Some(Modal::Message { plan, text: String::new(), output, back: 0 })
                    }
                    Err(why) => self.notify(format!("message: not available. {why}"), st(mono::WARN)),
                }
                None
            }
        }
    }

    /// Plan `act` for the selected row and show the confirm dialog.
    pub fn start_act(&mut self, act: Act) -> Option<Effect> {
        if act == Act::Adopt {
            if let Some((sid, id)) = self.legacy_adopt() {
                return self.run_menu(MenuAction::AdoptAs(sid, id));
            }
            if let Target::Stowaway(sid) = self.target() {
                let short: String = sid.chars().take(8).collect();
                let suggestion = self.bundle.as_ref().and_then(|b| adopt_suggestion(&b.snap, &sid)).unwrap_or_default();
                self.open_form(Form::adopt(&sid, &short, &suggestion));
                return None;
            }
        }
        let Some(b) = &self.bundle else { return None };
        // start, restart, up, a fleet's muster: the CLI itself (it plans and runs)
        // (demo data has no CLI world behind it: there the plans are previews)
        if matches!(act, Act::Restore | Act::Start | Act::Relaunch | Act::Up) && (self.ctx.live || act == Act::Restore) {
            match actions::prepare_start(&self.ctx, b.mux_caps, &b.snap, &self.target(), act) {
                Ok(p) => self.confirm(p),
                Err(why) => self.notify(format!("{}: not available. {why}", act.word()), st(mono::WARN)),
            }
            return None;
        }
        if let (Act::Layout | Act::LayoutShips, Target::Fleet(f)) = (act, self.target()) {
            match actions::prepare_layout(&self.ctx, b.mux_caps, &b.snap, &b.panes, &f, act == Act::LayoutShips) {
                Ok(p) => self.confirm(p),
                Err(why) => self.notify(format!("layout: not available. {why}"), st(mono::WARN)),
            }
            return None;
        }
        // `A` on a session that is shown already: jump there, open nothing new;
        // its tab with a plain shell: attach there; a tab that runs something
        // else: never typed into (R2)
        if act == Act::Open && self.available(Act::Open).is_ok() {
            match actions::existing_open(&self.ctx, &b.snap, &self.target()) {
                Ok(nimitz_mux::TabState::Shown(pane)) => {
                    match self.ctx.mux.focus_now(&pane) {
                        Ok(()) => {
                            actions::log(&self.ctx.env, "focus", &pane.pane_id);
                            self.notify(format!("Open already: focused pane {}", pane.pane_id), st(mono::BUSY));
                            if self.ctx.exit_after_jump {
                                return Some(Effect::Quit);
                            }
                        }
                        // its tab is in front: shown, if not focused as an agent
                        Err(e @ nimitz_mux::MuxError::Unfocused(_)) => {
                            actions::log(&self.ctx.env, "focus", &pane.pane_id);
                            self.notify(format!("Open already: pane {}: {e}", pane.pane_id), st(mono::WARN));
                            if self.ctx.exit_after_jump {
                                return Some(Effect::Quit);
                            }
                        }
                        Err(e) => self.notify(format!("Could not focus {}: {e}", pane.pane_id), st(mono::ERROR)),
                    }
                    return None;
                }
                // anything else: `nimitz open <id>` (its tab, a split beside
                // its commodore, a new tab; a parked job wakes)
                // a stowaway is no member: its tab's shell takes the attach here
                Ok(nimitz_mux::TabState::Shell(pane)) if !matches!(self.target(), Target::Member(_)) => {
                    match actions::claim_open(&self.ctx, &b.snap, &self.target(), &pane) {
                        Ok(None) => {
                            actions::log(&self.ctx.env, "attach", &pane.pane_id);
                            self.notify(format!("Attached in its tab's pane {}", pane.pane_id), st(mono::BUSY));
                        }
                        Ok(Some(why)) => {
                            actions::log(&self.ctx.env, "attach", &pane.pane_id);
                            self.notify(format!("Attached in its tab's pane {}; {why}", pane.pane_id), st(mono::WARN));
                        }
                        Err(e) => self.notify(format!("Could not attach in pane {}: {e}", pane.pane_id), st(mono::ERROR)),
                    }
                    return None;
                }
                Ok(nimitz_mux::TabState::Taken { pane, running }) if !matches!(self.target(), Target::Member(_)) => {
                    self.notify(format!("tab.taken: its tab's pane {} runs `{running}`; ctrl-z or quit it there, then A again", pane.pane_id), st(mono::ERROR));
                    return None;
                }
                _ if self.ctx.live && matches!(self.target(), Target::Member(_)) => {
                    match actions::prepare_start(&self.ctx, b.mux_caps, &b.snap, &self.target(), Act::Open) {
                        Ok(p) => self.confirm(p),
                        Err(why) => self.notify(format!("open: not available. {why}"), st(mono::WARN)),
                    }
                    return None;
                }
                // demo data: the in-process preview below
                _ => {}
            }
        }
        match actions::prepare(&self.ctx, b.mux_caps, &b.snap, &self.target(), act, None) {
            Ok(p) => self.confirm(p),
            Err(why) => self.notify(format!("{}: not available. {why}", act.word()), st(mono::WARN)),
        }
        None
    }

    /// `#`: the next key gives the selected member a quick switch slot.
    fn begin_mark(&mut self) {
        match self.target() {
            Target::Member(id) => {
                self.notify(format!("Quick switch: 1-0 puts {id} in that slot, backspace takes it out, esc cancels"), st(mono::ACCENT));
                self.marking = Some(id);
            }
            _ => self.notify("Quick switch: select a member row, then #", st(mono::WARN)),
        }
    }

    /// The key after `#`: a digit sets the slot (the member leaves any other
    /// slot; one already there is replaced), backspace or delete clears the
    /// member's slot, anything else cancels.
    fn mark_key(&mut self, id: Id, k: KeyEvent) -> Option<Effect> {
        match k.code {
            KeyCode::Char(c @ '0'..='9') if !k.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) => {
                let i = quick_slot(c);
                for s in self.quick.iter_mut() {
                    if s.as_ref() == Some(&id) {
                        *s = None;
                    }
                }
                self.quick[i] = Some(id.clone());
                self.notify(format!("Quick switch {c}: {id}"), st(mono::BUSY));
            }
            KeyCode::Backspace | KeyCode::Delete => {
                let had = self.quick.iter().any(|s| s.as_ref() == Some(&id));
                for s in self.quick.iter_mut() {
                    if s.as_ref() == Some(&id) {
                        *s = None;
                    }
                }
                let msg = if had { format!("Quick switch: {id} taken out") } else { format!("Quick switch: {id} has no slot") };
                self.notify(msg, st(mono::COMMENT));
            }
            _ => self.notify("Quick switch: cancelled", st(mono::COMMENT)),
        }
        None
    }

    /// A digit: focus the pane of the member in that slot. An empty slot,
    /// or a member that is not running in a pane, is ignored.
    pub(crate) fn quick_jump(&mut self, slot: usize) -> Option<Effect> {
        let b = self.bundle.as_ref()?;
        let id = self.quick.get(slot)?.as_ref()?;
        let m = actions::find_member(&b.snap, id)?;
        let pane = actions::jump_target(b.mux_caps, m.pane.as_deref(), &b.panes).ok()?;
        if !self.ctx.live {
            self.notify(format!("demo data: would focus pane {}", pane.pane_id), st(mono::WARN));
            return None;
        }
        match self.ctx.mux.focus_now(&pane) {
            Ok(()) | Err(nimitz_mux::MuxError::Unfocused(_)) => {
                actions::log(&self.ctx.env, "focus", &pane.pane_id);
                if self.ctx.exit_after_jump {
                    return Some(Effect::Quit);
                }
                self.notify(format!("Focused {}", pane.pane_id), st(mono::BUSY));
            }
            Err(e) => self.notify(format!("Could not focus {}: {e}", pane.pane_id), st(mono::ERROR)),
        }
        None
    }

    /// `enter` on a row with a pane: focus it.
    pub(crate) fn jump(&mut self) -> Option<Effect> {
        let r = self.current()?.clone();
        let b = self.bundle.as_ref()?;
        match actions::jump_target(b.mux_caps, r.node.pane_id.as_deref(), &b.panes) {
            Ok(pane) if !self.ctx.live => self.notify(format!("demo data: would focus pane {}", pane.pane_id), st(mono::WARN)),
            Ok(pane) => match self.ctx.mux.focus_now(&pane) {
                Ok(()) => {
                    actions::log(&self.ctx.env, "focus", &pane.pane_id);
                    if self.ctx.exit_after_jump {
                        return Some(Effect::Quit);
                    }
                    self.notify(format!("Focused {}", pane.pane_id), st(mono::BUSY));
                }
                // its tab is in front: shown, if not focused as an agent
                Err(e @ nimitz_mux::MuxError::Unfocused(_)) => {
                    actions::log(&self.ctx.env, "focus", &pane.pane_id);
                    if self.ctx.exit_after_jump {
                        return Some(Effect::Quit);
                    }
                    self.notify(format!("Pane {}: {e}", pane.pane_id), st(mono::WARN));
                }
                Err(e) => self.notify(format!("Could not focus {}: {e}", pane.pane_id), st(mono::ERROR)),
            },
            // a member with no pane: `nimitz open <id>` gives it one
            Err(_) if self.ctx.live && matches!(self.target(), Target::Member(_)) && self.available(Act::Open).is_ok() => return self.start_act(Act::Open),
            Err(why) => self.notify(format!("No pane to jump to for {}: {why}", full_name(&r)), st(mono::WARN)),
        }
        None
    }

    fn yank(&mut self) {
        let sid = self.current().and_then(|r| r.node.session_id.clone());
        match sid {
            Some(s) => {
                copy_to_clipboard(&s);
                self.notify(format!("Yanked {s}"), st(mono::BUSY));
            }
            None => self.notify("No session on this row.", st(mono::WARN)),
        }
    }

    // ---------------------------------------------------------------- keys

    /// A paste (the terminal's bracketed paste): it lands whole where text is
    /// typed (the `m` box and the filter as one line, a form's field), and is
    /// never read as keys anywhere else.
    pub fn on_paste(&mut self, text: &str) -> Option<Effect> {
        match self.modal.as_mut() {
            Some(Modal::Message { text: box_text, .. }) => box_text.push_str(&one_line(text)),
            Some(Modal::Form(form)) => {
                form.paste(text);
                if let Some(b) = &self.bundle {
                    form.validate(&self.ctx.env, &b.snap);
                }
            }
            Some(Modal::Finder(fd)) => fd.push(&one_line(text)),
            Some(_) => {}
            None if self.editing_filter => {
                self.filter.push_str(&one_line(text));
                self.rebuild();
            }
            None => self.notify("A paste goes into the message box (m), a form, the filter (/) or the finder (space); here it is ignored", st(mono::COMMENT)),
        }
        self.after_input();
        None
    }

    /// Handle one key; returns work the run loop must do. Sticky state is
    /// saved after every key that changed it.
    pub fn on_key(&mut self, k: KeyEvent) -> Option<Effect> {
        self.last_click = None;
        let effect = self.handle_key(k);
        self.after_input();
        effect
    }

    /// After a key or a paste: save sticky state, and start the detail at
    /// the top when the cursor's row changed.
    pub(crate) fn after_input(&mut self) {
        self.persist();
        let now = self.current().map(|r| r.node.id.clone());
        if now != self.detail_for {
            self.detail_for = now;
            self.detail_scroll = 0;
        }
    }

    fn handle_key(&mut self, k: KeyEvent) -> Option<Effect> {
        if k.kind != KeyEventKind::Press && k.kind != KeyEventKind::Repeat {
            return None;
        }
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        if ctrl && k.code == KeyCode::Char('c') {
            return Some(Effect::Quit);
        }
        if self.modal.is_none() {
            if let Some(id) = self.marking.take() {
                return self.mark_key(id, k);
            }
        }
        if let Some(m) = self.modal.take() {
            return self.modal_key(m, k);
        }
        if self.editing_filter {
            match k.code {
                KeyCode::Esc => {
                    self.filter.clear();
                    self.editing_filter = false;
                }
                KeyCode::Enter => self.editing_filter = false,
                KeyCode::Backspace => {
                    self.filter.pop();
                }
                KeyCode::Char(c) => self.filter.push(c),
                _ => return None,
            }
            self.rebuild();
            return None;
        }
        if k.code == KeyCode::Char('g') && !ctrl {
            if self.last_g.map(|t| t.elapsed() < Duration::from_millis(800)).unwrap_or(false) {
                self.cursor = 0;
                self.last_g = None;
            } else {
                self.last_g = Some(Instant::now());
            }
            return None;
        }
        self.last_g = None;
        let last = self.rows.len().saturating_sub(1);
        match (k.code, ctrl) {
            (KeyCode::Char('q'), _) => return Some(Effect::Quit),
            (KeyCode::Tab, _) => self.step_tab(1),
            (KeyCode::BackTab, _) => self.step_tab(-1),
            (KeyCode::Char(c @ '0'..='9'), _) if k.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) => {
                // alt- or ctrl-1 .. 9 the first nine fleet tabs, 0 the tenth
                // (inside Herdr only alt arrives intact: ctrl-1 is a plain 1,
                // ctrl-3 an esc)
                let i = if c == '0' { 9 } else { c as usize - '1' as usize };
                if i < self.tabs().len() {
                    self.show_tab(i as i64)
                }
            }
            (KeyCode::Char(c @ '0'..='9'), false) => return self.quick_jump(quick_slot(c)),
            (KeyCode::Char('#'), _) => self.begin_mark(),
            (KeyCode::Char('j') | KeyCode::Down, _) => self.cursor = (self.cursor + 1).min(last),
            (KeyCode::Char('k') | KeyCode::Up, _) => self.cursor = self.cursor.saturating_sub(1),
            (KeyCode::Char('h') | KeyCode::Left, _) => self.fold(),
            (KeyCode::Char('l') | KeyCode::Right, _) => self.unfold(),
            (KeyCode::Char('G') | KeyCode::End, _) => self.cursor = last,
            (KeyCode::Home, _) => self.cursor = 0,
            // ctrl-e / ctrl-y scroll the detail under `x`; on the list they do
            // nothing (not `e` edit, not `y` yank)
            (KeyCode::Char('e') | KeyCode::Char('y'), true) => {}
            (KeyCode::Char('d'), true) | (KeyCode::PageDown, _) => self.cursor = (self.cursor + self.page / 2).min(last),
            (KeyCode::Char('u'), true) | (KeyCode::PageUp, _) => self.cursor = self.cursor.saturating_sub(self.page / 2),
            (KeyCode::Char(' '), _) => match &self.bundle {
                Some(b) => self.modal = Some(Modal::Finder(Box::new(crate::finder::Finder::with(&b.snap, &b.panes, self.tab.as_deref(), self.finder)))),
                None => self.notify("loading ...", st(mono::COMMENT)),
            },
            (KeyCode::Enter, _) => {
                let (pane, kids) = self.current().map(|r| (r.node.pane_id.is_some(), !r.node.children.is_empty())).unwrap_or((false, false));
                if pane || !kids {
                    return self.jump();
                }
                self.toggle();
            }
            (KeyCode::Char('z'), false) => self.fold_key(),
            (KeyCode::Char('v'), false) => {
                self.anim = !self.anim;
                let msg = match (self.anim, self.anim_env_off) {
                    (true, true) => "Status motion on (saved), but NIMITZ_NO_ANIM or NO_COLOR keeps it still here",
                    (true, false) => "Status motion on (v turns it off)",
                    (false, _) => "Status motion off (v turns it on)",
                };
                self.notify(msg, st(mono::COMMENT));
            }
            (KeyCode::Char('/'), _) => self.editing_filter = true,
            // esc closes what is open, one thing at a time; with nothing open it quits
            (KeyCode::Esc, _) => {
                if !self.filter.is_empty() {
                    self.filter.clear();
                    self.rebuild();
                } else if let Some(b) = &self.busy {
                    // a reflex esc never ends the program mid-action
                    // (the running line says so; the toast is for the log of what happened)
                    self.notify(format!("{b} is still running; esc quits once it is done (q quits now)"), st(mono::WARN));
                } else {
                    return Some(Effect::Quit);
                }
            }
            (KeyCode::Char('n'), _) => {
                let q = self.filter.to_lowercase();
                self.step_where(1, |r| matches!(r.node.kind, Kind::Member(_)) && (q.is_empty() || r.node.name.to_lowercase().contains(&q)));
            }
            (KeyCode::Char('N'), _) => {
                let q = self.filter.to_lowercase();
                self.step_where(-1, |r| matches!(r.node.kind, Kind::Member(_)) && (q.is_empty() || r.node.name.to_lowercase().contains(&q)));
            }
            (KeyCode::Char('J'), _) => {
                if !self.step_where(1, |r| r.node.pane_id.is_some()) {
                    self.notify("No row has a pane.", st(mono::WARN));
                }
            }
            (KeyCode::Char('K'), _) => {
                if !self.step_where(-1, |r| r.node.pane_id.is_some()) {
                    self.notify("No row has a pane.", st(mono::WARN));
                }
            }
            (KeyCode::Char('!'), _) => self.modal = Some(Modal::Needs { items: self.needs(), sel: 0 }),
            (KeyCode::Char('i'), _) => self.modal = Some(Modal::Issues { sel: 0 }),
            (KeyCode::Char('?'), _) => self.modal = Some(Modal::Help { scroll: 0 }),
            (KeyCode::Char('I'), _) => {
                self.show_stowaways = !self.show_stowaways;
                self.rebuild();
            }
            (KeyCode::Char('f'), _) => self.modal = Some(Modal::FleetFilter { sel: 0 }),
            (KeyCode::Char('F'), _) => {
                self.flagged_only = !self.flagged_only;
                self.rebuild();
            }
            (KeyCode::Char('R'), _) => return Some(Effect::Refresh),
            (KeyCode::Char('M'), _) => {
                self.mouse = !self.mouse;
                let msg = if self.mouse { "Mouse on (M turns it off; shift-drag selects text in most terminals)" } else { "Mouse off: the terminal selects text again (M turns it on)" };
                self.notify(msg, st(mono::COMMENT));
                return Some(Effect::Mouse(self.mouse));
            }
            (KeyCode::Char('y'), _) => self.yank(),
            (KeyCode::Char('a'), _) => return self.start_act(Act::Start),
            (KeyCode::Char('u'), _) => {
                if let Some(f) = self.current_fleet() {
                    let b = self.bundle.as_ref()?;
                    match actions::prepare(&self.ctx, b.mux_caps, &b.snap, &Target::Fleet(Id(f)), Act::Up, None) {
                        Ok(p) => self.confirm(p),
                        Err(why) => self.notify(format!("up: not available. {why}"), st(mono::WARN)),
                    }
                }
            }
            (KeyCode::Char('A'), _) => return self.start_act(Act::Open),
            (KeyCode::Char('D'), _) => return self.start_act(Act::ConfigRm),
            (KeyCode::Char('x'), _) => self.open_actions(),
            (KeyCode::Char('c'), _) => self.modal = Some(Modal::Menu { title: "create".into(), items: self.create_menu(), sel: 0, detail: false }),
            (KeyCode::Char('e'), _) => match self.edit_action() {
                Ok((_, a)) => return self.run_menu(a),
                Err(why) => self.notify(format!("edit: {why}"), st(mono::WARN)),
            },
            (KeyCode::Char('m'), _) => return self.run_menu(MenuAction::Message),
            _ => {}
        }
        None
    }

    fn modal_key(&mut self, m: Modal, k: KeyEvent) -> Option<Effect> {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let down = matches!(k.code, KeyCode::Char('j') | KeyCode::Down);
        let up = matches!(k.code, KeyCode::Char('k') | KeyCode::Up);
        match m {
            Modal::Finder(mut fd) => match k.code {
                KeyCode::Esc => {}
                // ctrl-o: straight to its pane, as enter on its row would
                KeyCode::Char('o') if ctrl => {
                    if let Some(c) = fd.selected().cloned() {
                        if self.land(&c.row_id, c.member.as_ref()) {
                            return self.jump();
                        }
                        self.notify(format!("{} is not in the list now", c.text.split("  ").next().unwrap_or_default()), st(mono::WARN));
                    }
                }
                KeyCode::Enter => {
                    if let Some(c) = fd.selected().cloned() {
                        if !self.land(&c.row_id, c.member.as_ref()) {
                            self.notify(format!("{} is not in the list now", c.text.split("  ").next().unwrap_or_default()), st(mono::WARN));
                        }
                    }
                }
                KeyCode::Up => {
                    fd.step(-1);
                    self.modal = Some(Modal::Finder(fd));
                }
                KeyCode::Down => {
                    fd.step(1);
                    self.modal = Some(Modal::Finder(fd));
                }
                KeyCode::Char('p') if ctrl => {
                    fd.step(-1);
                    self.modal = Some(Modal::Finder(fd));
                }
                KeyCode::Char('n') if ctrl => {
                    fd.step(1);
                    self.modal = Some(Modal::Finder(fd));
                }
                KeyCode::Char('u') if ctrl => {
                    fd.clear();
                    self.modal = Some(Modal::Finder(fd));
                }
                // the noise toggles (#14): kept for the next finder and the next run
                KeyCode::Char(c) if ctrl && fd.flip(c) => {
                    self.finder = fd.toggles;
                    self.modal = Some(Modal::Finder(fd));
                }
                KeyCode::Backspace => {
                    fd.pop();
                    self.modal = Some(Modal::Finder(fd));
                }
                KeyCode::Char(c) if !ctrl => {
                    fd.push(&c.to_string());
                    self.modal = Some(Modal::Finder(fd));
                }
                _ => self.modal = Some(Modal::Finder(fd)),
            },
            Modal::Help { scroll } => match k.code {
                KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('?') => {}
                _ if down => self.modal = Some(Modal::Help { scroll: (scroll + 1).min(self.panel_rows.get().0) }),
                _ if up => self.modal = Some(Modal::Help { scroll: scroll.min(self.panel_rows.get().0).saturating_sub(1) }),
                _ => self.modal = Some(Modal::Help { scroll }),
            },
            Modal::FleetFilter { mut sel } => match k.code {
                KeyCode::Esc | KeyCode::Enter | KeyCode::Char('f') | KeyCode::Char('q') => {}
                _ if down => {
                    sel = (sel + 1).min(FleetState::ALL.len() - 1);
                    self.modal = Some(Modal::FleetFilter { sel });
                }
                _ if up => self.modal = Some(Modal::FleetFilter { sel: sel.saturating_sub(1) }),
                KeyCode::Char(' ') | KeyCode::Char('x') => {
                    self.fleet_states[sel] = !self.fleet_states[sel];
                    self.rebuild();
                    self.modal = Some(Modal::FleetFilter { sel });
                }
                KeyCode::Char('a') => {
                    self.fleet_states = [true; 7];
                    self.rebuild();
                    self.modal = Some(Modal::FleetFilter { sel });
                }
                _ => self.modal = Some(Modal::FleetFilter { sel }),
            },
            Modal::Needs { items, mut sel } => match k.code {
                KeyCode::Esc | KeyCode::Char('!') | KeyCode::Char('q') => {}
                _ if down => {
                    sel = (sel + 1).min(items.len().saturating_sub(1));
                    self.modal = Some(Modal::Needs { items, sel });
                }
                _ if up => self.modal = Some(Modal::Needs { items, sel: sel.saturating_sub(1) }),
                KeyCode::Enter => {
                    if let Some(it) = items.get(sel) {
                        let id = Id(it.row_id.trim_start_matches("M:").to_string());
                        let row = it.row_id.clone();
                        self.reveal(&row, Some(&id));
                    }
                }
                KeyCode::Char('o') if ctrl => {
                    if let Some(it) = items.get(sel) {
                        let id = Id(it.row_id.trim_start_matches("M:").to_string());
                        let row = it.row_id.clone();
                        self.reveal(&row, Some(&id));
                        if self.current().is_some_and(|r| r.node.id == row) {
                            return self.jump();
                        }
                    }
                }
                _ => self.modal = Some(Modal::Needs { items, sel }),
            },
            Modal::Issues { mut sel } => {
                let issues = self.issues();
                match k.code {
                    KeyCode::Esc | KeyCode::Char('i') | KeyCode::Char('q') => {}
                    _ if down => {
                        sel = (sel + 1).min(issues.len().saturating_sub(1));
                        self.modal = Some(Modal::Issues { sel });
                    }
                    _ if up => self.modal = Some(Modal::Issues { sel: sel.saturating_sub(1) }),
                    KeyCode::Char('y') if !ctrl => {
                        match issues.get(sel).and_then(|i| i.fix.clone()) {
                            Some(fix) => {
                                copy_to_clipboard(&fix);
                                self.notify(format!("Yanked {fix}"), st(mono::BUSY));
                            }
                            None => self.notify("This issue has no fix command.", st(mono::WARN)),
                        }
                        self.modal = Some(Modal::Issues { sel });
                    }
                    // enter: its row; ctrl-o: its member's pane, as enter on that row
                    _ if k.code == KeyCode::Enter || (ctrl && k.code == KeyCode::Char('o')) => {
                        let pane = k.code != KeyCode::Enter;
                        if let Some(i) = issues.get(sel) {
                            match &i.id {
                                Some(id) => {
                                    let row = match id.role() {
                                        Role::Admiral if self.member(id).is_none() => format!("F:{}", id.0),
                                        _ => format!("M:{}", id.0),
                                    };
                                    self.reveal(&row, Some(id));
                                    if pane && self.current().is_some_and(|r| r.node.id == row) {
                                        return self.jump();
                                    }
                                }
                                None if i.code == "stowaway" => {
                                    self.show_stowaways = true;
                                    self.rebuild();
                                    self.goto_id("STOW");
                                }
                                None => self.notify("This issue is about the machine, not one row.", st(mono::WARN)),
                            }
                        }
                    }
                    _ => self.modal = Some(Modal::Issues { sel }),
                }
            }
            Modal::Menu { title, items, mut sel, detail } => {
                let pick = match k.code {
                    KeyCode::Esc | KeyCode::Char('q') => return None,
                    // the detail panel with the actions scrolls; a control
                    // key never picks an entry
                    KeyCode::Char('e') if detail && ctrl => {
                        self.detail_scroll += 1;
                        None
                    }
                    KeyCode::Char('y') if detail && ctrl => {
                        self.detail_scroll = self.detail_scroll.saturating_sub(1);
                        None
                    }
                    KeyCode::PageDown if detail => {
                        self.detail_scroll += DETAIL_PAGE;
                        None
                    }
                    KeyCode::PageUp if detail => {
                        self.detail_scroll = self.detail_scroll.saturating_sub(DETAIL_PAGE);
                        None
                    }
                    KeyCode::Char(_) if ctrl => None,
                    _ if down => {
                        sel = (sel + 1).min(items.len().saturating_sub(1));
                        None
                    }
                    _ if up => {
                        sel = sel.saturating_sub(1);
                        None
                    }
                    KeyCode::Enter => items.get(sel).cloned(),
                    KeyCode::Char(c) => items.iter().find(|i| i.key == c).cloned(),
                    _ => None,
                };
                match pick {
                    Some(it) => match it.enabled {
                        Ok(()) => return self.run_menu(it.action),
                        Err(why) => {
                            self.notify(format!("{}: not available. {why}", it.label), st(mono::WARN));
                            self.modal = Some(Modal::Menu { title, items, sel, detail });
                        }
                    },
                    None => self.modal = Some(Modal::Menu { title, items, sel, detail }),
                }
            }
            Modal::Confirm(p) => match k.code {
                KeyCode::Char('y') | KeyCode::Enter if p.plan.ok() && !ctrl => {
                    if !self.ctx.live {
                        self.notify(format!("{}: demo data, nothing ran. The plan above is what core would do.", p.act.word()), st(mono::WARN));
                        return None;
                    }
                    return Some(Effect::Run(p));
                }
                KeyCode::Esc => {}
                KeyCode::Char('n') | KeyCode::Char('q') if !ctrl => {}
                _ => {
                    let (max, view) = self.panel_rows.get();
                    let page = view.saturating_sub(1).max(1);
                    let at = self.detail_scroll.min(max);
                    match k.code {
                        KeyCode::PageDown => self.detail_scroll = (at + page).min(max),
                        KeyCode::PageUp => self.detail_scroll = at.saturating_sub(page),
                        KeyCode::Down | KeyCode::Char('j') => self.detail_scroll = (at + 1).min(max),
                        KeyCode::Up | KeyCode::Char('k') => self.detail_scroll = at.saturating_sub(1),
                        KeyCode::Char('e') if ctrl => self.detail_scroll = (at + 1).min(max),
                        KeyCode::Char('y') if ctrl => self.detail_scroll = at.saturating_sub(1),
                        _ => {}
                    }
                    self.modal = Some(Modal::Confirm(p));
                }
            },
            Modal::Message { plan, mut text, output, back } => {
                let (max, view) = self.panel_rows.get();
                let page = view.saturating_sub(1).max(1);
                let up = |n: usize| (back + n).min(max);
                let down = |n: usize| back.min(max).saturating_sub(n);
                match k.code {
                    KeyCode::Esc => {}
                    KeyCode::Enter => {
                        if nimitz_mux::strip_controls(&text).trim().is_empty() {
                            self.notify("Nothing to send: the message is empty once control characters are removed.", st(mono::WARN));
                            self.modal = Some(Modal::Message { plan, text, output, back });
                        } else {
                            self.send_message(&plan, &text);
                        }
                    }
                    KeyCode::Backspace => {
                        text.pop();
                        self.modal = Some(Modal::Message { plan, text, output, back });
                    }
                    KeyCode::PageUp => self.modal = Some(Modal::Message { plan, text, output, back: up(page) }),
                    KeyCode::PageDown => self.modal = Some(Modal::Message { plan, text, output, back: down(page) }),
                    KeyCode::Up => self.modal = Some(Modal::Message { plan, text, output, back: up(1) }),
                    KeyCode::Down => self.modal = Some(Modal::Message { plan, text, output, back: down(1) }),
                    KeyCode::Char('y') if ctrl => self.modal = Some(Modal::Message { plan, text, output, back: up(1) }),
                    KeyCode::Char('e') if ctrl => self.modal = Some(Modal::Message { plan, text, output, back: down(1) }),
                    KeyCode::Home => self.modal = Some(Modal::Message { plan, text, output, back: max }),
                    KeyCode::End => self.modal = Some(Modal::Message { plan, text, output, back: 0 }),
                    KeyCode::Char('u') if ctrl => self.modal = Some(Modal::Message { plan, text: String::new(), output, back }),
                    KeyCode::Char(c) if !ctrl => {
                        text.push(c);
                        self.modal = Some(Modal::Message { plan, text, output, back });
                    }
                    _ => self.modal = Some(Modal::Message { plan, text, output, back }),
                }
            }
            Modal::Form(form) if matches!(k.code, KeyCode::PageUp | KeyCode::PageDown) => {
                // a long form's rows past its fields: what core says, the plan
                let page = self.panel_rows.get().1.saturating_sub(1).max(1) as i64;
                self.modal = Some(Modal::Form(form));
                self.panel_scroll(if k.code == KeyCode::PageDown { page } else { -page });
            }
            Modal::Form(mut form) => {
                self.detail_scroll = 0;
                let r = form.on_key(k);
                if let Some(b) = &self.bundle {
                    form.validate(&self.ctx.env, &b.snap);
                }
                match r {
                    FormKey::Cancel => {}
                    FormKey::Stay => self.modal = Some(Modal::Form(form)),
                    FormKey::Editor => {
                        let editable = matches!(form.focused().kind, crate::forms::FieldKind::Long | crate::forms::FieldKind::Text);
                        self.modal = Some(Modal::Form(form));
                        if editable {
                            return Some(Effect::Editor);
                        }
                    }
                    FormKey::Submit => {
                        if form.ok() {
                            let p = form.pending();
                            self.confirm(p);
                        } else {
                            self.notify("The form has errors; fix the fields marked in red.", st(mono::ERROR));
                            self.modal = Some(Modal::Form(form));
                        }
                    }
                }
            }
        }
        None
    }

    /// Scroll the popup that keeps its place in `detail_scroll`, `by` rows.
    pub(crate) fn panel_scroll(&mut self, by: i64) {
        let max = self.panel_rows.get().0;
        self.detail_scroll = (self.detail_scroll.min(max) as i64 + by).clamp(0, max as i64) as usize;
    }

    fn send_message(&mut self, plan: &MessagePlan, text: &str) {
        if !self.ctx.live {
            self.notify(format!("demo data: would type into {}'s pane {}", plan.via, plan.pane.pane_id), st(mono::WARN));
            return;
        }
        let body = actions::message_text(text);
        // what was sent, refused or failed stays in the action log (#13),
        // after the notification line has moved on
        let sent = format!("{} via {}: {}", plan.to, plan.via, nimitz_mux::sanitize_text(text));
        // where the machine checks providers: only to a member whose current
        // session is on record on it (#12)
        let live = self.bundle.as_ref().and_then(|b| actions::find_member(&b.snap, &plan.id)).and_then(|m| m.session.clone());
        if let Err(i) = nimitz_core::provider::delivery_gate(&self.ctx.env, &plan.id, live.as_ref()) {
            actions::log(&self.ctx.env, "message refused", &format!("{sent} ({}: {})", i.code, i.message));
            self.notify(format!("Not sent to {}: {} ({}); nothing was typed", plan.via, i.message, i.code), st(mono::ERROR));
            return;
        }
        if let Some(job) = &plan.attach_job {
            let check = nimitz_mux::attach_check(self.ctx.mux.as_ref(), &plan.pane, job);
            if check != nimitz_mux::AttachCheck::Exact {
                let why = check.refusal(&plan.pane.pane_id, job);
                actions::log(&self.ctx.env, "message refused", &format!("{sent} ({why})"));
                self.notify(format!("Not sent to {}: {why}; nothing was typed", plan.via), st(mono::ERROR));
                return;
            }
        }
        match self.ctx.mux.type_text(&plan.pane, &body) {
            Ok(()) if plan.attach_job.is_some() && nimitz_mux::typed_into_view(self.ctx.mux.as_ref(), &plan.pane) => {
                actions::log(&self.ctx.env, "message failed", &format!("{sent} (typed into the agent view: an /exit raced the typing)"));
                self.notify(format!("Typed into {}'s pane {}, but it runs the agent view now (an /exit raced the typing): check it for a dispatched session", plan.via, plan.pane.pane_id), st(mono::ERROR));
            }
            Ok(()) => {
                actions::log(&self.ctx.env, "message", &sent);
                self.notify(format!("Sent to {}", plan.to), st(mono::BUSY));
            }
            Err(e) => {
                actions::log(&self.ctx.env, "message failed", &format!("{sent} ({e})"));
                self.notify(format!("Not sent to {}: {e}", plan.via), st(mono::ERROR));
            }
        }
    }

    /// The form field `$EDITOR` edits, its current text.
    pub fn editor_text(&self) -> Option<String> {
        match &self.modal {
            Some(Modal::Form(f)) => Some(f.focused().value.clone()),
            _ => None,
        }
    }

    pub fn editor_done(&mut self, text: String) {
        let snap = self.bundle.as_ref().map(|b| b.snap.clone());
        if let Some(Modal::Form(f)) = &mut self.modal {
            let i = f.focus;
            f.fields[i].value = text.trim_end_matches('\n').to_string();
            if let Some(s) = &snap {
                f.validate(&self.ctx.env, s);
            }
        }
    }

    /// Run loop, step 1 (main thread): open panes. `Ok` means apply may follow.
    pub fn begin(&mut self, p: &Pending) -> Result<(), String> {
        actions::log(&self.ctx.env, p.act.word(), &p.command);
        match actions::open_panes(&self.ctx, p) {
            Err(e) => {
                self.notify(format!("{}: {e}", p.act.word()), st(mono::ERROR));
                return Err(e);
            }
            Ok(opened) if p.layout.is_some() => {
                actions::log(&self.ctx.env, "layout result", &format!("{} pane(s)", opened.len()));
            }
            Ok(_) => {}
        }
        self.busy = Some(format!("{} ...", p.command));
        Ok(())
    }

    /// Run loop, step 2: the worker's outcome.
    pub fn finish(&mut self, p: &Pending, o: &Outcome) {
        self.busy = None;
        let (ok, msg) = actions::outcome_text(p, o);
        actions::log(&self.ctx.env, &format!("{} result", p.act.word()), &msg);
        self.notify(msg, if ok { st(mono::BUSY) } else { bold(mono::ERROR) });
    }

    /// Counts for the top bar: (fleets, live, need you, errors, warnings).
    pub fn counts(&self) -> (usize, usize, usize, usize, usize) {
        let Some(b) = &self.bundle else { return (0, 0, 0, 0, 0) };
        // stowaways are live sessions too
        let mut live = b.snap.stowaways.iter().filter(|s| s.pid.is_some()).count();
        let mut need = 0;
        for f in &b.snap.fleets {
            for m in crate::view::fleet_members(f) {
                live += crate::view::member_live(m) as usize;
                need += (m.status == Status::NeedsYou) as usize;
            }
        }
        let issues = all_issues(&b.snap);
        let errors = issues.iter().filter(|i| i.severity == Severity::Error).count();
        let warns = issues.iter().filter(|i| i.severity == Severity::Warn).count();
        (b.snap.fleets.len(), live, need, errors, warns)
    }
}

/// What the adopt form offers for a stowaway (M25): the identity its name
/// spells when the name is a fleet address; else the ship whose folder holds
/// it; else a `F/SQ/<ship>` placeholder for the squadron or fleet whose
/// folders hold it.
fn adopt_suggestion(snap: &nimitz_core::Snapshot, sid: &str) -> Option<String> {
    let s = snap.stowaways.iter().find(|s| s.session_id == sid)?;
    if let Some(id) = nimitz_core::sessions::id_from_name(&s.name) {
        return Some(id.0);
    }
    let same = |c: &str| c.trim_end_matches('/') == s.cwd.trim_end_matches('/');
    for f in &snap.fleets {
        for sq in &f.squadrons {
            if let Some(ship) = sq.ships.iter().find(|m| m.cwd.as_deref().is_some_and(same)) {
                return Some(ship.id.0.clone());
            }
            if sq.commodore.cwd.as_deref().is_some_and(same) {
                return Some(format!("{}/<ship>", sq.id.0));
            }
        }
    }
    nimitz_core::snapshot::stowaway_fleet(snap, s).map(|f| format!("{f}/<squadron>/<ship>"))
}

// ------------------------------------------------------------------ clipboard

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in data.chunks(3) {
        let b = [c[0], *c.get(1).unwrap_or(&0), *c.get(2).unwrap_or(&0)];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        for i in 0..4 {
            if i <= c.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// OSC 52 (reaches the outer terminal through Herdr and tmux), plus pbcopy when there.
/// Off under `cargo test` so tests never touch the clipboard.
fn copy_to_clipboard(s: &str) {
    if cfg!(test) || std::env::var_os("ADMIRALTY_NO_CLIPBOARD").is_some() {
        return;
    }
    use std::io::Write;
    let _ = write!(std::io::stdout(), "\x1b]52;c;{}\x07", base64(s.as_bytes()));
    if let Some(pb) = nimitz_core::env::which("pbcopy") {
        if let Ok(mut c) = std::process::Command::new(pb).stdin(std::process::Stdio::piped()).spawn() {
            if let Some(mut stdin) = c.stdin.take() {
                let _ = stdin.write_all(s.as_bytes());
            }
            let _ = c.wait();
        }
    }
}
