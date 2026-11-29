# Admiralty GUI: design brief (three directions)

The user rejected a direct translation of the Admiralty TUI. They want a web GUI that is reactive,
modern, fluid and animated. It also has to work as a pane inside Acto, an Electron app whose panes
change shape.

## What Admiralty is

Admiralty monitors and controls a claude-nimitz fleet. Nimitz runs many Claude Code sessions as
background jobs, organised like a navy:

- **Fleet:** for example HOME. It has one **admiral** session.
- **Squadrons:** for example HOME/GITHUB. Each has one **commodore** session and several
  **ships**. A ship is a long-lived session working in one repo folder.
- **Crew:** short-lived subagents that a session runs. Each has a label, an agent type and a
  running/done/failed state.
- **Jobs/tasks:** queued work items, such as "#7 pending: importer parser edge cases".
- **Stowaways:** Claude sessions with no nimitz labels; they should be adopted or removed.
  **Issues:** errors and warnings, each with a one-line fix command.
- **Knowledge base (KB):** a git wiki. It shows a state ("in step", "behind", "dirty"), page count
  and last commit.
- **Member status:**
  - **needs you**: waiting on a permission prompt or a question. This is the most important
    state on screen.
  - busy, idle, stopped, parked, not started, unknown.

Each member also has a topic (one line on what it's doing), its age in that state, machine,
folder, pane, and session id.

### New information the user wants packed in

Nimitz doesn't collect these yet; design for them anyway and use the mock values.

- Per session:
  - model: Opus 5.5, Sonnet 5.5, Haiku 5.5 or Fable 5.2;
  - context window used, for example 142k of 200k (71%);
  - tokens in and out this session;
  - cost this session.
- Per account:
  - plan usage limits: the 5-hour window (for example 64%, resets in 1h 52m) and weekly (for
    example 38%, resets Thu 09:00);
  - the Claude Code version and whether it's tested.

## Operations (all must be reachable)

- **Per member:**
  - open (attach in a pane), message (send a signal), stop, relaunch, start;
  - for a stowaway: adopt or remove.
- **Inline on a needs-you item:** approve, deny, answer the question, open its pane.
- **Per fleet:** up (start everything), bring back (after an update, reboot or Herdr closure),
  sweep (remove stale copies), layout (workspaces and tabs), remove a machine.
- **Global:**
  - new fleet, new squadron, new ship;
  - ask the KB, add a KB note;
  - a command palette (⌘K) that lists every action.
- Show dangerous actions (stop, rm, anything that needs --force) as dangerous, and ask to confirm.

## Visual identity: from the Nimitz logo

The logo is `nimitz-logo.svg` in this folder: an old naval commander looking up, inside a rope
ring. Its palette:

| Name | Hex | In the logo |
|---|---|---|
| terracotta | `#D77757` | rope and face light |
| rust | `#A3533A` | mid-tone |
| brown | `#5C2C1E` | coat and shadow |
| cream | `#FBE6DA` | cap and highlights |
| charcoal | `#373737` | ring background |

Build each palette from these, with a warm charcoal/brown dark base. Use the logo itself
prominently. Inline the SVG; you may use the rope ring as a motif, such as a progress ring, a
loader, or a frame. The terracotta is the brand, so it is legitimate here.

Status hues still need distinct meanings that read on a dark background:
- needs you: the loudest, and may use the brand;
- busy: a living hue (sage or sea green);
- error: amber;
- warn: wheat;
- idle: neutral cream-grey.

## Fonts

Figma import needs fonts that Figma has, so choose only from: Archivo, Archivo Narrow, Azeret Mono,
Bricolage Grotesque, Chivo, Chivo Mono, DM Sans, DM Mono, Familjen Grotesk, Fraunces, Hanken
Grotesk, IBM Plex Sans/Mono/Serif, Instrument Sans, Instrument Serif, JetBrains Mono, Manrope,
Martian Mono, Newsreader, Onest, Outfit, Recursive, Red Hat Display/Text/Mono, Schibsted Grotesk,
Sora, Space Grotesk, Space Mono, Spline Sans, Spline Sans Mono, Syne, Unbounded.

Load them from Google Fonts with a `<link>`. Each direction picks its own, deliberately.

## Technical requirements (every direction)

- **One self-contained HTML file.** CSS and JS inline, with no frameworks. Google Fonts is the
  only external request. Inline the logo SVG.
- **Reactive to its own size.** The app root is a CSS container (`container-type: size`). Use
  container queries, not viewport media queries, because it must work inside an Acto pane.
  Four layouts are required:
  - **Window:** about 1440×900, the full experience.
  - **Wide pane:** about 900×420, short and wide.
  - **Tall pane:** about 420×860, narrow and tall.
  - **Glance:** about 360×300, the tiny tile. It shows only what matters: needs-you count and
    items, a fleet health summary, and usage limits.
- **Demo harness.** A thin toolbar outside the app frame switches between those four presets.
  The frame animates its width and height, so the reflow is visible. It also has a "live"
  toggle.
- **Live mock data.** About every 3 seconds something changes:
  - a member goes busy or idle;
  - token and context meters tick up;
  - a new needs-you arrives with one orchestrated attention animation, and answering it
    animates it away.
  - Motion answers actions: opening, expanding, confirming.
  - Respect `prefers-reduced-motion`.
- **Static mode for Figma capture.** `?static=1&preset=window|wide|tall|glance` hides the
  harness, freezes animation and timers (state at t=0), and renders the app at exactly that
  preset size at page origin.
- **Quality floor:**
  - visible keyboard focus;
  - real buttons;
  - accessible contrast (text at least 4.5:1, glyphs at least 3:1);
  - a working ⌘K palette;
  - clicking a member opens its detail or actions.

## Mock data

Use this realistic fleet:

- **Fleet MAIN.** Admiral: idle 40m, topic "1 crew busy", Opus 5.5, ctx 61%. Crew:
  minutes-scribe, busy 40s, "Take the minutes of the fleet review".
- **Squadron MAIN/ARGOS:**
  - COMMODORE: busy 30m, "Reviewing BOLT's importer plan against the squadron brief", Opus 5.5,
    ctx 44%.
  - BOLT: busy 50m, "2 crew busy, 1 failed", Sonnet 5.5, ctx 88%. Crew:
    - code-reviewer, failed 4m, "review the importer diff";
    - general-purpose, busy 1m, "fix layout bug";
    - job #7, pending, "importer: parser edge cases".
  - BOOM: idle 1h, "Committed 3f9a2c1: probe logs rotate daily; 48/48 tests pass", Sonnet 5.5.
  - INGEST: busy 3m, "Indexing the October log batch", Haiku 5.5.
- **Squadron MAIN/KITS:**
  - COMMODORE: **needs you** 16m, "permission prompt: run `nimitz rm ef22ef22`?".
  - DOCS: stopped 1h.
  - PIPELINE: **needs you** 13m, "question: ship the flaky test fix now or after the release?".
- **Stowaways:**
  - "one-off probe": dead 1d, fix `nimitz rm ef22ef22`;
  - "[KITS]-LEAD": legacy, live 8h, fix `nimitz adopt ab99ab9`.
- **Fleets FORGE and LAB:** smaller (FORGE all idle; LAB with 1 busy ship).
- **KB:** in step, 142 pages, last commit 3m ago "ingest(auto): probe logs rotate daily".
- **Account:** 5-hour usage 64% (resets in 1h 52m); weekly 38% (resets Thu 09:00). Claude Code
  2.1.280, not yet tested by nimitz.
- **Totals:** 3 fleets, 12 live, 2 need you, 9 errors, 7 warnings.

## Process

1. Follow the frontend-design guidance:
   `~/.claude/plugins/cache/claude-plugins-official/frontend-design/1.1.1/skills/frontend-design/SKILL.md`.
   Read it first. Plan colour, type, layout and principles, review the plan against the brief,
   then build.
2. Critique with real screenshots. Use headless Chrome on all four presets in static mode, and
   fix what looks wrong:
   `"/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" --headless=new --hide-scrollbars --window-size=1440,900 --screenshot=OUT.png "file:///ABS/PATH.html?static=1&preset=window"`
   Set `--window-size` to each preset's size, and keep screenshots in your own temporary folder.
3. Only write your own file in this folder. Don't commit.
