# admiralty

The TUI where you watch and control every claude-nimitz fleet on this machine.
It reads `nimitz_core::snapshot::snapshot` (plus core's `check` and session
issues) and the multiplexer's panes (`nimitz-mux`); every action is a core plan
(`sessions::plan_*`, `config::plan_*`) shown in full before it runs. It parses
no Claude Code files itself.

![overview](../../docs/img/admiralty-wide.png)

## Run

```
admiralty                          # this machine (NIMITZ_* env, contracts.md section 2)
admiralty --sandbox DIR            # a fake world: `admiralty sandbox create DIR` first
admiralty --demo                   # fixture data with a multiplexer; nothing runs
admiralty --demo-monitor           # fixture data, no multiplexer
admiralty dump [--width N] [...]   # the list as plain text
admiralty --exit-after-jump        # quit once a pane jump lands (ADMIRALTY_EXIT_AFTER_JUMP=1; the Herdr plugin sets it)
admiralty serve [--port N] [...]   # the side-panel web GUI on 127.0.0.1 (see Web GUI)
```

`ADMIRALTY_ICONS=ascii` for a terminal without a Nerd Font, `ADMIRALTY_MOUSE=0`
to leave the mouse to the terminal. Folds, filters and
the fleet tab are saved to `$NIMITZ_STATE/admiralty-ui.json` (`ADMIRALTY_STATE`
moves it). Actions are logged to `$NIMITZ_STATE/admiralty-actions.log`.

## Web GUI

```
admiralty serve                        # http://127.0.0.1:7690/?t=TOKEN, this machine's fleets
admiralty serve --port 7691            # another port, kept for every later start
admiralty serve --port 0               # a free port, this time
admiralty serve --new-token            # a new token, kept (the old URL stops working)
admiralty serve --demo                 # fixture data; plans are shown, nothing runs
admiralty serve --fixture FILE | --sandbox DIR
        [--token T] [--interval SECS] [--open]
```

<p>
<img src="../../docs/img/admiralty-web.png" width="320" alt="the fleet: one capsule row per member, squadrons as groups, the quick switch and the filters at the bottom">
<img src="../../docs/img/admiralty-web-needs.png" width="320" alt="the needs-you view: each waiting member's question joined to its row">
</p>

The same fleets as the TUI, in any browser or a host's pane. Its layout follows
Nelson's Flagbridge (`plans/admiralty-flagbridge-alignment.md`): one capsule
row per member, all the same height, its tint and hairline the member's status;
indentation for rank, squadrons as groups; on the right, in fixed slots, issue,
run time, a context ring, the model's mark and a details button. A click on a
member's row goes to its pane (none: `nimitz open`, confirmed), and never
folds; a click on a commodore's or crewed ship's rank icon
folds its ships or crew; the details button opens one row's panel (what it
said, its question, its details and actions), drawn as part of the row. The
quick switch and the filters fold at the bottom, above the status bar; the
header holds the fleet tabs, the weekly usage ring and the name search. Each filter chip is one kind of row (needs you, broken, warning, busy,
idle, stopped, unknown, stowaways, done crew; every row is exactly one), and
a pressed chip means that kind is on screen. A click shows or hides it; a
right click shows only that kind, and a second right click puts every chip
back. A hidden row's parent that still leads to a shown row stays, faded.
A member's crew done over 30 min ago fold into one `+N done` row below its
other crew, as in the TUI (the server marks them with the TUI's rule:
`view::folded_crew_ids`). A click or enter on the row, or `z` on the member
or one of its crew, opens or closes it; the open ones are kept in the
browser. The done crew chip opens every `+N done`; a name search finds a
crew in a closed one.
It prints its URL; `--open` opens it in the system browser. It refreshes every
`--interval` seconds (2) and pushes each change to the page. ctrl-c (or
SIGTERM) stops it.

