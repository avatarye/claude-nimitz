# Changelog

> **Retired.** claude-nimitz is no longer developed. It is superseded by
> [Fabrico](https://github.com/avatarye/fabrico) (repo `avatarye/fabrico`).
> This repository stays as a record of the last state.

## 0.7.30 (2026-12-22)

The final release: claude-nimitz is retired and superseded by Fabrico.
Tested with Claude Code 2.1.288 - 2.1.346. Validated on macOS (unit).

### Changed

- **The Admiralty page marks an open Herdr pane with a golden glowing rim around
  the member's badge.** It replaces the dot left of the row.

### Fixed

- **A ship whose job row ended `failed` while its transcript survived comes
  back on its own conversation.** After a reboot, Claude Code can mark a
  stopped job `failed`; `nimitz start` refused it (`lineage.broken`) and
  offered only `--force`, a cold launch that drops the conversation. Now,
  when the conversation's transcript is on disk, `start` removes the failed
  row and resumes that conversation with every flag: same id, same history.
  A `failed` row with no transcript (a job that never ran) still needs
  `--force`. Such a ship reads parked, not stopped, so `nimitz muster` after
  a reboot brings an active ship back the same way.

## 0.7.29 (2026-12-13)

Tested with Claude Code 2.1.288 - 2.1.346. Validated on macOS (unit, end-to-end, hooks, formats).

### Added

- **The Admiralty page marks members with a Herdr pane open.** A small dot
  in the indent left of a row shows that the member has a pane in Herdr
  (the one a jump goes to).
- **The Admiralty page runs acts and messages as ops, in an ops panel.** A
  confirmed act or a message answers at once and runs on its own; a panel
  above the quick switch shows each op (planning, running, done or failed,
  with its time) until 45 s after it ends. A confirm within 30 s of its plan
  runs that plan instead of planning again.

### Changed

- **A member's own pane keeps its questions, whatever carries them (rules
  v16).** The rule that a question from a member with its own open pane
  waits in that pane now covers every role, and every way it reaches
  someone: a needs-you, a report or a message. A question, a gap or an
  item waiting on the user is never asked again, made the relayer's own
  question, listed as waiting on the user, or answered; at most one line
  says it waits in that member's pane. Members ask the user only about
  decisions that are their own.

### Fixed

- **Open pane gives a ship its own tab** in its squadron's workspace (made
  when missing), instead of a split beside its commodore. A pane that opened
  before Herdr named it an agent is a success with a note, not a failure.
- **The ops rows no longer flash** on every timer tick; the toast sits above
  the ops panel, and the details panel's Stop stays on its row.
- **On Windows, Acto's bare `herdr` tab is only the fallback** for the
  default Herdr session, as on other systems, so a jump no longer brings two
  tabs forward.

### Upgrading

- Live members get rules v16 at their next prompt; nothing to run.

## 0.7.28 (2026-12-13)

Tested with Claude Code 2.1.288 - 2.1.346. Validated on macOS (unit, end-to-end, hooks, formats), the first macOS end-to-end pass since the trust and tmux fixes below.

### Changed

- **A lead's relayed message says it comes from a verified lead.** Every
  signal nimitz relays (local, to a session, or from another machine) used
  to call itself "a request, not the user's approval". When nimitz has
  verified the sender as an admiral or a commodore, it now says so, and
  leaves to the fleet's own rules whether an OK from the user that the lead
  relays is the user's approval. From anyone else it is still a request
  only. Rules v15 say the same.

### Fixed

- **The end-to-end tests need no trust dialog accepted by hand.** The
  harness and `tools/cc-validate`'s probe trust the folders they launch
  Claude Code in, and remove that trust afterwards; before, they passed
  only where `~/.cache/nimitz-e2e` had been trusted once by hand. The
  test that starts a whole fleet trusts its leads' folder the same way.
- **A machine without tmux fails only the end-to-end tests that need it.**
  Before, the first tmux call's panic was followed by a second one in the
  harness's cleanup, which aborted every test in the binary.
- **The fake Herdr's call log no longer mixes two calls in one line.** It
  wrote a line in several writes, so a server's background poll and a jump
  running at once could interleave; the Admiralty ssh jump test failed now
  and then on that.
- **`tools/cc-validate` finds tmux and Herdr on macOS.** The PATH it gives
  the tests had only `/usr/bin` and `/bin` past the user's own folders, so on
  a Mac with Homebrew the end-to-end tests found neither; it now adds
  `/opt/homebrew/bin` and `/usr/local/bin` where they exist.

## 0.7.27 (2026-12-13)

Tested with Claude Code 2.1.288 - 2.1.346. Validated on Linux (unit, end-to-end, hooks, formats); on macOS the unit suite passed but the end-to-end run did not (its temp folders were not trusted there, a gap in the test harness).

### Added

- **Signals between machines** (`docs/design/cross-machine-signal.md`).
  `nimitz signal F/SQ/SHIP@<machine> <text>` reaches a member on another
  machine of its fleet: nimitz posts it over the tailnet to that machine's
  Admiralty, which listens on its Tailscale address (port 7692) for that
  alone. The receiver delivers it only when every link holds: the sender is
  a member verified on its own machine, `tailscale whois` names the sending
  machine, and fleet.toml lets the sender run there; anything else is
  refused and logged. Unreachable, the signal waits in the sender's state
  and is tried again every 30 s for a day. `nimitz doctor` checks the
  Tailscale CLI, the listener, the macOS firewall and waiting signals.
  Rules v14 tell members how to use it.

### Fixed

- **An Acto jump focuses one tab.** When two Acto tabs show the same Herdr
  (a second window onto it, in another workspace), Admiralty's jump focused
  each in turn and left the last one's workspace in front. It now focuses
  one: the one in the workspace in front, else the first.
- **Tests never find this machine's own Herdr.** Sandboxes and the
  multiplexer tests set `NIMITZ_HERDR_INSTALL_DIRS` empty, so a Herdr
  installed in `/opt/homebrew/bin` no longer fails three tests.

- **The Admiralty web page's discovery file is this machine's.** It moved
  from `$NIMITZ_HOME/admiralty-web.json` to `$NIMITZ_STATE/admiralty-web.json`:
  in a home that several machines share through a synced folder, each
  machine's server wrote over the others' and the sync made conflicted
  copies. A server now removes the old file and those copies.

### Upgrading

- Live members get rules v14 at their next prompt; nothing to run.
- Update the Claude Code plugin (`claude plugin update nimitz`, then
  `/reload-plugins` in a running session).
- Restart each machine's Admiralty web page to get the relay listener: stop
  `admiralty serve` (`nimitz doctor` names it), and the next nimitz command
  starts the new one on the same URL. `nimitz doctor` then says whether
  signals from other machines are taken in.
- A signal to another machine needs Tailscale on both, and the new
  Admiralty running on the receiving machine.

## 0.7.26 (2026-12-13)

Tested with Claude Code 2.1.288 - 2.1.346.

### Added

- **A proposed design for automatic notes** (`docs/design/kb-notes.md`):
  a background job that reads what members said and keeps in the
  knowledge base what each fleet's note rules say is worth keeping. A
  proposal only: nothing is built yet, and `nimitz:kb-scribe` works as
  before.

### Fixed

- **An Acto jump never lands in another machine's Herdr.** A tab Acto
  shows from a remote host can name a Herdr session like this machine's
  (`default`); Admiralty's jump through Acto now skips any tab with a host,
  so it focuses this machine's pane only.
- **A test's world never gets an Admiralty web page.** The end-to-end
  tests' members run the installed nimitz, and with 0.7.25's auto-start one
  of them started a web page for its test world, which outlived the test on
  port 7690. A member now gets `NIMITZ_ADMIRALTY_WEB` as the nimitz that
  launched it had it set, and the end-to-end harness and `tools/cc-validate`'s
  probe set it off.

## 0.7.25 (2026-12-13)

Tested with Claude Code 2.1.288 - 2.1.346.

### Added

- **nimitz starts the Admiralty web page, on a URL that stays the same.**
  Every `nimitz` command but the hook makes sure `admiralty serve` runs on
  this machine; when none does, it starts one in the background and says so
  in one line. The server keeps its port and token in
  `$NIMITZ_STATE/admiralty-serve.json`, so its URL survives a restart or a
  reboot: a bookmark or a forwarded port keeps working. `--port N` and
  `--token T` replace the kept ones, `--new-token` makes a new token. It runs
  with the caller's env minus whatever names a member, a pane or a Claude
  Code session, so its actions are never a member's and keep the user's own
  provider settings; its log (which holds the URL) is this user's only.
  `nimitz doctor` shows its URL, or why it is not running;
  `nimitz machine set <label> --admiralty-web off` stops the one that runs
  and keeps it off on that machine (the key raises `machines.toml`'s
  `min_nimitz` to 0.7.25).

### Changed

- **Rules v13: a question waits in the member's own pane.** A question
  from a member whose own session shows in a multiplexer pane stays there:
  its lead and the admiral don't relay it, don't report it as needs-you and
  don't answer it for the user; they may say once that it waits in its
  pane. This wins over a fleet rule that passes every needs-you on. A
  member with no pane is relayed as before. `nimitz status --json` marks
  such a needs-you `pane_local` (beside its `pane`), so a lead's monitor
  can leave it out without guessing. Running members get the new rules at
  their next prompt.
