# Plan: Admiralty web GUI (`admiralty serve`)

Build the approved side-panel design
(`docs/design/admiralty-gui/d-sidepanel.html`, Figma "K · Side panel v7")
as a real local web app fed by live nimitz data. Acto will host it in a pane;
it must also work in any browser.

## Shape

- **The command:** `admiralty serve [--port N] [--demo | --fixture FILE | --sandbox DIR] [--interval SECS] [--open]`
  - It lives in the existing admiralty crate as a new module `web.rs`, reusing:
    - `DataSource` (data.rs);
    - `actions::{prepare, prepare_start, apply, available, jump_target, MessagePlan, signal_command}`.
  - No second crate and no async runtime.
- **HTTP:** `tiny_http`, a small synchronous server.
  - A loader thread refreshes the `Bundle` every `--interval` (default 2 s), as the TUI's loader does.
  - Server threads read the latest model behind an `Arc<RwLock<_>>`.
- **Port and discovery:**
  - The default port is 7690; `--port 0` picks a free one.
  - On start, the server writes `$NIMITZ_HOME/admiralty-web.json` as `{url, port, token, pid, started_at}` and removes it on exit.
  - Acto, or any host, reads that file to find the server. A host that starts the server itself can also pass `--token T`.
- **Security:**
  - Bind to 127.0.0.1 only.
  - Generate a random token at start and print the URL as `http://127.0.0.1:PORT/?t=TOKEN`.
  - Every `/api/*` call must carry `X-Admiralty-Token`, or `t=` for the event stream.
  - Reject a non-local `Host` header, to defend against DNS rebinding.
- **Endpoints:**
  - `GET /healthz`: returns 200 `ok` with no token and no data. It's for readiness probes such as Acto's process-compose.
  - `GET /`: the app. One HTML file embedded with `include_str!` from `crates/admiralty/web/index.html`.
  - `GET /api/model`: the view model as JSON (below).
  - `GET /api/events`: Server-Sent Events. It pushes `model` whenever the model changes and a heartbeat every 15 s.
  - `POST /api/act` with `{target, act, confirm}`. It runs `available` and `prepare`, and returns the plan text. Only `confirm: true` runs `apply`.
    - Dangerous acts (stop, rm, config-rm, `--force`) always need the confirm round-trip.
    - The result goes to the TUI's log (`actions::log`).
  - `POST /api/message` with `{member, text}`: `nimitz signal <id> <text>`. It's used for answering a needs-you question and for "message".
  - `POST /api/jump` with `{member}`: focuses the member's Herdr pane through `jump_target` and the mux.
- **View model:** `web_model.rs`, a pure function from `Bundle` + now to a serde struct, unit-tested on `fixtures::demo()`.
  - fleets → admiral, squadrons → commodore + ships → crew/jobs, stowaways, issues;
  - per member: id path, rank, status, topic, age, the needs-you question or permission text, pane id, crew counts;
  - fleet state (FleetState) for the row-2 filters;
  - totals and versions for the status bar.
  - It reuses the TUI's own derivations in view.rs (status words, crew roll-up, fleet state, issue severity) rather than re-deriving them.

## Front end

Port `d-sidepanel.html` into `crates/admiralty/web/index.html`:
- Replace the mock data and live-mock timer with `fetch('/api/model')` and the `EventSource`. Keep the static/demo harness only under `?demo=1`.
- Wire buttons to the endpoints:
  - Approve/Deny/answer → `/api/message`;
  - pane button → `/api/jump`;
  - menu commands → `/api/act`, plan then confirm.
- Keep the animations and the whole visual design unchanged.

**Data the design shows but nimitz doesn't collect yet:** model, context %, tokens, cost, and the 5-hour/weekly usage limits.
- Phase 1 hides those capsules and the usage ring when the field is absent. The layout must not break.
- Phase 2 adds collection in nimitz-core, from the session transcript's usage and the status-line rate limits. That is a separate decision; ask the user first.

## Tests

- **Unit:** the view model on the demo fixture covers every rank and status, stowaways and issues.
- **Unit:** token, Host and dangerous-act confirm checks.
- **Smoke:** start `serve --demo` on port 0, GET `/` and `/api/model`, check the JSON shape, and check that an untokened `/api/model` returns 401.
- Run `cargo test -p admiralty`, plus clippy on the new code.
- **Manual:** run `admiralty serve` against the live fleet and screenshot it with headless Chrome.

## Out of scope for phase 1

- the landscape layout;
- Acto integration (Acto just loads the URL);
- collecting model, token and usage-limit data;
- Windows-specific checks beyond compiling.