- **Its URL stays the same.** A live server keeps its port and token in
  `$NIMITZ_STATE/admiralty-serve.json` (mode 0600, this machine's own) and
  takes them again at its next start, so a bookmark or a forwarded port
  keeps working after a restart or a reboot. The first start takes port 7690
  and a new token; `--port N` (not 0) and `--token T` replace the kept ones,
  `--new-token` makes a new one. While it runs, the file also names its
  process and URL. A server an older admiralty started is taken over the
  first time nimitz sees it: its port and token become the kept ones.
- **nimitz starts it.** Every `nimitz` command but the hook makes sure one
  runs on this machine: when none does, it starts `admiralty serve` in the
  background (the `admiralty` beside nimitz, else on PATH, else in
  `~/.cargo/bin`), detached, with an env that names no member, pane or
  Claude Code session (it finds the Herdr server from the fleet's record, as
  one started over ssh; the user's own settings, a provider or a proxy,
  pass). Its output goes to `$NIMITZ_STATE/admiralty-serve.log` (mode 0600:
  it holds the URL).
  The command says so in one line on stderr and goes on; a start that does
  not come up is tried again 10 minutes later. Where one runs, the check is
  one small file read. `nimitz doctor` shows its URL, or why it is not
  running. `nimitz machine set <label> --admiralty-web off` stops the one that
  runs and keeps it off on that machine (`on`, the default, undoes it); `NIMITZ_ADMIRALTY_WEB=0`
  keeps it off for one process. A sandbox's env and a development build (in
  cargo's target folder) never start it.
- **Discovery.** While it runs, `$NIMITZ_STATE/admiralty-web.json` (mode 0600,
  this machine's own; 0.7.26 and older wrote it to `$NIMITZ_HOME`, where a
  synced home made conflicted copies, and a new server removes those)
  holds `{url, port, token, pid, started_at}`; it is removed on exit. A second
  server never replaces a live one's file. A host that starts the server can
  pass `--token` instead.
- **Security.** It listens on 127.0.0.1 only. Every `/api/*` call needs the
  token (`X-Admiralty-Token`, or `t=` for the event stream); the page reads it
  from its own `?t=`. A `Host` other than 127.0.0.1, localhost or [::1] is
  refused (DNS rebinding). Stop, rm, remove and sweep run only after their
  plan: the page asks `/api/act` for the plan, shows it, and confirms with the
  plan's id (good for 120 s, once).
- **Endpoints.** `GET /healthz` (200 `ok`, no token: a readiness probe);
  `GET /` (the page); `GET /api/model` (the view model, JSON); `GET
  /api/events` (Server-Sent Events: `model` on each change, then `ops` (the
  commands the page started) whenever one changes; a heartbeat every 15 s); `POST /api/act {target, act, confirm, plan_id}` (target `F/SQ/SHIP`,
  `fleet:F`, `squadron:F/SQ` or `stowaway:<session>`; act `start`, `stop`,
  `relaunch`, `open`, `sweep`, `rm`, `remove`, `adopt` (with `as`), `up`,
  `restore`, `layout`); `POST /api/message {member, text}` (`nimitz signal`;
  Approve and Deny send `yes` and `no`); `POST /api/jump {member}` (focuses
  its pane); `POST /api/quick {slot, member}` (a quick switch slot, `1`..`0`;
`member: null` empties it; written to the TUI's state file, so both share the
slots). Actions use the TUI's plans and go to the same action log.
- **Ops.** A confirmed act and a message run on their own thread: the call
  answers at once (202, with the op's id), and the ops panel, above the quick
  switch, shows each one (planning, running, done or failed, with its time)
  until 45 s after it ends. A confirm within 30 s of its plan runs that plan as
  shown; an older one is planned again first. Each `nimitz` call costs 2-4 s
  (it loads the whole fleet picture cold), so the plan the page asks for first
  still takes that long; the panel shows it as planning.
- **Acto.** When the jump (or an `open`) focuses a Herdr pane and Herdr runs
  inside Acto, the Acto pane that shows that Herdr session comes to the front
  too: Acto's endpoint from `~/.acto/sessions/<id>/endpoint.json`, its token
  from `~/.acto/token`, at most 3 s. `ADMIRALTY_ACTO_PANE` (`pane` or
  `pane/tab`) names the pane instead. No Acto running: nothing happens.
- **Model and context.** For each live member, the last 256 KB of its
  transcript (`~/.claude/projects/<folder>/<session>.jsonl`) give the last
  assistant message's model and usage: context used is its input, cache
  creation and cache read tokens, out of 1M for Claude models from the 4.6 generation on, an id with
  `[1m]`, or more than 200k used; else 200k (Haiku 4.5, Opus and Sonnet 4.5
  and older, models that are not Claude). A transcript is read again only when its
  size or mtime changes. Cost is not collected. `?demo=1` shows the design's
  own mock page.
- **Usage limits.** The ring in the header shows the weekly limit, or the
  5-hour one from 80%, read from `$NIMITZ_HOME/usage.json`. nimitz cannot see
  Claude Code's limits itself; Claude Code gives them only to a status-line
  command, as `rate_limits` (Pro, Max and Ultra plans, after the first reply).
  So the file is written by yours:

  ```json
  {"captured_at": 1796000000,
   "rate_limits": {"five_hour": {"used_percentage": 64, "resets_at": "2026-11-29T23:45:00Z"},
                   "seven_day": {"used_percentage": 38, "resets_at": null}}}
  ```

  `rate_limits` is the status-line input's object, verbatim (Claude Code
  2.1.332: `five_hour` and `seven_day`, each `{used_percentage, resets_at}`).
  `used_percentage` is 0 to 100; `resets_at` is an ISO 8601 time, unix
  seconds, or null; a missing window is shown as absent. Older than 15
  minutes, the ring dims and its popover says it is stale; with no file, the
  ring is empty (`—`). Two lines in your status-line script (it gets the
  status-line JSON on stdin; needs `jq`):

  ```sh
  input=$(cat); f="${NIMITZ_HOME:-$HOME/.claude-nimitz}/usage.json"
  echo "$input" | jq -c '{captured_at: (now|floor), rate_limits: (.rate_limits // {})}' > "$f.tmp" && mv "$f.tmp" "$f"
  ```

  (then print your status line as before, from `$input`).
- **The context window as Claude Code reports it.** The transcript holds the
  tokens used, not the window size, so the same status-line command can save
  each session's `context_window` to `$NIMITZ_HOME/ctx/<session_id>.json`:

  ```json
  {"captured_at": 1796277043, "model": "claude-opus-5-5", "context_window_size": 1000000, "used_percentage": 18}
  ```

  When the file exists, its window replaces the guessed one, and its
  `used_percentage` is shown while it is newer than the transcript's last
  write; else the transcript's tokens over its window. Crew have no status
  line: a crew member on its ship's model takes the ship's window. One more
  line after the two above:

  ```sh
  sid=$(echo "$input" | jq -r .session_id); mkdir -p "${f%/*}/ctx"; echo "$input" | jq -c '{captured_at: (now|floor), model: .model.id, context_window_size: .context_window.context_window_size, used_percentage: .context_window.used_percentage}' > "${f%/*}/ctx/$sid.json"
  ```

## Layout

- Two status rows at the bottom, no key row. The ADMIRALTY row: fleets, live
  sessions, how many need you, error and warning counts, the multiplexer (or a
  MONITOR-ONLY badge), and `? keys` at its right (`q` quit is in the `?`
  panel). The row under it: `Nimitz: v0.7.5` (`Nimitz: vY (admiralty vX,
  mismatch)` as a warning when it is not Admiralty's own, `Nimitz: …` until
  `nimitz --version` answers, `Nimitz: ?` when it does not within 5 s),
  `Claude Code: v2.1.296 (supported)` (out of range: `(unsupported)` as an
  error, `(newer than tested, ...)` as a warning; `Claude Code: not found`), `Machine: west-box`, and the local date and time flush right
  (`2026-10-14 15:42`). When no refresh has landed for three intervals,
  `stale 12s` (a warning) sits before the clock; otherwise the refresh is not
  shown. At 80 columns and below both shorten (`v0.7.5  CC v2.1.296
  west-box ... 10-14 15:42`; narrower still, `15:42`).
- The row under the fleet tabs is blank (no column names).
- A tab bar on the top line: one tab per fleet (`1 HOME  2 MAIN ...`, with
  `!n` where members need you), then `unassigned` when a stowaway sits under the
  nimitz home in no fleet's folders. A tab shows only its fleet. `tab` /
  `shift-tab` step through them, `1`-`9` pick one; a jump to a row on another
  tab (`!`, `i`) shows that tab; a `/` search spans every fleet.
- Colours are theme A, "Monokai refined" (`docs/design/admiralty-ui`): five
  hues with one meaning each (pink needs you, the only filled chip; orange
  error; yellow warning and legacy; green busy; cyan focus, key hints and fix
  commands) and four neutral steps (faint not started, muted ages and paths,
  body text and idle, bright live names). Every section's bar is filled with
  its status colour, its text dark; on the cursor the text is underlined and
  the bar's ends turn cyan. On the cursor row, faint and muted text is lifted.
- The fleet's tab carries its state word and its `icon n / icon n` status and
  issue counts (info issues are not counted; under 100 columns only needs-you
  and errors). The other tabs show how many need you.
- Every section is a bar over a box of its rows, in one grammar:
  `▾ <crown> MAIN   <glyph> idle ...   KB ✓ 3m · 142 pages   <flag> 2`,
  `▾ <flag> MAIN/ARGOS   <glyph> busy ...   <ship> 3`,
  `▾ <stowaway> STOWAWAYS   no labels — adopt or remove ...   <stowaway> 2`.
  The title is the path. The state starts in the member rows' STATUS
  column, glyph over glyph. On the right is one count with its icon and no
  words: the fleet's squadrons, a squadron's ships, the stowaways. The icons
  line up down the list. The fleet's bar is its admiral's section: the
  admiral and its crew sit under it in a thick box (squadrons and stowaways
  get rounded ones). Folding it folds the fleet, and `x` on it has the
  fleet's actions and, beside them, the fleet's detail with its knowledge
  base in full. A fleet whose config does not load shows its error in full
  at the top of its box.
- A bar's colour is the worst in its section, in this order: pink needs you,
  orange error (an issue at Error, or a config that does not load), yellow
  warning (an issue at Warn), green busy, else neutral (idle, stopped, parked,
  not started; info issues do not count), a muted grey that still reads as a
  bar. A squadron's state glyph is the rows' (needs you, an issue mark for
  broken, busy, idle, stopped for no commodore, off for inactive). The text
  and the icons on the bar are dark (`INK`, at least 5.9:1 on every fill).
  A bar leaves a part out only when it would not fit (the KB's details
  first, then the KB, then the count); it never wraps.
- The fleet bar's KB, on the right before its count: `KB ✓ <age of the last
  commit> · <N pages>` in step, `KB ⚠ <n> edits` not committed, `KB ✗
  conflict` while a rebase or merge is under way, `KB ↑<n>` commits not
  pushed (as of the last fetch; Admiralty never fetches), `KB –` no KB on
  this machine. Read from the local clone at most every 30 s, off the
  drawing thread.
- The box sides stay neutral. Ships are rows; crew, tasks and extra job rows sit under their
  member with tree guides. Crew show while running and for 30 minutes after
  they finish (a nested crew follows its parent; a running one keeps its
  parent in view); older ones fold into one `+N done` row per
  member, which `z` opens and closes, kept in the saved
  state.
- Status motion (in the live loop only): a busy member's status glyph spins (a
  pie that fills; `| / = \` in ASCII), one waiting on a background shell turns
  an hourglass at a quarter of the speed, a running crew's glyph spins dimmer,
  the needs-you chip breathes once a second, and a squadron whose status gets
  worse (a warning, an error, needs you) pulses its bar once; parked has its
  own glyph. It runs on its own 100 ms tick only while something moves and no
  dialog is open, never refreshes or calls nimitz, and never moves a column.
  `v` turns it off (saved); `NIMITZ_NO_ANIM=1` or `NO_COLOR` keep it off;
  `admiralty dump` and the tests are always still. `cargo run --example
  anim_frames -- <dir> <cols> <rows> <frames>` writes the frames' cells as
  JSON, for a preview GIF drawn with a fixed-grid font.
- Spacing: a blank line between the boxes, a column of padding inside each,
  two spaces between columns. It is the first thing to go: below 71 columns
  (where it would cost NAME or DETAIL their room) the padding and gaps go, and
  the blank lines go whenever the list does not fit the height.
- A STOWAWAYS box for unlabelled sessions in fleet scope, on the tab of
  the fleet that holds them (a member's folder, else the fleet's own folder,
  else the fleet its `legacy` issue names; `unassigned` otherwise). A session of
  the old fleet-skill fleets (issue `legacy`) has its own yellow history marker,
  and `x` then `d` adopts it as the identity its fix names.
- Counts read `icon n` (`!2 / *3 / -1`: needs you, busy, idle ...; triangles
  are errors and warnings, orange and yellow on the tab, told apart by their
  shape on a filled bar), right-aligned as a group; under 100 columns only
  needs-you and errors stay. A Nerd Font icon has a blank cell before its
  number, so a terminal that draws it two cells wide does not cover the
  number. `?` has a legend for every icon.
- Columns NAME / STATUS / AGE / DETAIL line up across all boxes (the kind is in
  row's detail, under `x`). NAME, STATUS and AGE grow to 29, 14 and 5
  columns and stop there; DETAIL takes all the rest, however wide the
  terminal (NAME is 20 at 80 columns). A name too long for NAME ends in `…`
  (in a search, a full name is cut from the left instead). NAME starts with the pane dot (green working, pink
  blocked, grey done, plain idle, faint unknown), the tree guides, the fold
  marker and the kind icon (admiral, commodore, ship, crew, teammate, stowaway,
  copy; a task's status); no issue mark there. DETAIL starts with the issue
  glyph, coloured by severity, and the issue codes; then what a member needing
  you waits for, or `N crew busy` (`, N failed`); else its topic, the one line Claude Code
  keeps on what the job is doing (a finished job's result); an `unknown`
  member, its first reason. The reasons for a status are in the row's detail
  (under `x`).
- Crew and tasks read like members: NAME who (a crew's own name, a
  teammate's, else its agent type without a plugin prefix: `code-reviewer`
  for `feature-dev:code-reviewer`; a task's `#id` and its owner), DETAIL what
  it does (the crew's description, after its Workflow phase; the task's
  subject), STATUS in the member glyphs: busy (its log written in the last
  90 s), idle (a teammate between turns), done, failed (the log's last entry
  is an API error; only its last 16 KiB are read); a task busy, done or
  pending. `/` matches a crew's name, description or type.
- Crew: a member's subagents under it. The agents a Workflow run started sit
  under one row per run (the workflow's name, else its `wf_` run id; live /
  total; the newest agent's phase), open while one of them runs. A run, like a
  crew, folds into `+N done` once all its agents finished over 30 min ago.
- The row's detail is with its actions: `x` opens the actions menu with a
  panel beside it (below it under 120 columns). Its title is the row's path, as
  the bars name it (`MAIN`, `MAIN/ARGOS`, `MAIN/ARGOS/BOLT`), then its status,
  WHY THIS STATUS (core's reasons), ISSUES with their
  `nimitz` fix commands and the session. The panel takes what room the menu
  leaves; a long one scrolls (`ctrl-e` / `ctrl-y` a line, `PgDn` / `PgUp`
  five), and its title says so.

## Keys

![finder](../../docs/img/admiralty-finder.png)

`space` opens the finder, a panel in the middle of the view with the selected
row's detail beside it (from 120 columns), both the same height, up to 160 by 40
and a margin. It lists every member of every fleet in tree
order, then the stowaways, in columns like the main view: NAME (the path
`MAIN/ARGOS/SIGNAL`, a stowaway's name), RANK, STATUS and, with room, TOPIC. It
also matches a member's expected name `[MAIN.ARGOS]-SIGNAL` and a stowaway's
short id, which the list doesn't show. By default it lists only the rows with a live pane and matches path, name and
status word, not the topic; the header says what is hidden and which toggles
are on (`5 / 40 · 35 without a pane  [pane] [no topic]`). One key each, kept
with the other sticky state: `ctrl-a` rows with a pane only, `ctrl-t` match
the topic too, `ctrl-s` hide stowaways, `ctrl-f` this fleet's tab only,
`ctrl-l` ships only (no leads).
Matching is fzf's (the `nucleo-matcher` crate, built in): space-separated terms
must all match (`argos busy`), a letter at a word start scores higher, and a
term that spells the path's word initials in order ranks first (`mas`:
`MAIN/ARGOS/SIGNAL`; `hgn`: `HAVEN/GALLEY/NORTH_DEV`). `up/down` or
`ctrl-n/ctrl-p` move, the matched letters are lit, and on a wide screen the
selected one's detail shows beside the list. `enter` puts the cursor on its row
(its fleet's tab, opening folds and clearing what hides it), so `enter` again
jumps to its pane; `ctrl-o` does both at once: straight to its pane, the way
`enter` on its row goes (focus the pane; a member with none gets one with
`nimitz open`, confirmed). `esc` leaves the cursor and the filter as they were.
`!` and `i` take `ctrl-o` the same way (`enter` there puts the cursor on the row).
Not shift+enter: tmux 3.4 drops it and Herdr passes it only from a terminal
speaking the kitty keyboard protocol, while `ctrl-o` arrives everywhere.

`tab/shift-tab alt-1-0` fleet tabs, `1-0` the quick switch (`#` then a digit puts the selected member in that slot, `#` then backspace takes it out; the slots show on the right once one is filled, while the list keeps 80 columns), `j/k h/l gg/G ctrl-d/u`, `z` fold / unfold (on
a member with crew done over 30 min ago: its `+N done`), `/` filter
(every fleet), `n/N`, `space` the finder, `enter` jump to the pane,
`J/K` rows with a pane, `!` waiting on you, `i` every issue (enter goes to the
row, `ctrl-o` to its pane, `y` yanks the fix), `a` start (top-down), `u` up a fleet, `A` attach a background session (ship, stowaway) in a
new Herdr tab named `F.SQ.SHIP` (the same as `nimitz open <id>`), `x` actions (every action of the row: start, open, stop, restart, sweep, rm, adopt, remove from config, message;
on a fleet band also up, `layout F/... [--ships]`, `R` muster and removing a machine; a closed one says why; sweep is
scoped to the row: member, squadron or fleet; the row's detail sits beside the menu, below it under 120 columns),
`m` message (the member's last output, scrollable, above a box typed into its own pane, a ship's too), `c` create fleet / squadron / ship, `e` edit ship, `D` remove
from config, `y` yank the session id, `I` stowaways, `f` filter squadrons by state (a note says how many are hidden), `F`
flagged only, `R` refresh, `?` the keys panel (`?` or `esc` closes it), `q` quit. `esc` closes what is open, one
thing at a time (a dialog, menu or form, the `/` name filter), and
with nothing open quits (not while an action runs: `q` quits then).

The mouse: a click selects a row, a click on its fold marker folds or
unfolds it, a double click does what `enter` does, a click on a fleet tab
shows it, and the wheel moves the view (the cursor stays on a row in view). In
a popup the wheel scrolls it; in a menu, the finder, `!`, `i` and `f` a click
selects an entry and a double click is `enter` (a click on a `[x]` in `f`
turns it over). A click outside a popup closes it when `esc` would lose nothing:
never a confirm, a form, or a message with text typed. No click runs a plan:
`y` or `enter` does. Capturing the mouse takes the terminal's own
drag-to-select: most terminals still select with shift-drag, `M` turns
capture off and on while Admiralty runs, and `ADMIRALTY_MOUSE=0` starts it off.

Every action and form shows the exact `nimitz` command and core's plan steps
(refusals with their fixes) and waits for `y`. Forms validate as you type
(names with core's rules, the rest by asking core for the plan); `ctrl-e` edits
a prompt or brief in `$EDITOR`.

Every plan comes from core: `sessions::plan_*` (removal is `plan_retire`: a
ship is stopped, its job rows removed, then the config), `config::plan_*`, and
`layout::plan` for `layout F/... [--ships]` (tabs whose session already has a pane are
dropped, the rest go to the multiplexer's `layout`).

`tests/cli_drift.rs` runs every command Admiralty shows through the real CLI
with `--plan --json` in a sandbox and compares the plans, so the two cannot
drift. `herdr-plugin/tests/e2e_admiralty_in_herdr.py` runs Admiralty in a
private Herdr server (pane dots, `m` into an admiral's pane, `A`, enter).

Inside a Herdr pane Admiralty uses that pane's Herdr server; started outside
Herdr (a terminal, a launcher) it uses the server the user's nimitz commands
recorded in `active.json`, so it sees the same panes as inside.

With no multiplexer Admiralty is monitor-only: what needs a pane is closed and
says why (starting an admiral or commodore, `up`, open, attach, jump, typing a
message); ships start, relaunch and stop as usual, and so do sweep,
rm, adopt and config changes.

A squadron whose config does not load stays on screen with an orange bar
and the error in full (file:line and the parser's words) above its members; a
fleet's, in full at the top of its admiral's box.

At 80x24 the ADMIRALTY row keeps the mux state and `? keys`, the row under it
keeps the versions and the clock, DETAIL keeps room for issue codes, the detail under `x` drops its blank lines to
show the reasons first (ctrl-e / ctrl-y, PgDn / PgUp scroll it), and help and the issues view
wrap and scroll. The first frame comes from the session files alone; `claude
agents` follows right after, and keys typed meanwhile are kept.

## Screens

`docs/img/`: `admiralty-wide`, `admiralty-issue-detail`,
`admiralty-issues-view`, `admiralty-confirm`, `admiralty-actions-menu`,
`admiralty-form`, `admiralty-fleet-menu`,
`admiralty-legacy`, `admiralty-broken-config`, `admiralty-sandbox-monitor-only`,
`admiralty-narrow`, `admiralty-80x24`, `admiralty-help`.

They are generated, never hand-taken:

```
cargo build -p admiralty -p nimitz
uv run --with pillow tools/admiralty_screens.py [--font DIR] [--only admiralty-help ...]
```

The script runs the built TUI (`--demo`, `--demo-monitor`, or a fresh
`admiralty sandbox create /tmp/adm-sb`, its ARGOS squadron.toml broken for
`admiralty-broken-config`) in a private, detached tmux server at a fixed size
(200x50; 100x30 narrow; 80x24), sends the keys that open each view, captures
the pane's cells with their 24-bit colours (`tmux capture-pane -e`) and draws
them with a JetBrainsMono Nerd Font (box drawing drawn as lines, so frames
have no gaps). NIMITZ_HOME and NIMITZ_STATE point at a temp dir; nothing reads
the real state. Each screen's size, source and keys are in its `SCREENS`
table; change a key sequence there when a view moves.
The committed screens were drawn with JetBrainsMono Nerd Font Propo (Regular
and Bold; not in this repo). A JetBrainsMono Nerd Font is found under the usual
font folders; else `--font DIR` (or `ADMIRALTY_SCREENS_FONT`) takes any Nerd
Font folder (its `-Regular.ttf`, and the `-Bold.ttf` beside it) or one .ttf. With
none the script refuses rather than draw without the icons.
