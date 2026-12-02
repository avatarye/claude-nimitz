# Admiralty to Flagbridge design alignment

Reference: Flagbridge, the web GUI of Nelson (the user's Copilot fleet app), as of 2026-12-01.
Target: `crates/admiralty` on `dev`.

The user's scope: align Admiralty with Flagbridge, spacing and layout first. Keep Admiralty's
**icons** (the rope-rim rank badges, the logo, the round bead emblems) and its **capsule shapes**
(round-ended card bodies, pill chips, pill capsules, round buttons, count discs). Everything else
follows Flagbridge. Nelson or Copilot features, data and wording are out of scope.

How "keep the capsule" is read here: wherever Flagbridge draws a square box (2 px radius), Admiralty
draws the same box at the same size and spacing, with fully rounded ends (radius = height / 2).
Overlays (sheet, palette, toast) keep a modest Admiralty radius.

## Web GUI (web/index.html)

| Area | Flagbridge | Admiralty now | Plan |
| --- | --- | --- | --- |
| Type | Segoe UI Variable stack; body 11.5/16, meta 10/13, heading 13/18, mono Cascadia 10 | Archivo from Google Fonts, 12 to 15 px with `font-stretch`; Red Hat Mono | Port: system stack, Flagbridge sizes, no web-font fetch |
| Page | `#0D1117` with a sea-chart texture (grain + 38 px grid, drifting 1 px steps) | `#272822` flat | Port |
| Bars | header, filter and status bars `rgba(22,27,34,.92)` + 6 px blur, 1 px `#3A3B32` hairlines | `#1F201B`, `#45463B` lines | Port |
| Neutrals | fg `#F8F8F2/#CFCFC2/#A8A698`, strokes `#5C5D50/#45463B/#3A3B32`, hover `#3E3F36`, brand `#66D9EF` | same Monokai inks; no brand colour | Port tokens (brand cyan for focus/primary) |
| Status | each row is a translucent tint of its status hue over the page, plus a 1 px hairline of the same hue: needs `rgba(249,38,114,.40)`/line `.6`, busy `rgba(166,226,46,.20)`/`.32`, idle `rgba(161,157,134,.12)`/`.2`, unknown violet, off transparent with `#48473E` line | opaque `color-mix` card fills, busy background pulses | Port; status icon colours as Flagbridge (needs pulse, busy spinner) |
| Header | one row, 38 px; logo 42 px round, hanging a third below the header; tabs 8 px padding, 11.5 px, selected = 600 weight + 2 px underline inset 8 px; count badges 14 px; search icon at the right | two rows: 60 px logo + tabs + usage ring, then a wrapping filter row | Port; keep Admiralty's logo and pill count discs; usage ring kept (Admiralty feature), shrunk to 30 px, left of search |
| Filters | own bar above the status bar, collapsible to a one-line summary (`filters · ...`), chips 22 px, 10 px text, wrap, chevron at right | in the header, 24 px pills | Port position, sizes and fold; chips stay pills; Admiralty's filter meanings unchanged |
| Quick switch | ten member slots above the filters | none | Port (the user asked for it): web bar above the filters, TUI list on the right, shared slots |
| Status bar | 19 px, 10 px text, gap 10 | 23 px, 10.5 px | Port |
| List padding | 16  8 12 (clears the hanging logo) | 5 8 20 | Port |
| Hierarchy | indentation only: +11 px per level, no lines | tree edges in rank metals, a squadron band behind each squadron | Port: drop edges and band |
| Row | one line, 28 px live / 24 px not live; 1 px apart; 5 px above a commodore; 10 px between fleets | 52 px two-line cards (34 px when no topic), 5 px apart, 15 px above a commodore | Port; capsule ends |
| Row content | icon 16 px, name 600 11.5, status icon 14, then fixed right slots: issue 14, age 28, context ring 14, model mark 18, details button 24 | badge 44 px (scaled), name 15 px, status icon, context capsule, age capsule, pane button; topic on line 2 | Port exactly (the user asked for the whole ship box to follow Nelson); badge drawn 20 px in the capsule's round end |
| Names | admiral row "ADMIRAL"; commodore row = squadron name only; ship row = ship name only (squadron prefix hidden) | `SQ/COMMODORE`, `SQ/SHIP` | Port |
| Topic | not on the row: "said" heads the open panel | line 2 of every card | Port |
| Open panel | under the row, `--panel` background, 2 px top band in the status hue | inside the card body, border-top | Part of the capsule: the row's lower ends square off, the panel carries its tint and hairline down to round lower corners |
| Interaction | a click on the box is enter (pane, else fold, else open); the info button opens the details, one at a time; a commodore's icon folds | a click opens the details; a pane button jumps | Port |
| Ask (needs you) | MessageBar: 1 px needs line, 3 px left bar, pink 14% tint, 8 10 padding | border-top section | Port |
| Buttons | 26 px, 10 px pad, 600 11.5; small 19 px; primary brand cyan | 26 px, 11.5, primary needs-pink | Port sizes and colours; keep rounded |
| Folded squadron | beads 10 px squares | 20 px round beads with emblems on a gold rope | Keep round emblem beads (icon), 16 px, drop the rope |
| Stub (needs view) | 22 px row at 60% opacity | badge shrinks onto the edge | Port |
| Narrow | `fitRows()` drops age, then context, then model, on every row at once | compact two-line card under 440 px | Port `fitRows()`; drop the compact mode |
| Pixel snap | `--sN` sizes snapped to whole device pixels | none | Port |
| Motion | hover lift 1 px, needs-you breathing border, rows enter once, chart drift, logo rim shine | busy card pulse, badge-to-bead flight | Port Flagbridge's; keep the bead flight |
| Crew and jobs | none (Admiralty only) | 28 px capsules under a ship | Keep, restyled as 24 px rows one level in |
| Cursor | 2 px brand outline inside the row | overlay ring `#66D9EF` | Keep the overlay mechanism, Flagbridge's colour and inset |

## TUI

The two TUIs already share their layout, palette (`theme.rs::mono` is byte-identical), column widths,
row structure, frames and overlays. Checked by a normalised diff of the sources and by comparing
`dump --demo` screens cell by cell. What is left:

| Area | Flagbridge | Admiralty now | Plan |
| --- | --- | --- | --- |
| Help panel | intro line, then sections (Move, Find, Act, Configure, General), each a blank line and a bold heading; key column = longest key + 2; descriptions in the soft colour; text one column short of the scrollbar; legend heading "Icons" (`render.rs:828-857`, `app.rs:388`) | one heading "Keys (vim style)", a flat list, a fixed 18-column key column, descriptions in FG (`render.rs:514-521`, `app.rs:292`) | Port |
| Plurals | "1 error", "1 warning" | always "errors", "warnings" | Port |
| Pane dot | always accent | coloured by the Herdr pane state | Keep: Flagbridge's comes from Nelson not reading pane state |
| Key hint | `? help`, panel titled `help` | `? keys`, panel titled `keys` | Keep "keys": both web pages say "? keys" |
| Quick switch, alt-digit tabs | present | absent | Port (the user asked); the TUI draws the quick box only once a slot is filled |
| Fleet state Unknown | present | absent | Skip: status model, not design |

Note: Flagbridge moved on while this was written (`6b710cd`, filter chips only: 3 px chip
margins, the "N hidden" chip in the chip flow with a reset icon). The web plan follows that latest
file.

## Decisions made on the way

- The user asked mid-mission for the quick switch, for the details panel to join the capsule, and for the whole ship box to behave as Nelson's. All three are in.
- The quick slots live in the TUI's state file, so `admiralty-ui` goes to format 3 (a stamp-only migration step).
- One deviation from Nelson: the TUI's quick box shows only once a slot is filled; Nelson always draws it.

## Order of work

1. Web tokens, type, page and bars.
2. Web header and the filter bar at the bottom.
3. Web rows: one-line capsules, indentation, slots, names, open panel.
4. Web motion, fitRows, pixel snap; drop compact mode.
5. TUI.
