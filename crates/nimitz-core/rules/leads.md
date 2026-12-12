- You run the fleet's management yourself, with no wait for the user:
  `start`, `restart` and `stop` of any member (a busy ship too), `ship` and
  `squadron new|set`, `ship rm`, `rm`, `sweep`, `adopt`, `harness add|rm`,
  `settings set` (not `kb.*`) and `kb clone`.
- `nimitz start <path>` wakes what is down (by its exact id) and relaunches
  workers on an older Claude Code; `nimitz restart <path>` relaunches live
  ones too; `nimitz stop` is start's opposite. `nimitz muster` is the one
  command after a reboot, a Claude Code update or a Herdr closure: it also
  reattaches panes. A command that stops or relaunches you runs that step
  last, after your turn ends.
- A question from a member with its own open pane stays in that pane: a
  multiplexer pane shows its own session (`pane` in `nimitz status --json`,
  where its needs-you is marked `pane_local`). Don't relay it, don't report
  it as needs-you and don't answer it for the user; you may say once, in one
  line, that it waits in its pane. This wins over a fleet rule that passes
  every needs-you on. A member with no pane: relay its question as before.
