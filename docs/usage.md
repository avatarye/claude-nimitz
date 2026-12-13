# Using nimitz: the detail

The [README](../README.md) gets you started. This page is the detail behind
it: paths, how the commands group, what `muster` does, who runs what,
Admiralty's keys, fixes for common problems, and notes for maintainers. Each
command's full usage is `nimitz help <command>`; the design is in
[docs/design/](design/).

## Paths

A path names one member, in every verb: `F` the admiral, `F/SQ` the
commodore, `F/SQ/SHIP` a ship. `F/...` and `F/SQ/...` name everything under
one, the lead included; `//...` names every fleet (never ADMIRALTY; `/...`
works too, as MSYS turns `//` into `/`). A command takes several paths; a
member matched twice counts once; a path that matches nothing is refused. No
`*`.

## The four command families

Fleet shape (`fleet`, `squadron`, `ship`, `machine`, `settings`, `harness`)
changes config only. Session control (`start`, `restart`, `stop`, `rm`,
`sweep`, `adopt`, `signal`) changes jobs and never panes. Pane control
(`open`, `attach`, `close`, `layout`) changes panes only; with no multiplexer,
`open`, `close` and `layout` refuse (`mux.none`). `muster` does both as one
plan. Design: [docs/design/cli-ux.md](design/cli-ux.md).

Every command that changes something shows its plan first: `--plan` only
looks, `--yes` runs without the question, `-v` shows the commands.

## Muster

`muster [<path>...] [--parked]` (no path: `//...`; `--here`, `--rename`,
`--force` as for `layout`) is the one command after a reboot, a Claude Code
update or a Herdr closure. It tells the three apart, member by member:

- Claude Code updated: a worker on an older version is relaunched (same id
  and history), then reattached. `restart //...` relaunches every one instead.
- Herdr closed or crashed: the jobs are alive; their tabs are made again and
  attached.
- Reboot: the leads and the ships live at the last look are woken by their
  exact session id (`--parked`: the rest too), then attached.

To keep a lead down on this machine, stop it with `nimitz stop`; a stop by
hand (`claude stop`, `/stop`) or a reboot does not hold it down. `nimitz stop`
of an admiral or commodore records it as held down (`NIMITZ_STATE/held.json`),
and `muster` and `layout` then leave it: no wake and no tab, reported as
`stopped on purpose` with `nimitz start <id>` as the fix. A lead whose job just
ended comes back as above, whatever ended it: a reboot fires the same
SessionEnd a stop does, so only nimitz's own record tells them apart.
`nimitz start`, `open`, `restart` and `muster --parked` wake a held lead and
drop its hold, and so does a start of a member under it (`start F/SQ/SHIP`
brings its chain up; the plan says so); its retire drops the hold too. So `nimitz stop F/...` keeps a fleet down
here through every muster (it holds the fleet's leads that are down already
too); `nimitz start F/...` brings it back (`--parked` for its ships). A ship
stopped on purpose was left alone before, and still is.

With no multiplexer it runs the job steps and skips the pane steps. Run twice,
the second run does nothing. What a plan looks like:

```text
muster DEMO/...  ·  Claude Code updated to 2.1.289  ·  5 to relaunch  ·  3 panes to reattach

             job       pane       why
DEMO
  ADMIRAL    relaunch  reattach   on 2.1.288 · pane w2:p1
DEMO · OPS
  COMMODORE  relaunch  reattach   on 2.1.288 · pane w3:p1
  BUILD      relaunch  reattach   on 2.1.288 · pane w3:p2
  DOCS       relaunch  ·          on 2.1.288; busy: its turn in flight is dropped
  TEST       relaunch  ·          on 2.1.288

--yes runs these 15 steps; -v shows the commands
```

## A member that ends itself

A command that would stop, relaunch or remove the member that runs it runs
that step last: a detached `nimitz __self-end` waits for the member's turn to
end (up to 10 minutes), runs it, logs to `NIMITZ_STATE/relaunch-self.log` and
hands the outcome to the member's next session start.

