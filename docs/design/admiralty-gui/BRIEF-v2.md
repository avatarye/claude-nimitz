# Admiralty GUI v2: vertical side panel

The user rejected directions A (Bridge), B (Chart) and C (Logbook). This brief replaces their
layouts; keep everything else from `BRIEF.md`: what Admiralty is, the mock data, the logo
identity, the font list and the technical requirements.

## The main use: a side panel

Admiralty will mostly live as a **narrow, tall side panel**, so get this layout right first. It
must work well from 340 to 480 px wide and 700 to 1000 px tall. A landscape layout comes later; it
only needs to not break now.

It is **one column with a fixed header**. Only the body scrolls.

## Header (fixed, compact: at most about 64 px)

- Logo mark (small) and the current fleet, with a switcher for the other fleets.
- The fleet numbers at a glance: live, busy, need you, errors.
- Claude Code usage limits: the 5-hour and weekly percentages as two tiny meters, each with its
  reset time.
- A **menu button** that opens a sheet or panel holding every command:
  - fleet operations: up, bring back, sweep, layout, remove machine;
  - new fleet, new squadron, new ship;
  - KB ask and KB note;
  - the ⌘K palette.
- Commands are not laid out on the main screen. The user usually changes the fleet through an
  agent, not by clicking.

## Controls row (fixed, under the header)

- **A view toggle, Fleet ↔ Needs you.** It is the most prominent control and shows a count badge
  on Needs you.
- **Quick, flexible filtering:**
  - chips for state (needs you, busy, idle, stopped, error) that combine;
  - squadron chips;
  - a model filter;
  - a text search.
  - Show how many members are hidden, with one-tap clear.
- Keep it compact: one line, which may scroll sideways, plus an expandable "more filters" area.

## Body: the fleet hierarchy

This is the heart of the design. The hierarchy must read instantly: admiral → commodores → ships
→ crew, with stowaways set apart.

**Cards as nodes, joined by drawn edges.** Edges are tree connectors running from each parent
card down to its children, like a vertical org chart or file tree. Draw them in SVG or CSS
borders, coloured by the child's rank.

**A custom rank icon set**, drawn as your own inline SVG in one consistent style, with nautical
meaning and no generic icons:
- admiral: for example a fouled anchor with a star, or the rope-ring commander;
- commodore: a broad pennant;
- ship: a hull;
- crew: a small knot or sailor;
- job: a logbook tick;
- stowaway: a hull with a question mark.

**A rank colour per level**, kept separate from status colour. Rank is shown by the icon and a
coloured spine or edge; status by a state pill or dot. They must never be confused. Build both
sets from the logo palette (terracotta `#D77757`, rust `#A3533A`, brown `#5C2C1E`, cream
`#FBE6DA`, charcoal `#373737`), with clearly distinct status hues for needs you, busy, idle,
stopped, error and warn.

**Collapsed card (compact)** shows:
- rank icon, name and state pill;
- a one-line topic;
- model chip, context mini-meter and age.

**A dropdown on each card** (chevron or tap) expands it in place, animated, to show:
- info: folder, session id, pane, tokens in/out, cost, its crew and jobs;
- the member's commands: open pane, message, relaunch, start/stop; for a stowaway, adopt or
  remove.
- Dangerous commands are styled as dangerous and ask to confirm.

Squadrons can collapse to a one-line summary, such as "ARGOS · 4 ships · 3 busy".

## The Needs-you view (the signature interaction)

The toggle animates the same tree into the Needs-you view. Don't use a separate list.

- Ship and crew nodes that need nothing **collapse**: they shrink to slim stubs or dots on the
  edges, or fold away. The path from the admiral to each needs-you node stays visible, so the
  hierarchy is still readable.
- Needs-you nodes **expand** to show:
  - the full question or permission request (for example the exact command);
  - quick-reply chips or Approve and Deny;
  - a text input for the answer;
  - an open-pane button.
- Toggling back reverses the animation. Use FLIP-style layout animation: smooth, about 300 to
  450 ms, eased.
- Answering an item animates it away. The count updates, and if nothing is left the view says so
  and offers to go back.
- Respect `prefers-reduced-motion`; switch instantly then.

## Harness and static mode

- The harness switches width presets: 360×900, 420×900 and 480×900. Optionally add a 900×560
  "landscape check" that only must not break.
- It also toggles live mock updates, as before.
- Static mode for Figma capture: `?static=1&w=420&h=900&view=fleet|needs`, plus `&open=bolt` to
  show one card expanded.

## Deliverable

One self-contained file: `d-sidepanel.html` in this folder. Critique it with headless Chrome
screenshots (at least 420×900 in Fleet view, in Needs-you view, and with a card expanded, plus
360×900) and fix what looks wrong. Don't commit.
