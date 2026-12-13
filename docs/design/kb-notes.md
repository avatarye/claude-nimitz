# Automatic notes

Status: proposed, nothing built. It adds to the knowledge base
([kb.md](kb.md)) and follows the provider rules of 0.7.16 (`docs/usage.md`).

## What it does

Today a note exists only when a member calls `nimitz:kb-scribe`. That stays.
This adds a background job that reads what members said and keeps what the
fleet's rules say is worth keeping. It is not a recorder: no transcript is
stored, and most runs write nothing. A member is never held up.

## The flow

    member's turn ends
      Stop hook: count the turn, exit                     (no model)
      every N turns: start one job for the fleet, detached (no model)
    the job
      read each member's new text since last time
      for each member with enough new text:
        kb-scribe gets the text and the member's rules    (model)
        it writes a note for what matches, or nothing

**The hook** adds one counter to `nimitz hook Stop`, in
`NIMITZ_STATE/notes/<fleet>/<session>.json`, with the transcript's read offset.
When the count reaches `every_turns` it starts `nimitz __notes <fleet>`
detached, as needs-you notices do, and resets the count. `PreCompact` starts
it too, so a long session loses nothing to compaction. Nothing happens for a
fleet whose mode is `off`.

**The job** runs once per fleet per machine, under a lock; if the lock is held
it exits, and a later turn starts it again. It reads each transcript from its
offset, keeps the user's and assistant's text and drops tool output, caps the
result at `max_chars` (the newest text), and skips a member with under
`min_chars`. The offset moves only after the run, so a crash reads text twice
rather than never; a note's sha256 already makes a repeat harmless.

**Headless, started fresh each time.** It is `claude -p` with the
`nimitz:kb-scribe` agent. Nobody waits for it, so a few seconds to start cost
little, and it carries no context from one run to the next. It is not a
permanent ship or crew: crew are subagents and end with their parent's turn,
and a session kept awake grows its context while its prompt cache expires when
idle. That is also why the always-on aides went in 0.7.0.

It runs with the machine's `claude_bin`, forced provider selector and `auth
status` preflight. A machine that names a provider and cannot confirm it runs
nothing, and tries again next time. Its env holds `NIMITZ_WORKER=notes` and
`NIMITZ_FLEET=<fleet>`: the hook skips such a session, and `kb_guard` takes its
fleet from them. It runs in `NIMITZ_STATE/notes/<fleet>/run`, outside every
fleet folder, so it is never read as a stowaway.

## One agent

kb-scribe does both jobs: it decides, then writes. A new skill, `kb-notes`,
gives it the decision step and then follows `kb-ingest` for each note, so a
kept note gets the same secret check, duplicate check and `[auto:]` marking.

A separate judge with no tools would be safer: the agent reading transcripts
can also write. Here `kb_guard` still limits it to the KB, every note is marked
`[auto:]` (unchecked, adds or flags, never overwrites) and the transcripts are
your own sessions, so one agent is the right trade.

## Rules

Plain text the agent reads, so nothing needs a pattern language:

    ---
    mode: on
    ---
    Keep: decisions and why, API behaviour that surprised us.
    Skip: routine progress, test run output.

| Level | File | Edited by |
| --- | --- | --- |
| fleet | `<fleet>/notes.md` | the admiral |
| squadron | `<fleet>/squadrons/<sq>/notes.md` | its commodore |
| ship | `<fleet>/squadrons/<sq>/notes/<SHIP>.md` | the ship, its commodore |

The agent gets all that apply, broadest first; the narrowest wins a conflict.
`mode` is `off`, `shadow` or `on`, and the narrowest file that sets it wins.
With no fleet file the mode is `off`. In `shadow` the job logs what it would
keep to `NIMITZ_STATE/notes/<fleet>/log.jsonl` and writes nothing: start there,
read it, adjust the rules, then go `on`. Letting a ship edit its own file is a
rules change (rules v13).

The fleet file's frontmatter may also set `every_turns` (10), `min_chars` (400)
and `max_chars` (40000). These defaults are guesses until the first shadow run.

## The store

Only what exists today: a git clone, through `nimitz kb`.

- **Note format:** kb-ingest follows the procedures in the KB's own `agent/`
  folder, so the format belongs to the KB. A KB in another format brings its
  own `agent/`, and nimitz does not change.
- **Fleets sharing a KB:** two fleets naming one clone already take turns: the
  lock is per clone, and `nimitz kb sync` pulls and pushes under it.
- **Obsidian:** open the clone as a vault. Keep it out of Dropbox, which can
  damage a `.git` folder; sync it with git.

## Commands

`nimitz notes status [F]` shows the mode per level, the last run and its log.
`nimitz notes run [F]` runs the job now. `nimitz doctor` adds one line per
fleet. `notes.md` and `NIMITZ_STATE/notes/` are new artifacts, with shapes and
migrations.md rows as usual.

## Build order

1. Probes in a sandbox (below).
2. Shadow: hook, job, rules, log, `nimitz notes`.
3. On: kb-scribe writes, `kb_guard` knows the worker.

Tests: units for offsets, rule merging and text cutting; an e2e with a cheap
model in shadow and on; an e2e that a worker's own turns count nothing.

## To verify first

- Does a `claude -p` session leave a session or job row, and how does
  `evidence` read it?
- Do plugin hooks fire in `-p`, and with which env?
- Can `-p` run a plugin agent as its main agent, with its skills preloaded?
- How long does a run take, and what does it cost?

## Left out on purpose

Folder stores, a separate judge, a queue, per-fleet agent instructions and
models, and permanent note-taking sessions. Any of these can be added if real
use asks for it.