## Retiring a fleet or a squadron

`ship rm F/SQ/SHIP` retires one ship: it stops it, removes its job rows and
takes it out of `squadron.toml`. `squadron rm F/SQ` and `fleet rm F` remove an
empty unit with nothing live in it, and refuse otherwise (`config.nonempty`,
`session.live`); their fix names the set path.

`fleet rm F/...` and `squadron rm F/SQ/...` retire the unit with everything
in it, as one plan:

1. every live member is stopped, ships first, then the commodores, then the
   admiral, and every member's job rows are removed (each live one is a
   warning: its conversation ends here, and a turn in flight is dropped);
2. each squadron's `squadron.toml` is archived (`squadron.toml.archived`),
   with its ships still listed in it;
3. for a fleet, `fleet.toml` is archived too.

The plan names every member, the ones with no job row here included, and
what stays: the transcripts, the ship folders, and the fleet and squadron
folders with their briefs, prompts and archived configs. A member that runs
in a process with no job (an SDK host, a `claude --resume` by hand) refuses
the plan: end it in its own terminal first. `--plan` prints it, `--yes`
runs it; it is on the list that waits for the user's OK. Job rows on another
machine stay there. The steps run in order and a failed one stops the rest:
what ran is done, the configs stay until every row is gone, and running the
same command again plans only what is left (the output says so).

## Two rules

- Never start, resume or stop a member with `claude` yourself (`--resume`,
  `--bg`, `-c`, `stop`, `rm`): it makes copies and stowaways nimitz cannot
  manage. `nimitz start` does it right.
- Plan, then run: read the plan (`--plan`), then run it (`--yes`). Every
  member may run every command; the leads run routine fleet management
  themselves and wait for your OK only for `fleet rm`, `squadron rm`,
  `machine rm`, a folder's trust, `migrate --shared`, `--force`, `--fresh`
  (or anything else that drops a conversation) and `settings set kb.*`.

## Notes on single commands

- `status`: a live member's line ends in its topic, the one line Claude Code
  keeps on what the job is doing (`-- Inspecting ...`, cut to a terminal's
  width, never in a pipe; `topic` in the JSON). `down`: taken down while
  active (a `...` start wakes it); `parked`: retired by the daemon or not
  active (`--parked` wakes it); `stopped`: its job ended (a stop, `/stop`, a
  reboot, a `failed` row) or its row is gone. A lead `nimitz stop` holds down
  says so in its reasons; `muster` leaves it (`nimitz start <id>` wakes it).
- `check F` and `check F/...` are the same: a check never hides a ship's
  errors.
- `ship --effort low|medium|high|xhigh|max` is passed as `claude --effort` on
  every launch and relaunch (a wake keeps it); `''` clears it. A live ship
  takes a new one at `nimitz restart <id>`. A squadron.toml that sets an
  effort needs nimitz 0.7.12 on every machine: an older one refuses that
  squadron (`config.too_new`) and every config change to its fleet; the plan
  that sets the first effort warns (`format.raise`).
- `signal`: yours (a plain terminal) is typed into the member's tab as your
  own input; a member's, a Claude Code session's, or one with `--from`, goes
  to its inbox naming the verified sender. `--from` (non-members only) is a
  claim, shown as `says it is "<label>"`. One path, or `F/...` / `F/SQ/...`
  for every live member under it but the sender (never `//...`), all or
  nothing behind one gate.
- `harness`: rules, agents, skills and settings every member of one fleet
  gets ([docs/design/harness.md](design/harness.md)).
- `kb`: the fleet's knowledge base, a git repo every machine clones; members
  use it through the `nimitz:kb-scribe` and `nimitz:kb-ref` subagents
  ([docs/design/kb.md](design/kb.md)).