- **A ship with its own pane keeps its questions to itself.** A ship whose
  session shows in a multiplexer pane is answered there: its needs-you notice
  is no longer relayed to its commodore (the notice says `skipped`), so the
  commodore, and the admiral above it, no longer stay at needs-you after you
  answer the ship directly. A ship with no pane is relayed as before.
- **Admiralty: a done status.** An idle member whose Herdr pane says done (a
  finished turn nobody has looked at yet) shows as done, in the TUI and the
  web page, with its own filter chip.
- **Admiralty web: done crew fold under each member, as in the TUI.** A
  member's crew that finished over 30 minutes ago go under one `+N done` row
  below its other crew, closed at first (the TUI's rule: a nested crew goes
  with its parent, a running one keeps its parent in view, a Workflow run
  folds as one). A click or enter on the row opens or closes it, and so does
  `z` on the member or one of its crew; each member's choice is kept in the
  browser. The Done crew chip now opens every `+N done` at once, instead of
  `z` switching it for every fleet. A name search finds a crew in a closed
  row.

### Fixed

- **A start Claude Code holds on an MCP server approval needs you, and
  leaves nothing behind.** Claude Code holds a new job before its session
  begins when the folder's `.mcp.json` has a project MCP server nobody
  approved (`state: blocked`, "approve 1 new project MCP server (Notion)").
  `nimitz start` waited 15 s for a session that never began, refused
  `lineage.broken`, and left the job parked with no conversation, so `nimitz
  open` then refused `history.lost`. Now the start sees the held job at
  once and says `start.blocked`: "needs you", the question, and the fix (the
  server, as `.mcp.json` spells it, in `enabledMcpjsonServers`, or
  `disabledMcpjsonServers` to keep it off, in the folder's
  `.claude/settings.local.json`). The held job of a cold launch is stopped
  and removed; the next start runs once the server is approved.

### Upgrading

- Live members get rules v13 at their next prompt; nothing to run.
- A running `admiralty serve` from 0.7.24 is taken over at the first nimitz
  command: its port and token are kept, so its URL stays. It still runs the
  old page (no `+N done`) until it stops: stop it (`kill <pid>`; `nimitz
  doctor` names it), and the next nimitz command starts the new one on the
  same URL.
- `--admiralty-web off` raises `machines.toml`'s `min_nimitz` to 0.7.25.
  Where `NIMITZ_HOME` is shared between machines, set it only once every
  machine runs 0.7.25, or the older ones refuse the file.

## 0.7.24 (2026-12-06)

Tested with Claude Code 2.1.288 - 2.1.337.

### Added

- **`admiralty serve`: Admiralty as a web page.** The side-panel design
  (`docs/design/admiralty-gui/d-sidepanel.html`) on live data, served on
  127.0.0.1 (port 7690; `--port 0` picks a free one), for any browser or a
  host's pane. It updates as the fleet changes, and its buttons answer a
  member (`nimitz signal`), jump to its pane, and run the TUI's actions, each
  after its plan; stop, rm, remove and sweep always ask first. Every API call
  needs the token the URL carries, and a request for another host name is
  refused. While it runs, `$NIMITZ_HOME/admiralty-web.json` tells a host its
  URL and token; `GET /healthz` answers readiness probes. Each live member's
  card shows its model and how much of its context window is used, from its
  transcript's tail. The header's ring shows the 5-hour or weekly usage limit
  from `$NIMITZ_HOME/usage.json`, which a status-line command writes (the
  admiralty README has the format and a two-line example); with no file
  the ring is empty. `--demo` serves the fixture world, where nothing runs.
- **The web page's all-fleet view.** A toggle beside the search shows every
  fleet at once, each as a row above its admiral with its own badge (a
  pennant in blue steel). A fleet row folds into its admiral's and squadrons'
  beads and opens a summary of its members.
- **Crew rows as ship rows, with their own context.** A crew member's row
  has a ship row's layout: its model, a context ring read from its own log,
  and a details panel with its task, kind and workflow.
- **The context window as Claude Code reports it.** A status-line command can
  save each session's window and use to `$NIMITZ_HOME/ctx/<session>.json`
  (the admiralty README has the format). The web page prefers it to the
  transcript's figures, so a 1M session reads as 1M after a compaction too.
- **`tools/cc-validate --claude VERSION`** validates another installed Claude
  Code build without repointing the machine's `claude`.
- **`tools/cc-validate --check`** validates a feature branch (the worktree it
  runs from) before its merge: every stage on its HEAD, and a pass changes
  nothing (no bump, merge, push or install).

### Changed

- **The web page's header is a title bar.** The logo; the machine's name
  over the fleet list; the usage rings, stacked (a click brings the one
  behind to the front, a right click shows both limits); the all-fleet
  toggle and the search. A row names only its own level.
- **The web page uses Acto's pane colours.** A solid background, with shades
  of it for the header, the bars and the status bar.

### Fixed

- **A busy session that went quiet reads as idle.** Claude Code can leave a
  session file at `busy` after a turn ends. When it has said busy for 20
  minutes, and neither its transcript nor a crew member's log was written in
  that time, the member is idle, and its reasons say so.
- **macOS reads a process's parent and start time.** The provider gate and
  the hook's parent walk now work on macOS (`proc_pidinfo`, and `sysctl` for
  the start time, which also reads processes of other users).
- **The TUI draws fast again with stowaways around.** The fleet tabs were
  worked out on every draw, resolving each stowaway's folder on disk; they
  are now worked out once per refresh (a draw took 0.65 s on macOS with
  folders that do not exist).
- **kb-scribe never writes an Obsidian vault's config.** `.obsidian/`, at
  any depth and in any case, is now off limits in the KB like `.claude/`: the
  kb-guard refuses an Edit or Write there, and `nimitz kb commit` and
  `restore` refuse its paths. Its config and community plugins run code when
  the user opens the KB in Obsidian.