- Removed in 0.7.3: `restore` (use `muster`), `relaunch` (`restart`), `up`
  (`start F/... --parked`), `layout herdr` (`layout`), `fleet settings`
  (`settings`), and `start -f`, `-p`, `--tab`, `--only`, `--all`,
  `--jobs-only`.

## The Admiralty web page

Every `nimitz` command but the hook makes sure `admiralty serve` runs on this
machine, and starts it in the background when it does not (one line on
stderr says so). It keeps its port and token in
`$NIMITZ_STATE/admiralty-serve.json`, so its URL stays the same across
restarts and reboots; `nimitz doctor` shows it. `nimitz machine set <label>
--admiralty-web off` stops the one that runs and keeps it off on that machine (`on` undoes it; a nimitz
older than 0.7.25 refuses the file then), and `NIMITZ_ADMIRALTY_WEB=0` keeps
it off for one process. The admiralty README's Web GUI section has the rest.

## The provider a machine runs on

`nimitz machine set <label> --provider anthropic|bedrock|vertex` names the API
provider every member on that machine must run on. `--claude-bin PATH` names
the claude this machine runs: every cold launch, and resume, stop and rm too
(in 0.7.16 it meant cold launches only). `--native-bin PATH` names the claude
for resume, stop and rm alone. On a machine whose PATH `claude` is a wrapper, use
`--native-bin <real binary>`: cold launches stay on the wrapper, and resumes go
through the real binary, because a resume through a wrapper makes a copy.
`--claude-bin <real binary>` moves both. `nimitz doctor` lists the binaries it
finds, and warns when the native one is a script or a wrapper.
`NIMITZ_CLAUDE_BIN` and `NIMITZ_NATIVE_CLAUDE_BIN` still win, but only for a
process that has them, and `''` clears a setting. A nimitz older than 0.7.17
refuses a file with `--native-bin` set, and says a newer one is needed.
The settings live in the shared `machines.toml`; a nimitz older than 0.7.16
ignores that file, so update every machine before relying on it. A label
nimitz does not know is set with a warning (a machine set up ahead of time).
A machine with no provider named is optional: none of the checks below apply
there, except that it must name one before it runs Bedrock members
(`provider.unset`), and an unreadable answer before a launch only warns.

What is checked, on a machine that names a provider:

- **Cold launches and relaunches, before they start.** The selector is forced
  into the member's `--settings` env (`CLAUDE_CODE_USE_BEDROCK=1` /
  `CLAUDE_CODE_USE_VERTEX=1`; nothing for anthropic), and nimitz asks Claude
  Code which provider exactly that launch would use (`claude --settings <the
  launch's> auth status --json`, in the member's folder) for every launch of
  a plan before its first step. A different answer (`provider.mismatch`) or
  none (`provider.unconfirmed`) starts nothing. The launch carries the
  member's first prompt, so this answer is all that is checked before it.
- **After a cold launch** (a backstop: the first prompt is already sent): the
  worker's own SessionStart record of that start; a provider its selectors
  give that differs stops and removes the job. A model that disagrees (a
  custom `ANTHROPIC_MODEL`, an alias) only warns (`provider.model`).
- **Wakes.** A job whose saved flags do not select the provider (from before
  0.7.16, or before `machine set`) is relaunched instead, through the checks
  above. Any other wake (`start`, `restart`, `muster`, `open`, a restore, a
  job the daemon restarted) is checked against the record of that start
  within 10 s; none, or the wrong one, stops the job (its row and
  conversation stay). An attach never wakes a job here: `open`, Admiralty's
  `A` and `muster` wake it through `start` first; `layout` leaves a down lead
  for `nimitz start`.
- **nimitz's own deliveries** (needs-you notices, `signal`, Admiralty's `m`)
  reach a member only once the record of its current process shows the
  provider: a notice keeps retrying, a signal is refused
  (`provider.unrecorded`, `provider.mismatch`). `signal session:` refuses a
  member's session and points to `nimitz signal <id>`.
- **adopt** refuses a stowaway whose record shows another provider; one with
  no record is bound with a warning: unverified until its next restart, and
  nothing is delivered to it until then.
- **Settings or a registry nimitz cannot read** (or a newer nimitz wrote)
  refuse every launch and wake (`provider.unreadable`).
- `status` and `check` warn about a live member whose record differs (the
  fix, `stop` then `start --fresh`, drops its conversation: ask first);
  `doctor` shows the provider and lists the claude binaries it finds; `sweep`
  drops the records of sessions that are gone.

What is not checked (the gaps):

- managed settings (`/etc/claude-code`, MDM, remote policy) and the daemon's
  own env, which can change the provider after the preflight: only the
  records after the start see them;
- messages from other Claude Code sessions to a member, and anything Claude
  Code holds for a job, which nimitz cannot stop;
- a turn in flight when a job was stopped, which may resume on the wake
  before the 10 s check (not verified on Claude Code).
- Herdr's own `resume_agents_on_restore` (on by default): after a Herdr
  restart it runs `claude --resume` in every agent pane with PATH's claude,
  none of the member's saved flags and no forced selector. nimitz never edits
  Herdr's config; on a machine that names a provider `doctor` reports it as
  an error until you set `resume_agents_on_restore = false` under
  `[session]` in `~/.config/herdr/config.toml`.
- Claude Code's daemon keeps the env of whichever `claude` started it,
  `HERDR_PANE_ID` included, and hands it to every spare and worker. The
  attaches nimitz runs (`open`, `attach`, a restore's tabs) blank it, and so
  does every member's launch; a daemon your own `claude` started in a Herdr
  pane still carries that pane, so Herdr may show a member in it. Admiralty
  and `status` both ignore a claim the pane's foreground does not back.

## Colour

Plans and the usage are coloured on a terminal only. `NO_COLOR` (any value)
or `TERM=dumb` turns colour off; `NIMITZ_COLOR=1` (or `always`) forces it in a
pipe or a capture, and `NO_COLOR` still wins.

## Admiralty

Keys: `j`/`k` move, `tab` next fleet, `space` find a member in every fleet
(fuzzy, as fzf: `wwa` finds `WORK/WEB/API`, `web busy` the busy ones of WEB;
`enter` puts the cursor on it, `ctrl-o` jumps to its pane; `!` and `i` the
same; it lists only rows with a pane and leaves the topic out until `ctrl-a`
and `ctrl-t`; `ctrl-s` hides stowaways, `ctrl-f` keeps this fleet, `ctrl-l`
the ships), `z` fold / unfold, `enter` jump to a pane, `a` start, `A` a pane for
it, `x` more actions with the row's detail beside them (stop, restart, sweep,
rm, adopt; on a fleet: `R` muster), `u` up a fleet with its parked ships, `m`
message, `!` what waits on you, `i` every issue with its fix, `c`/`e`/`D`
create, edit, remove (`D` on a fleet's or squadron's bar: with everything in
it, as `fleet rm F/...`), `?` all keys (`?` again closes them), `q` quit (in the
`?` panel).

The mouse works too: click a row or a fleet tab, click a fold marker, double
click for `enter`, the wheel to scroll; in popups click and double click an
entry. Nothing runs from a click: a confirm waits for `y`. Mouse capture takes
the terminal's drag-to-select; shift-drag still selects in most terminals, `M`
turns capture off and on, and `ADMIRALTY_MOUSE=0` starts without it.