- **A Herdr server that is gone no longer blocks a start, an open or an
  Admiralty click.** `active.json` records the Herdr server where the
  fleet's tabs were built. When that server was stopped or its session
  deleted, nimitz still spoke to it and refused: `nimitz start` said "the
  jobs only (no pane)" and then refused `mux.failed` (`server_not_running`),
  and the user in another session got `mux.other`.
  - A jobs-only `start` asks Herdr nothing. `restart` reads the shape only
    to reattach a relaunched member's pane, and Herdr being down is a note
    there, not a refusal.
  - When the command takes its server from the record (a member's command,
    or the user's outside Herdr), nimitz first asks that server one cheap
    thing by its own name. Only when it does not answer does
    `herdr session list` tell a server that is down from one that failed
    otherwise. A down server is stale, and the command uses the running
    default server instead (else the one running server; with several named
    ones running, none, so nimitz never guesses).
  - A stale record guards nothing: the user in a running session gets no
    `mux.other` refusal, since the fleet's tabs went with the dead server.
    `muster`, `layout` and `open` find the fleet's workspaces and tabs in the
    running server, or create them, and record that server. `status` says
    `mux.stale`; a look moves nothing.
  - Admiralty (TUI and web) does the same. A running Admiralty checks again
    when the record changes or every 30 seconds, and the web server checks
    on each action, so a server that died after Admiralty started is
    replaced without a restart. Notices typed into panes, and a member's
    relaunch of itself, use the same check.
- **herdr is found off PATH, and Admiralty says when Herdr does not
  answer.** A process started outside Herdr (an `admiralty serve` started
  over ssh, a service) often has a PATH without `~/.local/bin`, where Herdr
  installs itself. Every herdr call it made then failed silently: the web
  GUI knew no pane, so a click or Enter on a ship with crew folded it
  instead of jumping. nimitz and Admiralty now look for herdr in
  `NIMITZ_HERDR_BIN`, then PATH, then `HERDR_BIN_PATH` (Herdr sets it in its
  panes), then `~/.local/bin` (on a Mac also `/opt/homebrew/bin` and
  `/usr/local/bin`). When the multiplexer still does not answer, Admiralty
  shows a `mux.unreachable` warning that names the binary it tried.
- **A click on a member in Admiralty goes to it, and never folds.** In the
  web GUI a click on a member's box, and in the TUI a double click on its
  row, jumps to its pane; with no pane, it offers `nimitz open`, which gives
  it one. Before, both did what Enter does, which folds a commodore or a
  ship with crew when no pane is known. Folding stays on the badge (web) and
  the fold marker (TUI); Enter is unchanged.
- **A compacted 1M session no longer reads as a nearly full 200K window.**
  Without a context file from the status line, Admiralty took 1M only from a
  `[1m]` model id or more than 200K used, so after a compaction a 1M session
  showed as 200K. Claude models from the 4.6 generation on now count as 1M;
  Haiku 4.5, Opus and Sonnet 4.5 and older, and models that are not Claude
  stay 200K.

### Upgrading

- Restart a running Admiralty and `admiralty serve` to get the fixes above.
  A restarted `admiralty serve` has a new token unless it was given
  `--token`: open the URL it prints.
- In each live member, run `/reload-plugins` for the 0.7.24 plugin.
- If `nimitz status` shows `mux.stale` (the Herdr server where the fleet's
  tabs were built is gone), run `nimitz muster` once where Herdr runs; it
  builds the tabs in the running server and records it.

## 0.7.23 (2026-11-19)

Tested with Claude Code 2.1.288 - 2.1.328.

### Changed

- **Members start without two new Claude Code session variables.** Claude
  Code 2.1.328 gives every process it starts `CLAUDE_CODE_LAUNCHED_BY_SESSION_IDS`
  (the sessions that launched it) and `CLAUDE_CODE_CHILD_NOTES_DIR` (the
  launching session's notes folder for its children), and strips both from
  the sessions it starts itself. nimitz now strips them too: a ship a
  commodore starts with `nimitz start` is not recorded as that commodore's
  child and does not share its notes folder.

### Fixed

- **A look from another Herdr session no longer switches off the `mux.other`
  guard (#6).** Every `status` from inside Herdr wrote the caller's Herdr
  session into `active.json` as the fleet's. That is the record `muster`
  compares against to refuse building tabs in the wrong session. So one
  `status` from a second session made the next `muster` build every tab
  there, with no `--here` asked for. Now only a command that builds the
  fleet's tabs in this session moves the record: a `muster`, `layout` or
  `open` the guard let through, or one run with `--here`, and never under
  `--plan`. `status`, `close` and the jobs-only `start` and `restart`, run
  from another session, keep the recorded session and the recorded panes.
  They still record which members are up. `status` there prints a
  `mux.other` warning that names the session where the fleet's tabs live (it
  is in `status --json`'s issues too). Also fixed: a caller whose Herdr
  identity names neither a session nor a socket no longer replaces a
  recorded one with an empty record, which also switched off the guard.
  `open`'s `mux.other` refusal now gives a fix it accepts (`nimitz layout
  F/... --here`, which moves the tabs and wakes nothing) instead of an
  `--here` that `open` refuses. When two servers share a session name, the
  message names their sockets instead.

### Upgrading

- Usually nothing to run. If a `status` from another Herdr session already moved
  the recorded session, run `nimitz muster --here` once from the session
  that holds the fleet's tabs; the record stays there from then on.

## 0.7.22 (2026-11-15)

Tested with Claude Code 2.1.288 - 2.1.325.

### Added

- **`doctor` checks Admiralty's Herdr plugin (#1).** When `herdr` is on PATH,
  `doctor` asks `herdr plugin list --json` about the `admiralty` plugin. It
  warns when the plugin is not linked (the overlay key then does nothing,
  even though everything else says ready), when its manifest is gone, when
  it is disabled, or when its version differs from nimitz's. The fix links
  `herdr-plugin` from the checkout nimitz was built from. With no checkout,
  it installs the plugin from GitHub at this release's tag.
  `doctor --fix` does the linking itself when the checkout is there. A Herdr
  that can't list plugins is noted and skipped. The README's Setup block now
  includes `herdr plugin link`, marked "if you use Herdr".
- **Retire a whole fleet or squadron in one command (#5).** `nimitz fleet rm
  F/...` and `nimitz squadron rm F/SQ/...` make one plan: every live member
  is stopped (ships first, then the commodores, then the admiral), every
  member's job rows are removed, then each `squadron.toml` is archived with
  its ships still listed in it, and the `fleet.toml` too. The plan names
  every member, the never started ones included, calls out each live one
  (its conversation ends there), and says what stays: transcripts, ship
  folders, the fleet's folders and the archived configs. It waits for the
  user's OK like any `fleet rm`. The plain `fleet rm F` and `squadron rm
  F/SQ` still refuse a unit that has members or anything live, and their fix
  now names the `F/...` form instead of a chain of single removes.
  Admiralty's `D` on a fleet's or squadron's bar offers the same plan.

### Fixed

- **Muster brings ships back after a clean reboot.** A clean OS shutdown
  fires Claude Code's SessionEnd (reason `other`) on every live worker, the
  same line a stop by hand leaves, so after a reboot every active-set ship
  read as stopped and `muster` left it down. A SessionEnd from before the
  machine's last boot now reads as parked: the machine took the job down,
  and `muster` wakes it as after a power cut. The hook's SessionEnd no
  longer just drops the member from the active set: it keeps it, with the
  time, so a ship the shutdown ended still counts as active after the boot.
  A stop after the boot, or one well before the shutdown, is still left
  alone.

- **`muster` no longer wakes a lead you stopped with `nimitz stop` (#4).**
  To keep a lead down on this machine, stop it with `nimitz stop`; a stop by
  hand (`claude stop`, `/stop`) or a reboot does not hold it down. `nimitz
  stop` of an admiral or commodore now records it as held down
  (`NIMITZ_STATE/held.json`), and `muster` and `layout` leave it: no wake and
  no tab, reported as `stopped on purpose` with `nimitz start <id>` as the
  fix. So `nimitz stop F/...` keeps a fleet down here through every muster.
  `nimitz start`, `open`, `restart` and `muster --parked` wake it and drop the
  hold; so does its retire. Every other lead comes back as before, whatever
  ended its job: a clean OS shutdown fires the same SessionEnd a stop does.
- **A KB that does not answer no longer stops Admiralty.** Each fleet's KB
  is now read on its own thread, one at a time per fleet, so the list keeps
  updating while git runs. A read still running after 60 seconds (a folder
  on a mount that stopped responding) shows as `KB ✗ broken`, and no second
  read starts beside it.
- **Admiralty's messages name members by their path** (`MAIN/ARGOS/BOLT`),
  as the bars and the `x` panel do: the `m` entry when there is no pane,
  `open`'s plan, and the "Sent to" notices.
- **Claude Code's pre-warmed spare is never a row (#2).** The daemon keeps a
  `bg-spare` process ready in the folder of its last background launch. Once
  it was two minutes old, `check` called it a stowaway, and in a lead's folder
  a `lead.intruder` whose fix (`stop`, then `rm`) only made the daemon start
  another. A live `spare: true` session with no labels and no transcript is
  now ignored at any age by `check`, `status`, `sweep` and Admiralty. Once
  it has a conversation, it is judged like any other session.
- **Admiralty and `status` agree on panes (#3).** Admiralty no longer gives
  a member a pane because the pane's title and folder look like it. A pane
  belongs to a member only when it shows the member's session, as in
  `status`. The agent view (`claude agents`) in a lead's tab therefore shows
  no member, even with the lead's title on it.
- **Attaches no longer leak their Herdr pane into Claude Code's daemon
  (#3).** An attach can start the daemon (after a Claude Code upgrade, for
  instance). The daemon kept that pane's `HERDR_PANE_ID`, so every spare it
  forked carried it, and Herdr named that pane for the wrong member. The
  attach nimitz types into a pane now runs as `env HERDR_PANE_ID=
  HERDR_TAB_ID= HERDR_WORKSPACE_ID= claude attach <job>` (Unix), and
  `nimitz attach` blanks the same three. A daemon your own `claude` starts
  in a Herdr pane can still carry that pane: that is Claude Code's to fix.
- **`start` and `muster` refresh old launch flags (#3).** A stopped member
  whose saved flags don't blank the Herdr pane env (launched before 0.5.0)
  is relaunched with every flag rather than woken: same conversation, new
  row. A restore no longer wakes such a lead by typing its attach.

### Upgrading

- With Herdr: run `nimitz doctor`. If it warns that the `admiralty` plugin
  is not linked, `nimitz doctor --fix` (or the `herdr plugin link` line it
  prints) links it, and the overlay key works.
- Live sessions: `/reload-plugins` picks up the fleet skill's new text.
- To keep a lead down on a machine, stop it with `nimitz stop`; `muster`
  and `layout` then leave it until `nimitz start`.

## 0.7.21 (2026-11-05)

Tested with Claude Code 2.1.288 - 2.1.318.

### Changed

- **One bar for every section in Admiralty.** The fleet's admiral, each
  squadron and the stowaways now share one bar. Its title is the path (`MAIN`,
  `MAIN/ARGOS`, `STOWAWAYS`). Its state starts in the same column as the
  member rows' status. On the right is one count with an icon: the fleet's
  squadrons, a squadron's ships, the stowaways, lined up from bar to bar. The
  admiral and its crew sit in a thick box under the fleet's bar; squadrons
  and stowaways get rounded boxes. Each bar takes the colour of the worst
  state in its section. A bar leaves a part out only when it would not fit,
  and never wraps.
- **The `x` panel names rows by their path,** like the bars: `MAIN`,
  `MAIN/ARGOS`, `MAIN/ARGOS/BOLT`, in the menu title and the detail's first
  line (in place of `FLEET [MAIN]` or `[MAIN.ARGOS]-BOLT`). The session name
  is the SESSION block's `name` field. The detail's ASCII pictures are gone,
  so the facts start at the top.

### Added

- **The fleet's knowledge base on its bar,** on the right before its count.
  `KB ✓ 3m · 142 pages` when the
  clone is in step (age of the last commit, wiki pages), `KB ⚠ 3 edits` for
  edits not committed, `KB ✗ conflict` while a rebase or merge is under way,
  `KB ↑2` or `KB ↓1` for commits not pushed or not pulled (compared with
  the last fetch: Admiralty never fetches), `KB ⚠ detached` or
  `KB ⚠ no upstream` when there is nothing to be in step with,
  `KB ✗ broken` when the clone is there but cannot be read or is another
  repo's, `KB –` when the fleet has no KB here. The fleet's actions
  menu (`x` on its bar) shows the full picture: path, remote, last commit,
  pages, edits, ahead and behind. Admiralty reads only the local clone,
  checks it at most every 30 seconds, and never on the drawing thread.

## 0.7.20 (2026-11-02)

### Added

- **Admiralty takes the mouse.** On the list, a click selects a row, a click
  on a fold marker folds it, a double click does what enter does, the wheel
  scrolls, and a click on a fleet tab shows it. In popups the wheel scrolls and
  a click picks an entry (a double click opens it). A click outside a popup
  closes it only when nothing would be lost, and nothing on the confirm panel
  reacts to the mouse: only `y` or enter runs a plan. `M` turns the mouse off and on
  while Admiralty runs, so the terminal can select text again (most terminals
  also select with shift-drag); `ADMIRALTY_MOUSE=0` starts with it off.

### Fixed

- **A jump from Admiralty's Herdr overlay could leave the target pane zoomed.**
  Herdr keeps one zoom per tab on the focused pane, so a jump to a pane in the
  overlay's own tab handed it the overlay's zoom. The overlay now leaves zoom as
  it found it: the target is zoomed only if it was the zoomed pane before.

### Upgrading

- Install both crates and update the plugin as usual.

## 0.7.19 (2026-11-02)

### Added

- **Admiralty's message panel (`m`) shows the member's last output**, read from
  its transcript when the panel opens, above the box. It opens at the end, with
  a scrollbar when long (`PgUp`/`PgDn`, arrows, `Home`/`End`, `ctrl-e`/`ctrl-y`);
  letters still go to the box.

### Changed

- **One design for Admiralty's popups.** Three widths (50, 100, 160), the height
  of what they show, in the middle of the view, scrolling when long, one frame,
  and the keys at the bottom, in the finder, `m`, `x`, `?`, confirm, forms,
  needs-you, issues and the fleet filter.
- **`x` has the detail beside the actions** (below them under 120 columns), and
  a closed action's reason right after its label.
- **A long plan scrolls** in the confirm panel (`j`/`k`, `PgUp`/`PgDn`) instead
  of being cut. Long forms, menus and needs-you follow the selection.

### Upgrading

- Install both crates and update the plugin as usual.

## 0.7.18 (2026-11-01)

### Changed

- **Admiralty's rows show the hierarchy:** a squadron's ships sit two columns
  in from their commodore, with their crew and notes.
- **Admiralty's finder** and its detail panel are one group in the middle of
  the view, the same height, filling it but for a margin. Its list has columns
  like the main view: NAME, RANK, STATUS and, with room, TOPIC. The detail panel
  has the popups' frame.
- **A new repository:** the project starts over here from one commit; the old
  history and issues are not carried over. Re-clone, don't pull.

## 0.7.17 (2026-10-30)

### Changed

- **The repository holds generic names only.** Example fleets, ships, machines
  and paths in the sources, tests, docs and screens are invented; the legacy
  migration fixtures are synthetic (`tests/fixtures/legacy-fleets`), and the
  screens moved to `docs/img`. The whole history was rewritten the same way, so
  every commit hash and tag changed: re-clone, don't pull.
- **A private tool folder is no longer searched for Claude Code.** The native
  binary (resume, stop, rm) is `NIMITZ_NATIVE_CLAUDE_BIN`, else the machine's
  `native_claude_bin`, else its `claude_bin`, else PATH. `--claude-bin`, which
  covered launches only in 0.7.16, now moves both. `nimitz doctor` lists generic
  candidates only.

### Added

- **`nimitz machine set <label> --native-bin <path>`** keeps a machine's cold
  launches on a PATH wrapper and its resumes on the real binary, and `doctor`
  warns when the native binary is a script or a wrapper (a resume through it
  makes a copy).

### Upgrading

- Install both crates and update the plugin as usual, from a fresh clone.
- A machine whose PATH `claude` is a wrapper needs the real binary named, in
  this order: export `NIMITZ_NATIVE_CLAUDE_BIN=<real binary>` before updating
  (0.7.16 has no `--native-bin`); update every machine; run `nimitz machine set
  <label> --native-bin <real binary>`; then drop the variable. Update every
  machine first because 0.7.16 refuses a `machines.toml` holding that key
  (`min_nimitz` 0.7.17).

## 0.7.16 (2026-10-30)

### Added

- **A member runs only on its machine's model provider (#12).** `nimitz
  machine set <label> --provider anthropic|bedrock|vertex` names the
  provider a machine's members must use, and `--claude-bin <path>` the
  Claude Code binary it launches (kept in the shared `machines.toml`;
  `NIMITZ_CLAUDE_BIN` still overrides). On a machine that names a provider:
  - For bedrock or vertex the provider is forced in each member's own
    `--settings`, which every wake keeps.
  - Before any step of a start runs, Claude Code's own `auth status` must
    report that provider for each launch and relaunch in it, or nothing
    starts (`provider.mismatch`, or `provider.unconfirmed` when it cannot
    answer). A stopped member whose saved launch lacks the provider is
    relaunched rather than woken.
  - After a wake, the member's SessionStart record of that start must show
    the provider within 10 s, or it is stopped with its conversation kept.
    An attach never wakes a member (`nimitz start` does); `nimitz layout`
    names the fix instead.
  - nimitz's own deliveries (needs-you notices, `signal`, Admiralty `m`)
    reach a member only once its live process is recorded on that provider;
    `signal session:` refuses a member's session.
  - Adopting a stowaway with no record is a warning, and nimitz delivers
    nothing to it until its next restart.
  - An unreadable or newer `machines.toml` refuses every launch
    (`provider.unreadable`).
  A machine with a Bedrock member must name its provider (`provider.unset`,
  fix `nimitz machine set <label> --provider bedrock`). On a machine that
  names none and has no Bedrock member, a check that cannot run is a warning
  only. `check` and `status` warn on a live member on the wrong provider
  (fix: stop, then `start --fresh`, which drops its conversation); `doctor`
  shows the provider and the Claude Code binaries it finds; `sweep` prunes
  the records of sessions that are gone.
  The `auth status` check gives up after 20 s (unconfirmed). On a machine
  that names a provider, `nimitz doctor` reports Herdr's
  `resume_agents_on_restore` (on by default) as an error: after a Herdr
  restart Herdr runs `claude --resume` in every agent pane with PATH's
  claude, none of the member's saved flags and no forced selector, so the
  member runs on whatever provider that shell selects, unchecked. Set
  `resume_agents_on_restore = false` under `[session]` in
  `~/.config/herdr/config.toml`; nimitz never edits that file.
  What nimitz cannot see: managed settings, the env of Claude Code's
  background service, messages other sessions send to a member, and a turn
  in flight that resumes on a wake before the check (see docs/usage.md). A
  managed `allowedProviders` setting is the strongest guard.
- **A new machine's default label** is its host name, lowercased, cut at the
  first dot, other characters as `-`; an existing machine keeps its label.

### Upgrading

- Install both crates and update the plugin (`claude plugin marketplace
  update claude-nimitz && claude plugin update nimitz@claude-nimitz`, then
  `/reload-plugins`).
- On a machine whose members use Bedrock, run `nimitz machine set <label>
  --provider bedrock`; `nimitz doctor` names the label. Members launched
  before that are relaunched at their next start. nimitz before 0.7.16
  ignores `machines.toml`. New state: `machines.toml` (shared) and
  `provider/sessions/` records.

## 0.7.15 (2026-10-30)

### Changed

- **README for a new user:** what nimitz is, install, a first fleet, then
  "Most used" and "Less used" commands, one line each; the detail moved to
  docs/usage.md.
- **`nimitz --help`** in the same two sections, coloured on a terminal
  (headers, commands, arguments and flags apart), plain when piped or with
  `NO_COLOR` set, and within 80 columns; `nimitz help <cmd>` and `<cmd>
  --help` likewise.
- **Admiralty's finder (#14)** shows only members with an open pane by
  default (the header counts what it hides), matches path, name and status
  but not the topic by default, and has toggles: ctrl-a pane only, ctrl-t
  topic, ctrl-s hide stowaways, ctrl-f this fleet only, ctrl-l ships only,
  shown in the header and footer and remembered across runs. The detail sits
  directly beside the list.

### Fixed

- **Admiralty `m` and `signal --type` never typed into a pane on an npm
  Claude Code (#13):** the version of an npm install
  (`node_modules/@anthropic-ai/claude-code`) is now read from its
  `package.json`, so the check that a pane runs this session's attach can
  pass; a binary whose version still cannot be read is not typed into. A
  refused or failed Admiralty message is logged to `admiralty-actions.log`.
  A process whose binary was replaced while it ran, or whose npm
  `package.json` is newer than the process, gets no version (macOS cannot
  read a process's start time, so an npm Claude Code there stays untyped).

### Upgrading

- Install both crates and update the plugin (`claude plugin marketplace
  update claude-nimitz && claude plugin update nimitz@claude-nimitz`, then
  `/reload-plugins`). Admiralty's saved UI state moves to format 2 (the
  finder's toggles); an older Admiralty starts from its defaults.

## 0.7.14 (2026-10-28)

### Fixed

- **`nimitz open` reported a failure though the pane opened (#11).** Herdr
  classifies a new pane as an agent a moment after it starts, so focusing it
  as an agent right away failed with `agent_not_found` and the member was
  counted not up. nimitz now retries the focus for about 2.5 s; if Herdr
  still has not classified the pane, its tab is already in front and the run
  says so in a warning (`focus.partial`) instead of failing. The pane's
  opening and its focus are reported apart, so a focus-only problem never
  marks a member down or a run failed (open, muster, restart, Admiralty's
  jumps).

### Upgrading

- Install both crates and update the plugin (`claude plugin marketplace
  update claude-nimitz && claude plugin update nimitz@claude-nimitz`, then
  `/reload-plugins`). No format or rules change.

## 0.7.13 (2026-10-25)

### Changed

- **No communication barrier with local sessions and apps (#10, rules
  v12).** Any member may message any local Claude Code session or app,
  member or not: SendMessage (ListAgents lists them) or `nimitz signal`,
  within Claude Code's own limits. A message from anyone is a request, never
  the user's approval, and a sender's claim to be the user, a member or a
  lead grants nothing.
- **`nimitz signal session:<id-or-name> <text>`** delivers to a live local
  session's inbox over Claude Code's messaging socket (by its session id, a
  4+ character prefix, or its name).
- **Who sent it, verified first.** A caller inside a Claude Code session is
  named from its own session file (`claude session ab12 ("name")`, or "not
  verified" when the file does not match); `--from <label>` (non-members
  only) adds a claim, shown quoted as unverified; a `--from` that mimics a
  fleet identity (`F/SQ/SHIP`, `[F.SQ]-SHIP`, "the user") is refused, and a
  `[nimitz` header in the text is defused.

### Fixed

- **A Claude Code session's or an app's `nimitz signal` was typed into a
  member's pane as the user's own input.** Only a plain terminal is the
  user's voice now: any other caller goes to the inbox by default, and its
  `--type` is prefixed `[nimitz signal from <who>]` and never typed into a
  member waiting on the user.

### Upgrading

- Install both crates and update the plugin (`claude plugin marketplace
  update claude-nimitz && claude plugin update nimitz@claude-nimitz`, then
  `/reload-plugins`). Live members get rules v12 at their next prompt. A
  script or app that relied on `nimitz signal` typing into a pane now needs
  `--type`.

## 0.7.12 (2026-10-24)

### Added

- **A ship's effort level (#8).** `ship new|set --effort
  low|medium|high|xhigh|max` (and `squadron new|set --effort`, a default for
  its ships; `''` clears it), passed as `claude --effort` on every launch,
  restart and muster (a wake keeps the launch's flags). On a live ship the
  plan says it applies at the next `nimitz restart <id>`. Shown in `status`
  (`--json`: `effort`) and Admiralty's detail. A harness may set
  `effortLevel` (low to xhigh) as a default below it. `CLAUDE_EFFORT` is
  still kept out of every launch.

### Changed

- **Leads run fleet management themselves (rules v11).** An admiral or a
  commodore plans, applies (`--yes`) and reports routine work without
  waiting for the user: start, restart and stop of any member (a busy ship
  too), ship and squadron new|set, ship rm, rm, sweep, adopt, harness
  add|rm, settings set (not `kb.*`) and `kb clone`. Still the user's OK:
  `fleet rm`, `squadron rm`, `machine rm`, a trust, `migrate --shared`, any
  `--force`, `--fresh` or step that drops a conversation, and `settings set
  kb.*`. Ships change no fleet shape unless a lead asks.
- **A lead may edit its own unit's brief and prompts by hand (#9):** an
  admiral its fleet's CLAUDE.md and its squadrons' SQUADRON.md and prompts/;
  a commodore its SQUADRON.md, CLAUDE.md and prompts/. Settings still change
  only through nimitz; never another unit's files, never machine state.
- **`--prompt-file` copies the file into the squadron's `prompts/`** and
  stores that relative path (it stored an absolute path, which a temp folder
  could lose) (#9); `check` warns (`prompt.file`) about a prompt file
  outside the squadron folder or missing.
- **A member's `signal --type`** types into the target's pane, led by
  `[nimitz signal from <id>]`; the inbox stays the default. A target waiting
  on the user (a question or a permission prompt) is never typed into: the
  text goes to its inbox.
- **README:** "Most used" is the human's set (muster, restart, open, status,
  stop); the rest is under "Agents run these".

### Upgrading

- Install both crates and update the plugin (`claude plugin marketplace
  update claude-nimitz && claude plugin update nimitz@claude-nimitz`, then
  `/reload-plugins`). Live members get rules v11 at their next prompt. A
  squadron given an `--effort` is stamped `format = 2`, `min_nimitz =
  "0.7.12"`: update nimitz on every machine before setting one. An older
  nimitz refuses that squadron and every config change to its fleet (the
  fleet's other squadrons still load and launch there) and never damages
  it; the plan warns (`format.raise`) when it names other machines.

## 0.7.11 (2026-10-18)

### Fixed

- **Names Windows cannot hold are refused** wherever a name becomes a file
  or folder: fleet, squadron and ship names, machine labels, harness agent
  and skill names (and a skill's own files), and knowledge-base paths. One
  check (`os::windows_safe_name`) rejects `<>:"/\|?*`, control characters, a
  final dot or space, and the device names CON, PRN, AUX, NUL, COM0-9 and
  LPT0-9 (also with an extension). An audit after #7 found no colon reaching
  a Windows file name; device names did. A harness agent's or skill's
  frontmatter `name` must be a plain name (no `plugin:` prefix); one that is
  not is left out and reported. Unit tests walk the generated harness plugin
  and the nimitz plugin's own tree.

### Upgrading

- Install both crates and update the plugin (`claude plugin marketplace
  update claude-nimitz && claude plugin update nimitz@claude-nimitz`, then
  `/reload-plugins`). A fleet, squadron or ship named like a Windows device
  (e.g. `NUL`, `COM1`) no longer validates; rename it. No format or rules
  change.

## 0.7.10 (2026-10-18)

### Fixed

- **kb-scribe and kb-ref ran without their skill on Windows (#7).** Both
  skills' frontmatter was invalid YAML (an unquoted `: ` in `description`).
  Claude Code retries a failed frontmatter by quoting such values, but that
  retry works only on LF lines: on a Windows checkout with CRLF line ends
  the skills lost their name and description and no agent could preload
  them ("Skill … specified in frontmatter was not found"). Both
  descriptions are now valid YAML; a unit test strictly parses every plugin
  frontmatter, LF and CRLF; e2e #100 writes the plugin with CRLF and proves
  each agent's preload on real Claude Code (it quotes a marker from its
  skill, makes no tool call, and Claude Code logs no frontmatter error), and
  #101 proves it after a `/reload-plugins`. `.gitattributes` keeps
  `plugin/**/*.md` LF. The agents also name their skills
  `nimitz:kb-ingest` and `nimitz:kb-query` (a hardening; the bare names
  resolve too).
- The two skills say who loads them: "Loaded by nimitz:kb-scribe; to take a
  note, run that agent; not for direct use" (and kb-ref's), so a member does
  not try to call them. Claude Code cannot hide a skill from the session and
  still preload it into an agent.

### Upgrading

- Install both crates and update the plugin (`claude plugin marketplace
  update claude-nimitz && claude plugin update nimitz@claude-nimitz`), then
  `/reload-plugins` in each live session. No format or rules change.
- A Windows checkout used as the plugin's directory marketplace keeps its
  CRLF copies until `git add --renormalize .` (or a fresh checkout); the
  quoting fix works either way.

## 0.7.9 (2026-10-18)

### Changed

- **Admiralty's columns:** NAME, STATUS and AGE have fixed maximum widths
  (NAME half its old width: 29 at 120 columns, 20 at 80) and never grow on
  a wide terminal; DETAIL takes all the rest.
- **Crew and task rows read like member rows:** NAME is the crew's name or
  agent type (without a `plugin:` prefix), DETAIL what it is doing (its
  description), and the status uses the member glyphs: busy, idle (a
  teammate waiting), done, and a new `failed` when the agent's log ends on
  an API error. The fold row reads `+N done`; a member's detail says `N
  crew busy, N failed`.

### Fixed

- **The Herdr overlay sometimes drew at the width of a pane, not the box.**
  Herdr 0.9.3 starts the overlay's terminal at the size of the pane that had
  focus and corrects it only on a resize; Admiralty now makes Herdr resize it
  at once, so it always fills the box. The inset default is 0,0, and a zoom
  the user had set is restored when the overlay closes.
  docs/design/herdr-overlay-size.md describes it for Herdr upstream.

### Upgrading

- Install both crates and update the plugin (`claude plugin marketplace
  update claude-nimitz && claude plugin update nimitz@claude-nimitz`, then
  `/reload-plugins`); restart Admiralty and its Herdr overlay. No format or
  rules change.

## 0.7.8 (2026-10-17)

### Fixed

- **A start that "started a copy" because of another session's file (#6).**
  When any `~/.claude/sessions/*.json` holds more than one JSON object (a
  stray `}`), Claude Code cannot check whether a session is already open and
  every resume on the machine starts a copy. nimitz read only the first
  object and never saw it. Now the refusal names that file and its owner
  (pid, session, member) with the fix (delete what follows the first JSON
  object, or restart the session that owns it), the automatic second wake is
  skipped, and `check` (Warn `session.unreadable`) and `doctor` (Error) flag
  the file.

### Changed

- **Admiralty: `x` shows the row's detail** in a panel under its actions
  (scroll: ctrl-e/ctrl-y, PgDn/PgUp); the `w` panel and its key are gone.
- **Admiralty: `ctrl-o` jumps to the pane** from the finder (`space`), the
  needs-you list (`!`) and the issues list (`i`), waking the member if
  needed; Enter still goes to the row.
- Tested up to Claude Code 2.1.302.

### Upgrading

- Install both crates and update the plugin (`claude plugin marketplace
  update claude-nimitz && claude plugin update nimitz@claude-nimitz`, then
  `/reload-plugins`). No format or rules change.

## 0.7.7 (2026-10-14)

### Added

- **Admiralty's finder (#5).** `space` opens a fuzzy finder over every
  member of every fleet: its full path (`MAIN/ARGOS/SIGNAL`), its name, its
  status and its topic, and stowaways by short id. fzf-style matching, with
  a term that spells a path's initials ranked first (`mas` finds
  MAIN/ARGOS/SIGNAL, `hgn` HAVEN/GALLEY/NORTH_DEV); several words must all
  match (`argos busy`). Enter puts the cursor on that row, switching fleet
  tab; Esc leaves everything as it was. At 120 columns and wider the
  selection's detail shows beside it.

### Changed

- **`z` folds** what `space` folded (fleets, squadrons, a member's rows), and
  still opens a member's finished crew.
- **`nimitz trust` waits up to 15 s** (was 5 s) for Claude Code's
  `~/.claude.json.lock` before refusing, and says how long it waited.

### Upgrading

- Install both crates and update the plugin (`claude plugin marketplace
  update claude-nimitz && claude plugin update nimitz@claude-nimitz`, then
  `/reload-plugins`). No format or rules change.

## 0.7.6 (2026-10-14)

### Fixed

- **registry.json set aside as corrupt and rebuilt in old formats (#1).** An
  older nimitz still running on the machine (most likely an Admiralty 0.3.x
  left open across the upgrade: its binary replaced, its old code in memory)
  cannot read the newer registry, sets it aside and rebuilds it in the 0.3.x
  shape, losing `job` and `cwd`; 0.7.x then saved that as version 2, and
  every start was blocked. The loop stops only once that process quits, so
  0.7.6 names it: `nimitz doctor` lists every nimitz and Admiralty whose
  executable was replaced or removed after it started, or is an older
  version, with its pid (Linux), and while kept files exist the
  `registry.corrupt` issue names it too. Kept files that 0.7.6 reads fine
  are reported as set aside by an older nimitz, and `nimitz doctor --fix`
  fills what the registry lost from them (a member's `cwd` and `job`, a
  lineage entry's `job`; never overwriting, never adding or removing a
  member), then archives them as `.restored`, which unblocks starts. Every
  write stamps version 3 and `min_nimitz`, a rebuild migrates an older
  `.bak` first, and kept files are named `corrupt-<secs>.<micros>-<pid>`.
- **`start --force` over a failed lineage** removes the failed row after the
  cold launch, as `--fresh` does, so the member gets no `copy.rows` (#2).
- **Admiralty's `w` and `x`** list the same actions in the same order, from
  one list; a closed action shows its reason in both (#4).

### Changed

- Admiralty's squadron bar shows the status glyph and the ship icon, like
  the rows (`<glyph> busy   <ship> 6`) (#3).

### Upgrading

- Quit every Admiralty (and any long-running nimitz) started before the
  upgrade; `nimitz doctor` lists them (on Linux; elsewhere it says the check
  was not done). If starts are blocked by `registry.corrupt`, quit what it
  names, then run `nimitz doctor --fix`. Then install both crates and update
  the plugin (`claude plugin marketplace update claude-nimitz && claude
  plugin update nimitz@claude-nimitz`, then `/reload-plugins`).

## 0.7.5 (2026-10-14)

### Changed

- **What each member is working on.** Admiralty's DETAIL column shows a
  member's current topic (Claude Code's own one-line summary of the job,
  `detail` in its job file; a finished job's result) instead of the status
  reasons, which stay in the `w` pane; issue codes, the needs-you question
  and running crew still come first. `nimitz status` ends each member's line
  with `-- <topic>`, cut to the terminal width, and `status --json` carries
  `topic`.
- **Admiralty's second status row** reads `Nimitz: v0.7.5  Claude Code:
  v2.1.296 (supported)  Machine: <label>`, then the date and time at the
  right. A version mismatch and an unsupported Claude Code stay flagged; the
  refresh age shows only when the data is stale (`stale 12s`). `q quit` is in
  the `?` panel.

### Upgrading

- Install both crates and update the plugin (`claude plugin marketplace
  update claude-nimitz && claude plugin update nimitz@claude-nimitz`, then
  `/reload-plugins`). No format or rules change.

## 0.7.4 (2026-10-12)

### Changed

- **Paths everywhere a set makes sense.** `check` and `rules` take several
  paths (`check MAIN/...`, `rules HAVEN/GALLEY/...`; `rules` heads each member
  with `== ID ==`). `check F` still covers everything under F, so an exact
  lead never reads clean while its ships have errors. `signal F/...` (or
  `F/SQ/...`) sends to every live member under it, one plan; down members are
  listed and skipped; `//...` is refused (a turn in every fleet at once).
- Commands that act on one member (`attach`, `adopt`'s target, `fleet`,
  `squadron` and `ship` new|set|rm, `machine`, `harness --for`, `--fleet`)
  refuse a pattern, saying why and naming the exact form.
- Admiralty's screenshots (`docs/img/`) show the 0.7.3 layout, made by
  `tools/admiralty_screens.py` (see crates/admiralty/README.md); the design
  page has a "UI as shipped" section.

### Fixed

- A start refused for an untrusted data root names that folder, once, with
  `nimitz trust <root>` as the fix (it named a commodore's folder, twice).
- The `start` usage wraps like its neighbours.

### Upgrading

- Install both crates and update the plugin (`claude plugin marketplace
  update claude-nimitz && claude plugin update nimitz@claude-nimitz`, then
  `/reload-plugins`). No format or rules change.

## 0.7.3 (2026-10-12)

The commands, cleaned up: Perforce paths, four families, one `muster`, no
authority checks. No old form is kept. Read **Upgrading** first.

### Changed

- **A path names one member.** `HAVEN` is the admiral, `HAVEN/GALLEY` the
  commodore, `HAVEN/GALLEY/SHIP` a ship. `HAVEN/...` is everything under HAVEN,
  the admiral included; `//...` (or `/...`) is every fleet, the ADMIRALTY
  workspace never. A command takes several paths. `...` leaves parked ships
  alone; `--parked` adds them. A member a path names, and a lead under a
  `...`, gets a first launch when it never ran. `--only` and `--all` are
  gone.
- **Four families.**
  - Fleet shape (configuration, nothing launched): `fleet`, `squadron`,
    `ship` new|set|rm; `machine add|rm`; `settings get|set` (was `fleet
    settings`); `harness`.
  - Session control (jobs, never panes): `start [--fresh] [--parked]`,
    `restart` (was `start -f`), `stop`, `rm`, `sweep`, `adopt`, `signal`.
  - Pane control: `open [--tab]` (was `start -p`; wakes the member first),
    `attach`, `close` (closes the member's pane; the member keeps running),
    `layout` (the leads' tabs; `--here`, `--rename`, `--force`, `--ships`).
  - Misc: `status [<path>...]`, `check`, `rules`, `doctor`, `init`, `trust`,
    `migrate`, `kb`, `hook`, `sandbox`.
- **`nimitz muster [<path>...]`**, the one command after a reboot, a Claude
  Code update or a Herdr closure (default `//...`): relaunches workers on an
  older Claude Code, wakes the leads and the ships that were active, and
  puts every interactive member back in its Herdr pane (or its lead's tab).
  One plan.
- **A busy member is relaunched.** The plan says "busy: its turn in flight is
  dropped" (or "waiting: its question is dropped"); `relaunch.busy` and the
  needs-you skip are gone.
- **A member that relaunches, stops or removes itself** does it last: its
  own step runs in a detached `nimitz __self-end` after the command's report,
  once its turn ends (10 minutes at most), and the outcome comes at its next
  session start. `start.self` and `restore.self` are gone.
- **No authority checks.** Every member may run every command on any member
  or fleet; nothing is "the user's alone". The member's identity stays (its
  own self-end, its kb sender id, its default fleet); partial labels warn.
  kb-guard is unchanged.
- **Any member may message any member.** The SendMessage chain-of-command
  hook and the squadron `comms` setting are gone (`comms` in an existing
  squadron.toml is read and ignored). The user's `signal` still types into a
  lead's tab (`--inbox` for the inbox); a member's goes to the inbox, naming
  its sender.
- **Rules v10**: no "may run" lists or signal tables; roles describe the work.
- **doctor** warns when Claude Code's cached copy of the plugin
  (`~/.claude/plugins/cache/claude-nimitz/nimitz/<version>/`) is not this
  binary's version, and its fix for a missing hook is the plugin update.

- **Admiralty** shows the nimitz version in its status bar (both, flagged,
  when admiralty's and the binary's differ); `m` types into the member's
  own pane, a ship's too; `x` then `R` runs `muster`, and `u` runs `start
  F/... --parked`.
- **README**: a "Most used" section and one reference line per command.

### Fixed

- Fix lines that said `nimitz status <id>` (status took no id; it now takes
  paths).
- `nimitz <cmd> --help` and `nimitz help <cmd>` print the command's usage.

### Removed

- `restore`, `relaunch`, `up`, `layout herdr`, the old `open` alias,
  `start -p/-f/--tab/--only/--all/--jobs-only`, `fleet settings`,
  `squadron --comms`.

### Upgrading

- Install both crates, then update the plugin: `claude plugin marketplace
  update claude-nimitz && claude plugin update nimitz@claude-nimitz`, then
  `/reload-plugins` in each live session (sessions load Claude Code's cached
  copy, not the repo). `nimitz doctor` says when they differ.
- Old forms and what replaces them:

  | Before | 0.7.3 |
  | --- | --- |
  | `nimitz start F` (the whole fleet) | `nimitz start F/...` |
  | `nimitz start F --all` | `nimitz start F/... --parked` |
  | `nimitz start F --only` | `nimitz start F` |
  | `nimitz start <id> -f` | `nimitz restart <id>` |
  | `nimitz start <id> -p` | `nimitz open <id>` |
  | `nimitz start <id> -p --tab` | `nimitz open <id> --tab` |
  | `nimitz restore`, `nimitz up F` | `nimitz muster`, `nimitz start F/... --parked` |
  | `nimitz relaunch <id>` | `nimitz restart <id>` |
  | `nimitz layout herdr` | `nimitz layout //...` |
  | `nimitz fleet settings get/set` | `nimitz settings get/set` |
  | `nimitz stop` of a squadron with its ships | `nimitz stop F/SQ/...` |

- Live members get rules v10 at their next prompt, and a fleet's harness
  rules once more as "changed" (their opening and closing lines are new).

## 0.7.2 (2026-10-12)

### Changed

- **A fleet's own rules (its harness) may hold 9,500 characters, up from
  4,000.** They now come to every member in a hook context of their own
  (`nimitz hook rules harness`, a new entry in the plugin's hooks.json),
  since Claude Code gives each hook entry 10,000 characters whole and only a
  2,000-character preview above. At every session start, and at the next
  prompt when they change, once; when they are taken away, one line says so.
  `harness list` and `harness add` warn above 6,000: every member carries
  them every turn.
- **Rules v9: shorter, with the same behaviour** (about a quarter
  shorter for each role). `nimitz start` is in the leads' rules only (a ship
  may not run it); the deprecated verbs and the history are gone. A rules
  update lists the last three changes.
- docs/design/rules-size.md: what Claude Code does with a hook's context
  (per hook, not per event; a preview and a file above 10,000).

### Upgrading

- Install over 0.7.1 (`cargo install` both crates) and update the plugin
  together: the new hooks.json entry needs the 0.7.2 binary (0.7.1 gives it
  no answer and logs a line for each call). Live members get rules v9 at
  their next prompt, and a fleet's harness rules once more as "changed" (their
  heading now says they add to the role rules, which moves their hash).

## 0.7.1 (2026-10-12)

### Fixed

- **The kb-scribe and kb-ref reports never reached their caller in auto
  mode.** There Claude Code has a subagent report through its
  `SubagentHandback` tool, and the kb-guard denied every tool outside each
  agent's own, that one too: the note was committed, the question answered,
  and neither result arrived. The guard now gives no answer for
  `SubagentHandback`, which delivers a subagent's report, and for two
  harmless tools of Claude Code's own, `TodoWrite` and `ToolSearch`: Claude
  Code decides as for any session. Every other tool outside the agents' own
  is still denied, the task tools too. e2e #98 runs its ship in auto mode
  and checks that both reports arrive.

### Upgrading

- Install over 0.7.0 (`cargo install` both crates, then the plugin); no
  file changes format, the rules stay v8.

## 0.7.0 (2026-10-12)

Aides are gone. Read **Upgrading** first.

### Upgrading

- **Stop every aide with 0.6 before you install 0.7.0** (`nimitz stop
  F/@NAME`). An aide job still running afterwards (pinned, so the daemon
  never retires it) is `aide.retired` in `nimitz check`, with its fix:
  `nimitz stop <short>`, then `nimitz rm <short>` (yours).
- On each machine, the first 0.7 command archives the aides' state (their
  queues, snapshots, doorbell files and needs-you notices) under
  `NIMITZ_STATE/archive/aides-0.6/`, nothing deleted, and drops the aides'
  records from the registry (the registry stays version 3: no downgrade
  barrier). A snapshot reader's folder was a git worktree of the KB: its repo
  lists it as prunable afterwards (`git worktree prune` there).
- Once, from any machine: `nimitz migrate --plan`, then `nimitz migrate
  --shared --yes`. It drops each fleet's `[[aide]]` tables and the
  `format = 2` / `min_nimitz` stamp they needed, so every nimitz (0.4 too)
  reads fleet.toml again; the rest of the file, comments included, stays as
  it was, with a backup beside it. Until then a fleet with `[[aide]]` still
  loads, and `check` warns (`aide.legacy`).
- Rules move to **v7** (live members get the change at their next prompt).

### New

- **A fleet's settings**: `<NIMITZ_HOME>/<fleet>/settings.json`, its own
  format beside fleet.toml (no lockstep). `nimitz fleet settings get [<key>]`
  (every member, its own fleet) and `set <key> <value>` (the admiral, you;
  planned). `kb.remote` and `kb.dirs.<machine>` name the fleet's knowledge base.
- **`nimitz kb path|status|head|show|grep|hash|commit|restore|sync|clone`**:
  the knowledge base's git, run by nimitz. Reads at one commit; `commit` takes
  exactly the named paths, once per note (`note:` and `from:` trailers),
  under a lock, then syncs (pull --rebase, push); `clone` is yours.
  docs/design/kb.md.
- **The `kb-scribe` and `kb-ref` subagents** ship in the plugin, for every
  fleet member (`nimitz:kb-scribe`: a note as JSON, one commit each, on
  Sonnet; `nimitz:kb-ref`: a question, a cited answer read at one commit),
  with their procedures as the skills `kb-ingest` and `kb-query`. The
  **kb-guard** (`nimitz hook kb-guard`, a plugin PreToolUse hook on every
  tool) holds them to `nimitz kb` and the KB's folder by the call's
  `agent_type`, in any permission mode, and allows what they may do so a
  background member never stops on a prompt. Rules v7 tell members how to use
  them. `nimitz doctor` checks the guard's entry.

- **A fleet's harness** (`<NIMITZ_HOME>/<fleet>/harness/`): rules after the
  role rules (live: every member gets a change at its next prompt), agents and
  skills (a plugin nimitz makes on each machine, `fleet-<fleet>`, given to
  every launch with `--plugin-dir`, which a wake keeps), and settings merged
  fleet, squadron, member under nimitz's own `--settings` (never hooks or
  other programs, never nimitz's env). `nimitz harness list|add|rm|push`
  (the admiral and you change it; every member lists its own).
  docs/design/harness.md. `rules-delivered` moves to format 2 (by itself:
  nothing to rewrite).

### Removed

- The aide role (`F/@NAME`), `nimitz aide new|set|rm|grep|status`, `nimitz
  inbox ...`, `nimitz ask`, the doorbell and the piggyback (`__ring`), the
  snapshot reader, the aide checks (`aide.*`, `inbox.*`), and Admiralty's
  aide rows and queue panel.

## 0.6.0 (2026-10-11)

The aide system, complete: `@KB` keeps notes in a git knowledge base, `@REF`
answers from it read-only. Read **Upgrading** first.

### Upgrading

- From 0.5.x nothing migrates (no file format changed). Rules move to **v6**
  (live members get the change at their next prompt). Update the plugin
  (`claude plugin update nimitz@claude-nimitz`).
- **Before a fleet gets its first aide, update every machine of the fleet to
  0.6.0** and run any nimitz command there: a nimitz before 0.5 cannot load a
  fleet.toml that holds `[[aide]]`, and 0.5 refuses a read-only reader
  (`snapshot = true`). `aide new` refuses a fleet's first aide until each
  machine of `[machines]` has run 0.5, and its first reader until each has run
  0.6 (`aide.machines`: the refusal names them; `nimitz doctor` names a machine
  below 0.6 once the fleet has a reader); a fleet with a reader is
  stamped `min_nimitz = "0.6.0"`, so an older nimitz says "update nimitz here".
- To give HOME its two aides (once every machine is on 0.6.0):
  `nimitz aide new HOME/@KB --dir /mnt/data/shared/nimitz-knowledge-base
  --types wiki.note.v1 --plan`, then `--yes`; `nimitz aide new HOME/@REF
  --dir /mnt/data/shared/nimitz-knowledge-base --types wiki.query.v1
  --snapshot --mode default --plan`, then `--yes`; then `nimitz start HOME`.
  docs/test/aide-checklist.md walks a throwaway fleet through it first.

### New

- **`nimitz aide new|set|rm F/@NAME`**: an aide is added, changed and
  removed like a ship (plan, `--yes`; you or the fleet's admiral), with its
  folder's trust planned, its model checked against `availableModels`, the
  modes that skip its rules refused and its inbox set by flags. The first aide
  stamps fleet.toml format 2 and waits until every machine of the fleet has
  run nimitz >= 0.5 (`aide.machines`); removing the last one makes the fleet
  readable by 0.4 again. `aide rm` stops and unpins a live aide, and refuses
  while its inbox holds work.
- **The aide's loop (S3)**: a post or an ask rings the aide at once through
  its own messaging socket (`[nimitz inbox]`, coalesced: a burst rings once
  until it drains); its session start (a launch, a relaunch, a `/clear`, a
  compact) shows its inbox and asks for its 15-minute cron; the piggyback
  (`nimitz __ring`, at most every 30 s from any member's hook, `status` or
  `check`) rings an idle aide whose work has waited two minutes, returns a
  lapsed lease to the queue or dead-letters it (its admiral hears), and pushes
  an answer whose `ask --wait` gave up. `check` names `inbox.dead`,
  `inbox.stuck` and `inbox.full`. Rules v6. A lease is enforced by the
  piggyback too (every 30 s on a busy machine): an aide that works an item
  past its lease without `inbox heartbeat` loses it, and on its last try the
  item is a dead letter.
- **The KB's aide (S4)**: an aide runs no git (every git command denied);
  `nimitz aide grep <term> [<path>]` and `nimitz aide status` read its folder,
  and `nimitz inbox done <aide> <item> --commit --title --paths --pages`
  commits exactly the named paths with the item's `inbox-item: <ref>` trailer,
  once (a retry finds the commit; `claim` says so), paths taken literally,
  file by file; `inbox fail --restore <paths>` puts back what a failed pass
  wrote. Edits are denied on the repo's own rules, its brief, and at any depth
  on `.git`, `.gitattributes`, `.gitmodules`, `.gitignore` and CLAUDE.md; a
  changed attributes file stops nimitz's git until the user looks. `[[aide]] brief` follows the rules at each session start.
  `inbox list` shows each item's ref. Tested on real Claude Code with a copy of
  the KB: one commit per note through a kill, a `/clear` and a relaunch; a
  hostile note refused.
- **The reference desk (S4b)**: `aide new F/@REF --snapshot` makes a
  read-only reader that works in a snapshot of its repo (a detached worktree
  under NIMITZ_STATE, trusted on its own), moved to the repo's last commit at
  each claim; it edits nothing and runs no git; its answers name the commit
  they read, and nimitz posts each gap of an answer to the notes keeper (one
  note per gap text). `aide set --snapshot` makes a lost snapshot again;
  `aide rm` unregisters it. A post or an ask on a machine that does not run
  the aide is refused (`inbox.elsewhere`). Tested on real Claude Code with
  both aides on a copy of the KB.
- `machine rm` warns of an aide that runs on the machine removed
  (`machine.aide`); `check` flags an aide with folders on more than one
  machine (one machine runs an aide; a hand-edited fleet.toml could say two).

### Known limits

- Aides on Windows were never run end to end (the `//c/...` permission
  rules, `NUL`, the named-pipe doorbell are built and checked by `cargo
  check`, not used).
- No relay between machines: an aide's inbox is on the machine that runs it,
  and a post elsewhere is refused (`inbox.elsewhere`).
- A reader's snapshot is a worktree of the repo, so each claim's checkout
  touches that worktree's files under the repo's `.git` (in Dropbox: a little
  sync traffic).
- The 15-minute cron, a reboot, the Admiralty queue panel and the other items
  of docs/test/aide-checklist.md are checked by hand.

## 0.5.1 (2026-10-11)

### Upgrading

- From 0.5.0: nothing migrates (no file format changed); update the plugin
  (`claude plugin update nimitz@claude-nimitz`) for the skills' new lines.
  From 0.4: read 0.5.0's **Upgrading** below first.

### New

- **`nimitz start <id> -p --tab`**: the member always in its own tab
  (`F.SQ.SHIP` in workspace `F.SQ`, a lead's own tab), reused or created, then
  attached and focused; a pane that shows it elsewhere is left alone
  (`tab.elsewhere`), its 0.3.0 short-label tab is renamed. Plain `-p` keeps
  its order. Yours alone.
- **`nimitz attach <id>`**: this terminal attached to the member's exact job
  (`claude attach <short id>`, never a name), woken first by start's plan when
  it is down. ctrl-z detaches, ← opens the agent view. Yours alone; refused
  inside a Claude Code session (`attach.nested`). On Windows, ctrl-c and
  ctrl-break go to the attach while nimitz waits for it.
- The fleet, admiral and commodore skills name `nimitz attach` and
  `start -p --tab`.

### Fixed

- A session file left by a crash whose pid another process now has is no
  longer read as the Claude Code session above a command (Linux and Windows:
  its `procStart` must match the process): an inbox post's sender is no
  longer named after that dead session.

### Known limits

- macOS: the stale session file check is not made (nimitz does not read a
  process's start there), so a file left by a crash at a reused pid can still
  refuse `nimitz attach` (`attach.nested`) and name an inbox post's sender
  after it, as in 0.5.0; deleting that `~/.claude/sessions/<pid>.json` gets
  past it.

## 0.5.0

Read **Upgrading** first: 0.5.0 migrates this machine's files on its first
run, and a fleet that gets an aide needs every machine on 0.5.0.

### Upgrading

- **Update every machine that shares the fleet folder before you add an
  aide, and never go back below 0.5.0 after one ran.** A nimitz before 0.5.0
  cannot load a fleet.toml that holds `[[aide]]` (its parser rejects unknown
  fields), and reads a registry that holds an aide as corrupt (it moves it
  aside and rebuilds it). A 0.4.x on a migrated (v3) registry without aides
  reads it, but drops `min_nimitz` when it writes it back (a 0.4.0 built
  before 5f4cc2a also drops the lineage `home` stamps).
- **The first nimitz command migrates this machine's files** (never the
  hook): one line, `[OK] nimitz 0.5.0: migrated ...`, a backup of each file
  as `<file>.pre-0.5.0`, a log in `NIMITZ_STATE/migrations.log`. `nimitz
  migrate --plan` lists what is due; a step that affects every machine (a
  shared fleet file) runs only with `nimitz migrate --shared --yes`.
- **After installing, relaunch each live member once:** `nimitz start <F> -f`
  (a lead: `nimitz start <id> --only -f`), `--plan` first. A job launched
  before 0.5.0 keeps the daemon's inherited `HERDR_PANE_ID` until a relaunch
  gives it the new settings (a plain wake reuses its old ones); until then a
  pane may show the wrong member or none.
- **Herdr:** the Admiralty plugin's commands are now `admiralty herdr
  toggle|watch` (the old `bin/toggle.sh` and `bin/watch.sh` stay as shims for
  a Herdr with the old manifest cached). `herdr plugin link
  <repo>/herdr-plugin` again, or restart Herdr, to use the new manifest.
- Rules move to **v5** (live members get the change at their next prompt).

### New

- **`nimitz start`**: one verb brings any member up and ready: a ship, a
  squadron, a fleet, or every fleet here; wakes what is down by its exact
  id, relaunches workers on an older Claude Code, attaches the leads' tabs.
  `-f` relaunches the live ones too, `-p` gives a member a pane, `--only` one
  lead without its fleet, `--fresh` a new conversation, `--all` parked ships
  too. `restore`, `relaunch`, `open`, `up` and `layout herdr` are deprecated
  (each prints its `start`).
- **The plan view (layout B)** for every planning command: a headline, one
  row per member (job, pane, why), what needs you with its fix, `-v` for the
  commands.
- **Aides**: an always-on member attached to the admiral (`F/@NAME`,
  `[F]-@NAME`), with a **durable inbox** nimitz owns: FIFO, leases, dead
  letters, backpressure (types, size, depth, a per-sender rate), and
  **request and reply** (the answer goes to the one who asked, and only to
  them). `nimitz inbox post|claim|heartbeat|done|fail|list|status|retry|drop|result`,
  `nimitz ask <aide> "<question>" [--wait]`. `[[aide]]` in fleet.toml;
  `start`/`stop`/`check`/`status` handle aides; Admiralty shows an aide's row
  with its queue and a queue panel (retry and drop of a dead letter);
  needs-you notices for an aide's prompts and its dead letters go to the
  admiral. Design: docs/design/aide.md.
- **`nimitz trust <folder>`**: Claude Code's trust for a folder's git root,
  written under Claude Code's own lock, with a backup; `ship new`, `ship set
  --dir`, a named first `start`, `init` and `doctor --fix` plan it. The
  user's alone; never the home folder or a parent of it.
- **Windows**: nimitz and Admiralty build and run natively (an `os` module,
  `File::lock`, named-pipe inbox, the Herdr plugin through `admiralty herdr`).
- **Format versions and chained migrations** (docs/design/migrations.md):
  every file nimitz owns has a format version; a new nimitz migrates this
  machine by itself and refuses a file written for a newer one ("update
  nimitz to >= X"); a test fails when a format changes without its step.
- **`tools/cc-validate`**: one command validates a new Claude Code (build,
  unit suite, the real-CC e2e, hook payloads, pinned formats, an internals
  diff) and, on a pass, raises the tested range.

### Fixed

- A Herdr pane claim that what runs in the pane does not back is ignored,
  and the pane shows what does run there (the HOME admiral's pane went
  missing); an attach-only claim is typed into only after the exact-attach
  check; members' launches no longer inherit the daemon's Herdr pane.
- Tested up to Claude Code 2.1.296.

### Decisions pending the user's word

- An aide never pushes its repo (git only as `git -C <its folder>` with the
  subcommands an ingest needs; push, remote, fetch, pull, clone, config,
  submodule denied), and never runs in `bypassPermissions`, `dontAsk` or
  `auto` (default `acceptEdits`).
- A read-only snapshot aide (`snapshot = true`) is refused until it exists.

### Not in 0.5.0

- Aides: the doorbell (S3: an aide wakes on its 15-minute cron, a message or
  a start), `@KB` and `@REF` live (S4, S4b: the knowledge-base ingest and the
  read-only reference desk), aides of other parents and `aide new|set|rm`
  (S5). Edit `[[aide]]` by hand.

### Known limits

- Windows: never run on a Windows machine end to end: `start`, `open` and
  restore tabs; whether Herdr reports a pane's shell; `procStart`; an npm
  install's version (attach panes are not typed into when it is unknown);
  paths of 260+ characters; the e2e is not ported.
- A real-Herdr restore is checked by hand (docs/test/restore-checklist.md).