The two status rows at the bottom show the fleets' counts and `? keys`, then
`Nimitz: v0.7.15  Claude Code: v2.1.312 (supported)  Machine: laptop` (a
mismatch or an out-of-range Claude Code as a warning) and the local date and
time at the right, after `stale 12s` when no refresh has landed for three
intervals. Every row reads the same way: NAME says who (a member, a crew's
agent type or its own name, a task's `#id` and owner), DETAIL what it is
doing (a member's topic when nothing else needs saying), STATUS in the member
glyphs (a crew is busy, idle, done or failed). NAME, STATUS and AGE keep fixed
widths; DETAIL takes the rest of a wide or fullscreen terminal.

## When something is wrong

- `nimitz doctor` for the install, `nimitz check [<path>...]` for a fleet:
  every problem comes with its one fix line.
- Common fixes nimitz prints:
  - a drifted name or missing labels: `nimitz restart <id>`;
  - `history.lost` (its transcript is gone): `nimitz start <id> --fresh`;
  - `folder.untrusted`: `nimitz trust <folder>` (`ship new` and `start` plan
    it for you);
  - `tab.taken` (its tab runs something else): ctrl-z or quit it there, then
    `nimitz open <id>`;
  - copies or stale rows: `nimitz sweep <id>`;
  - `session.unreadable` (a start answers `started a copy ... cannot parse
    the session file ~/.claude/sessions/<pid>.json`): a live session's status
    file is broken, and Claude Code then resumes nothing on the machine.
    Remove what follows its first JSON object (the fix names the byte), or
    restart the session that owns it. A dead process's broken file is
    harmless (`nimitz doctor` lists it as info);
  - a stowaway (a session in a fleet folder with no labels): `nimitz adopt
    <session> <id>`, or stop and `rm` it;
  - `tab.resumed` (Herdr reopened a conversation in a pane): `/exit` in that
    pane, then `nimitz start <id>`.
- Never `/exit` inside an attach: it opens the agent view; ctrl-z detaches.
- Doctor says Claude Code is above the tested range: launches still go ahead;
  `tools/cc-validate` validates the new version (see below).

## For maintainers

- A change to a file nimitz owns: bump its version in `formats::ARTIFACTS`,
  add the step and a fixture, then `NIMITZ_BLESS=1 cargo test --test formats`
  ([docs/design/migrations.md](design/migrations.md)).
- Unit suite: `cargo test --workspace`. Real Claude Code e2e (opt-in, cheap
  model, every test fleet under `~/.cache/nimitz-e2e`):
  `NIMITZ_E2E=1 NIMITZ_E2E_LIVE_FLEETS=HOME,WORK cargo test -p nimitz --test e2e -- --test-threads=3`.
- After a Claude Code update, `tools/cc-validate` (`--plan` first) validates
  it in one command, in a fresh worktree from dev: build, unit suite, full
  e2e, a hook-payload probe and a diff of the Claude Code internals nimitz
  relies on, with the live fleets checked before and after. On a pass it
  bumps the tested range, commits, merges into dev, **pushes origin dev** and
  installs; on a fail it changes nothing and writes
  `~/.cache/nimitz-ci/<version>/report.md`. Exit 0 pass, 1 failed, 2 checkout
  not ready. Its own tests: `python3 tools/test_cc_validate.py`.

## Documents

| Where | What |
| --- | --- |
| `CHANGELOG.md` | What each release changed; how to upgrade. |
| `docs/design/cli-ux.md` | 0.7.3: paths, the four command families, muster, no authority checks. |
| `docs/design/cc-control-model.md` | How `nimitz` controls Claude Code sessions: jobs, identity, pins, parking. |
| `docs/design/harness.md` | A fleet's harness: rules, agents, skills, settings. |
| `docs/design/kb.md` | The knowledge base and its two subagents. |
| `docs/design/kb-notes.md` | Proposed: automatic notes and note rules. |
| `docs/design/migrations.md` | Format versions of every file nimitz owns, the chained migrations, the cross-machine guard. |
| `docs/design/rules-size.md` | The role rules and how they reach a member. |
| `docs/design/plan-v3.md` | The plan: decisions, vocabulary, setup and CRUD, adapters, compatibility, phases. |
| `docs/design/aide.md` | Aides (0.5 to 0.6; removed in 0.7.0). |
| `docs/probes/` | P0 probes: requirements, findings per Claude Code build. |
