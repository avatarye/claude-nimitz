//! `nimitz init` and `nimitz doctor [--fix]` (plan-v3 5.2, 8.1).
use crate::run::refusal;
use crate::{out, Ctx};
use nimitz_core::{Plan, Step};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// The events the binary needs the plugin to register (plugin/hooks/hooks.json).
pub const HOOK_EVENTS: [&str; 9] = [
    "SessionStart",
    "SessionEnd",
    "UserPromptSubmit",
    "Stop",
    "Notification",
    "SubagentStart",
    "SubagentStop",
    "PreToolUse",
    "PermissionRequest",
];

/// The PreToolUse matchers the binary needs: the signal rule and the
/// needs-you notice. A per-turn rules update on PreToolUse
/// (`hook::UPDATE_EVENTS`) needs an entry with no matcher as well.
const PRE_TOOL_MATCHERS: [&str; 2] = ["SendMessage", "AskUserQuestion"];

/// Every (event, matcher) the plugin must register; `None` is "any entry".
fn needed_hooks() -> Vec<(&'static str, Option<&'static str>)> {
    let mut v: Vec<(&str, Option<&str>)> = HOOK_EVENTS.iter().map(|e| (*e, None)).collect();
    v.extend(PRE_TOOL_MATCHERS.iter().map(|m| ("PreToolUse", Some(*m))));
    if nimitz_core::hook::UPDATE_EVENTS.contains(&"PreToolUse") {
        v.push(("PreToolUse", Some("")));
    }
    // the KB agents' guard, on every tool (`nimitz hook kb-guard`)
    v.push((KB_GUARD, Some("")));
    // the fleet's harness rules, an entry of their own (`nimitz hook rules harness`)
    v.extend(HARNESS_RULES.iter().map(|e| (*e, None)));
    v
}

/// How `registered_hooks` names the entries that run `nimitz hook rules`
/// (the fleet's harness rules, at a session start and at each prompt).
const HARNESS_RULES: [&str; 2] = ["SessionStart:rules", "UserPromptSubmit:rules"];

/// How `registered_hooks` names the PreToolUse entry that runs `nimitz hook kb-guard`.
const KB_GUARD: &str = "PreToolUse:kb-guard";

/// The (event, matcher) pairs a hooks.json (the plugin's, or a settings
/// file's `hooks`) registers with a `nimitz hook <Event>` command. A missing
/// matcher reads as "" (every tool). The PreToolUse entry that runs `nimitz
/// hook kb-guard` is named `KB_GUARD` (it is not the PreToolUse handler).
fn registered_hooks(hooks: &Value) -> Vec<(String, String)> {
    let mut out = vec![];
    let Some(events) = hooks.as_object() else { return out };
    for (event, entries) in events {
        for entry in entries.as_array().into_iter().flatten() {
            for h in entry["hooks"].as_array().into_iter().flatten() {
                let cmd = h["command"].as_str().unwrap_or("");
                let args: Vec<&str> = h["args"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                if !cmd.contains("nimitz") || !(args.contains(&"hook") || cmd.contains(" hook ")) {
                    continue;
                }
                let guard = args.contains(&"kb-guard") || cmd.contains(" hook kb-guard");
                let harness = args.get(1) == Some(&"rules") || cmd.contains(" hook rules");
                let name = if guard && event == "PreToolUse" {
                    KB_GUARD.to_string()
                } else if harness {
                    format!("{event}:rules")
                } else {
                    event.clone()
                };
                out.push((name, entry["matcher"].as_str().unwrap_or("").to_string()));
            }
        }
    }
    out.dedup();
    out
}

/// The events whose `nimitz hook` entry is one command string (`"command":
/// "nimitz hook X"`, no `args`). Claude Code runs such a hook under `sh -c`,
/// so the hook's parent is a shell: the pid-chain fallback usually finds the
/// Claude Code process, but the plugin's own form is `command` + `args`
/// (r3-e2e.md finding 7).
fn string_form_hooks(hooks: &Value) -> Vec<String> {
    let mut out = vec![];
    let Some(events) = hooks.as_object() else { return out };
    for (event, entries) in events {
        let stringy = entries.as_array().into_iter().flatten().any(|entry| {
            entry["hooks"].as_array().into_iter().flatten().any(|h| {
                let cmd = h["command"].as_str().unwrap_or("");
                h.get("args").is_none() && cmd.contains("nimitz") && cmd.contains(" hook ")
            })
        });
        if stringy {
            out.push(event.clone());
        }
    }
    out.sort(); // named in one order, whatever order the file has
    out
}

/// What `needed_hooks` lacks in `registered`, named for the user.
fn missing_hooks(registered: &[(String, String)]) -> Vec<String> {
    needed_hooks()
        .into_iter()
        .filter(|(e, m)| !registered.iter().any(|(re, rm)| re == e && m.map(|m| m == rm || rm.is_empty() || rm == "*").unwrap_or(true)))
        .map(|(e, m)| match m {
            Some("") => format!("{e} (every tool)"),
            Some(m) => format!("{e} (matcher {m})"),
            None => e.to_string(),
        })
        .collect()
}

/// The installed nimitz plugin's hooks.json: `NIMITZ_PLUGIN_HOOKS` (tests),
/// else the `installPath` of the `nimitz@...` entry in Claude Code's
/// `plugins/installed_plugins.json`.
fn plugin_hooks_path(ctx: &Ctx) -> Option<PathBuf> {
    if let Some(p) = ctx.vars.get("NIMITZ_PLUGIN_HOOKS").filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(p));
    }
    let installed = read_json(&ctx.env.claude_home.join("plugins/installed_plugins.json"))?;
    let plugins = installed.get("plugins")?.as_object()?;
    let (_, entries) = plugins.iter().find(|(k, _)| k.starts_with("nimitz@"))?;
    let path = entries.as_array()?.iter().find_map(|e| e["installPath"].as_str())?;
    Some(PathBuf::from(path).join("hooks/hooks.json"))
}

/// Fields nimitz reads in Claude Code's files (the pinned formats).
const SESSION_FIELDS: [&str; 4] = ["pid", "sessionId", "status", "kind"];
/// (`name` is not pinned: Claude Code writes none for a copy of a running
/// job, and nimitz reads a missing one as "", acceptance F5)
const JOB_FIELDS: [&str; 3] = ["sessionId", "state", "cwd"];

fn settings_path(ctx: &Ctx) -> PathBuf {
    ctx.env.claude_home.join("settings.json")
}

fn read_json(p: &Path) -> Option<Value> {
    std::fs::read(p).ok().and_then(|b| nimitz_core::evidence::first_json(&b))
}

fn trusted(ctx: &Ctx, dir: &Path) -> bool {
    nimitz_core::evidence::folder_trusted(&ctx.env, &mut Default::default(), &dir.to_string_lossy())
}

// ------------------------------------------------------------------ init

pub fn init(ctx: &Ctx) -> Result<i32, String> {
    ctx.args.allow(&["--label"])?;
    ctx.args.at_most(0)?;
    let label = match ctx.args.value("--label") {
        Some(l) => l.to_string(),
        None => crate::crud::machine_label(ctx)?,
    };
    let mut plan = Plan { summary: format!("init nimitz on this machine as {label}"), ..Default::default() };
    if !nimitz_core::config::valid_label(&label) {
        plan.refusals.push(refusal("config.invalid", format!("machine label {label:?} is not {}", nimitz_core::config::LABEL_RULE), Some("nimitz init --label <label>".into()), None));
    }
    // registry::load fills in a label when there is no file yet; only a saved one counts.
    let saved = ctx.env.registry_path().is_file();
    let reg = nimitz_core::registry::load(&ctx.env);
    if saved && !reg.machine.is_empty() && reg.machine != label {
        plan.refusals.push(refusal(
            "config.invalid",
            format!("this machine is already labelled {:?}", reg.machine),
            Some(format!("nimitz init --label {}", reg.machine)),
            None,
        ));
    }
    let mk = |p: &Path, why: &str| Step { id: None, cmd: vec!["mkdir".into(), p.to_string_lossy().into_owned()], cwd: None, why: why.into() };
    if !ctx.env.home.is_dir() {
        plan.steps.push(mk(&ctx.env.home, "the data root (fleets live here)"));
    }
    if !ctx.env.state.is_dir() {
        plan.steps.push(mk(&ctx.env.state, "per-machine registry and events (never synced)"));
    }
    // the data root holds every lead's folder: Claude Code must trust it
    if !trusted(ctx, &ctx.env.home) {
        match nimitz_core::trust::too_broad(&ctx.env, &ctx.env.home) {
            None => plan.steps.push(nimitz_core::trust::step(&ctx.env, None, &ctx.env.home)),
            Some(why) => plan.warnings.push(nimitz_core::Issue { code: "trust.broad".into(), severity: nimitz_core::Severity::Warn, message: why, fix: None, id: None }),
        }
    }
    if !saved || reg.machine != label {
        plan.steps.push(Step {
            id: None,
            cmd: vec!["label".into(), label.clone()],
            cwd: None,
            why: format!("record this machine's label in {}", ctx.env.registry_path().display()),
        });
    }
    let code = match ctx.gate(&plan) {
        out::Go::Exit(0) if plan.steps.is_empty() => 0,
        out::Go::Exit(c) => return Ok(c),
        out::Go::Run => {
            for s in &plan.steps {
                let r = match s.cmd[0].as_str() {
                    "mkdir" => std::fs::create_dir_all(&s.cmd[1]).map_err(|e| e.to_string()),
                    "trust" => nimitz_core::trust::write(&ctx.env, Path::new(&s.cmd[1])).map(|_| ()),
                    _ => nimitz_core::registry::update(&ctx.env, |r| {
                        r.version = nimitz_core::REGISTRY_VERSION;
                        r.min_nimitz = Some(nimitz_core::REGISTRY_MIN_NIMITZ.into());
                        r.machine = label.clone();
                    })
                    .map_err(|e| e.to_string()),
                };
                match r {
                    Ok(()) => out::ok(&s.cmd.join(" ")),
                    Err(e) => {
                        out::error(&format!("{}: {e}", s.cmd.join(" ")));
                        return Ok(1);
                    }
                }
            }
            0
        }
    };
    let d = doctor_report(ctx, false);
    Ok(code.max(d))
}

// ------------------------------------------------------------------ trust

/// `nimitz trust <folder>`: Claude Code's trust for the folder's git root
/// (or the folder outside git), written as Claude Code writes it: it lets
/// the folder's own .claude settings, hooks and MCP servers run.
pub fn trust(ctx: &Ctx) -> Result<i32, String> {
    ctx.args.allow(&[])?;
    let dir = ctx.args.need(0, "folder")?;
    ctx.args.at_most(1)?;
    let p = Path::new(dir);
    let mut plan = Plan { summary: format!("trust {}", nimitz_core::trust::shown(&ctx.env, p).display()), ..Default::default() };
    if let Some(why) = nimitz_core::trust::too_broad(&ctx.env, p) {
        plan.refusals.push(refusal("trust.broad", why, None, None));
    } else if !p.is_dir() {
        plan.refusals.push(refusal("folder.missing", format!("{dir} is not a folder"), Some(format!("mkdir -p {}", out::quote(dir))), None));
    } else if !nimitz_core::trust::is_written(&ctx.env, p) {
        plan.steps.push(nimitz_core::trust::step(&ctx.env, None, p));
    }
    Ok(match ctx.gate(&plan) {
        out::Go::Exit(c) => c,
        out::Go::Run => out::outcome(&plan, &nimitz_core::config::apply_config_plan(&ctx.env, &plan)),
    })
}

// ------------------------------------------------------------------ doctor

struct Report {
    errors: usize,
    fixes: Plan,
}

impl Report {
    fn ok(&mut self, s: &str) {
        out::ok(s);
    }
    fn info(&mut self, s: &str, fix: Option<&str>) {
        out::line(&format!("[INFO] {s}"));
        if let Some(f) = fix {
            out::line(&format!("       fix: {f}"));
        }
    }
    fn warn(&mut self, s: &str, fix: Option<&str>) {
        out::warn(s);
        if let Some(f) = fix {
            out::line(&format!("       fix: {f}"));
        }
    }
    fn err(&mut self, s: &str, fix: Option<&str>) {
        self.errors += 1;
        out::error(s);
        if let Some(f) = fix {
            out::line(&format!("       fix: {f}"));
        }
    }
}

/// `nimitz rules [<path>...]`: the rules each member the paths cover is
/// given at a session start (a member caller: its own when no path is
/// given): its role's, then its fleet's harness rules, which come from their
/// own hook entry. Several members: each under a `== <id> ==` line. Read-only.
pub fn rules(ctx: &Ctx) -> Result<i32, String> {
    ctx.args.allow(&[])?;
    let ids = match (ctx.args.pos.is_empty(), nimitz_core::sessions::verified(&ctx.caller)) {
        (false, _) => {
            let paths = crate::members::parse_paths(&ctx.args.pos)?;
            match nimitz_core::paths::resolve(&ctx.snap(), &paths) {
                Ok(ids) => ids,
                Err(i) => {
                    out::issue(&i);
                    return Ok(1);
                }
            }
        }
        (true, Some(id)) => vec![id.clone()],
        (true, None) => return Err(format!("missing path ({})", nimitz_core::paths::FORMS)),
    };
    for (n, id) in ids.iter().enumerate() {
        if ids.len() > 1 {
            println!("{}== {id} ==", if n > 0 { "\n" } else { "" });
        }
        print!("{}", nimitz_core::rules::text_for(&ctx.env, id));
    }
    Ok(0)
}

pub fn doctor(ctx: &Ctx) -> Result<i32, String> {
    ctx.args.allow(&["--fix"])?;
    ctx.args.at_most(0)?;
    Ok(doctor_report(ctx, ctx.args.flag("--fix")))
}

/// Herdr's config: `HERDR_CONFIG_PATH`, else `~/.config/herdr/config.toml`
/// (Windows: `%APPDATA%\herdr\config.toml`) (read-only). Checked when the
/// file is there or nimitz runs with Herdr.
pub fn herdr_config_path(ctx: &Ctx) -> PathBuf {
    let var = |k: &str| ctx.vars.get(k).filter(|p| !p.is_empty()).cloned();
    match var("HERDR_CONFIG_PATH") {
        Some(p) => PathBuf::from(p),
        None if cfg!(windows) && var("APPDATA").is_some() => PathBuf::from(var("APPDATA").unwrap_or_default()).join("herdr").join("config.toml"),
        None => PathBuf::from(var("HOME").unwrap_or_default()).join(".config").join("herdr").join("config.toml"),
    }
}

/// Is `[session] resume_agents_on_restore = false` set in the Herdr config
/// `text`? `None` when the file does not parse.
pub fn herdr_resume_off(text: &str) -> Option<bool> {
    let v: toml::Value = toml::from_str(text).ok()?;
    Some(v.get("session").and_then(|s| s.get("resume_agents_on_restore")).and_then(toml::Value::as_bool) == Some(false))
}

fn herdr_resume_check(ctx: &Ctx, r: &mut Report) {
    let path = herdr_config_path(ctx);
    let with_herdr = ctx.vars.get("HERDR_ENV").map(String::as_str) == Some("1") || ctx.vars.get("NIMITZ_MUX").map(String::as_str) == Some("herdr");
    if !path.is_file() && !with_herdr {
        return;
    }
    let fix = format!("set resume_agents_on_restore = false under [session] in {}  # nimitz never edits it", path.display());
    // where the machine checks providers (#12) Herdr's own `claude --resume`
    // runs with PATH's claude, none of the saved flags and no forced
    // selector: a member on any provider, unchecked. An error there.
    let gated = nimitz_core::provider::gated(&ctx.env);
    let effect = if gated {
        "after a Herdr restart Herdr runs `claude --resume` in every agent pane, with PATH's claude and none of the member's saved flags: it runs the conversation on whatever provider that shell selects, which nimitz never checks (this machine checks providers); it also holds the conversation interactively, so `nimitz start` cannot wake it (tab.resumed)"
    } else {
        "after a Herdr restart Herdr runs `claude --resume` in every agent pane, which holds a stopped or parked member's conversation interactively; `nimitz start` then cannot wake it until you /exit there (tab.resumed)"
    };
    let on = |r: &mut Report, what: String| if gated { r.err(&what, Some(&fix)) } else { r.warn(&what, Some(&fix)) };
    match std::fs::read_to_string(&path).ok().map(|t| herdr_resume_off(&t)) {
        Some(Some(true)) => r.ok(&format!("Herdr {}: resume_agents_on_restore is off", path.display())),
        Some(Some(false)) => on(r, format!("Herdr {}: resume_agents_on_restore is on (the default): {effect}", path.display())),
        Some(None) => on(r, format!("Herdr {} does not parse; resume_agents_on_restore may be on: {effect}", path.display())),
        None => on(r, format!("no Herdr config at {}, so resume_agents_on_restore is on (the default): {effect}", path.display())),
    }
}

/// The Herdr plugin's id (`herdr-plugin/herdr-plugin.toml`).
pub const HERDR_PLUGIN_ID: &str = "admiralty";

/// What `herdr plugin list --json` (Herdr 0.9: `{"result": {"type":
/// "plugin_list", "plugins": [InstalledPluginInfo]}}`) says of Admiralty's
/// plugin, against this nimitz's `version`.
#[derive(Clone, Debug, PartialEq)]
pub enum HerdrPlugin {
    /// linked, enabled, its manifest there at this version
    Ready { root: String },
    NotLinked,
    /// registered, but its manifest is gone (a moved or deleted checkout:
    /// Herdr keeps the row with a `manifest unavailable` warning)
    Gone { manifest: String },
    Disabled,
    /// another version than this nimitz's; `github`: a `plugin install`
    Version { root: String, version: String, github: bool },
}

/// `HerdrPlugin` from a `plugin list --json` reply; `None` when it is no
/// plugin list. A manifest is gone when Herdr warns so or the file is not there.
pub fn herdr_plugin_state(v: &Value, version: &str) -> Option<HerdrPlugin> {
    let result = v.get("result").filter(|r| r.get("type").and_then(Value::as_str) == Some("plugin_list"))?;
    let plugins = result.get("plugins")?.as_array()?;
    let Some(p) = plugins.iter().find(|p| p.get("plugin_id").and_then(Value::as_str) == Some(HERDR_PLUGIN_ID)) else { return Some(HerdrPlugin::NotLinked) };
    let s = |k: &str| p.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
    let manifest = s("manifest_path");
    let warned = p.get("warnings").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).any(|w| w.starts_with("manifest unavailable"));
    if warned || manifest.is_empty() || !Path::new(&manifest).is_file() {
        return Some(HerdrPlugin::Gone { manifest });
    }
    if p.get("enabled").and_then(Value::as_bool) == Some(false) {
        return Some(HerdrPlugin::Disabled);
    }
    let root = s("plugin_root");
    let linked = s("version");
    if linked != version {
        let github = p.pointer("/source/kind").and_then(Value::as_str) == Some("github");
        return Some(HerdrPlugin::Version { root, version: linked, github });
    }
    Some(HerdrPlugin::Ready { root })
}

/// The Herdr plugin of this build's repo when it is still on disk (the
/// folder that holds `herdr-plugin.toml`): what `doctor` links.
pub fn herdr_plugin_dir() -> Option<PathBuf> {
    let dir = nimitz_core::os::canonical(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../herdr-plugin")).ok()?;
    dir.join("herdr-plugin.toml").is_file().then_some(dir)
}

/// How to get the plugin: link this build's repo when it is on disk, else
/// install it from GitHub at this version's tag (Herdr keeps the checkout).
fn herdr_plugin_get(dir: Option<&Path>) -> String {
    match dir {
        Some(d) => format!("herdr plugin link {}", out::quote(&d.to_string_lossy())),
        None => format!("herdr plugin install avatarye/claude-nimitz/herdr-plugin --ref v{} --yes", env!("CARGO_PKG_VERSION")),
    }
}

/// `program args` with its output read, given up (killed) after `limit`:
/// a Herdr server that hangs never hangs `doctor`. The env is the caller's.
/// Its exit code, stdout and stderr, apart (a JSON answer is read from stdout
/// alone; stderr is for the message).
fn run_bounded(program: &str, args: &[&str], limit: std::time::Duration) -> Result<(i32, String, String), String> {
    use std::io::Read;
    let mut child = std::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("{program}: {e}"))?;
    let (tx, rx) = std::sync::mpsc::channel::<(usize, String)>();
    for (n, pipe) in [child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>), child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>)].into_iter().enumerate() {
        let tx = tx.clone();
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut p) = pipe {
                let _ = p.read_to_end(&mut buf);
            }
            let _ = tx.send((n, String::from_utf8_lossy(&buf).into_owned()));
        });
    }
    let deadline = std::time::Instant::now() + limit;
    let gave_up = || format!("`{program} {}` gave no answer within {} s (killed)", args.join(" "), limit.as_secs());
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) if std::time::Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(gave_up());
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(20)),
            Err(e) => return Err(format!("{program}: {e}")),
        }
    };
    let (mut out, mut err) = (String::new(), String::new());
    for _ in 0..2 {
        match rx.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now())) {
            Ok((0, t)) => out = t,
            Ok((_, t)) => err = t,
            Err(_) => return Err(gave_up()),
        }
    }
    Ok((status.code().unwrap_or(-1), out, err))
}

/// The Herdr plugin (#1): with `herdr` on PATH (or `NIMITZ_HERDR_BIN`),
/// Admiralty's plugin must be linked, enabled, there, and at this nimitz's
/// version, or the overlay key does nothing while everything else reads
/// ready. Herdr absent, or `plugin list --json` failing (a Herdr older than
/// 0.9): not checked, said as Info. `--fix` links this build's repo when it is
/// on disk (unlinking a row whose manifest is gone first), and nothing else.
/// The Admiralty web page on this machine (`admiralty_web::look`): its URL
/// when it runs, else why not. This command already started it if it could.
fn admiralty_web_check(ctx: &Ctx, r: &mut Report) {
    use nimitz_core::admiralty_web::{self as web, Start};
    let exe = std::env::current_exe().ok();
    let label = crate::crud::machine_label(ctx).unwrap_or_else(|_| "<label>".into());
    match web::look(&ctx.env, &ctx.vars, exe.as_deref()) {
        Start::Running(rec) => {
            r.ok(&format!("Admiralty web page at {} (pid {})", rec.url.unwrap_or_default(), rec.pid.unwrap_or_default()));
            if let Some(why) = web::off_reason(&ctx.env, &ctx.vars, exe.as_deref()) {
                r.info(&format!("Admiralty web page: nimitz does not start it again: {why}"), None);
            }
        }
        Start::Starting => r.info("Admiralty web page: starting (nimitz started it under a minute ago)", None),
        Start::Stopped => r.info("Admiralty web page: not running; the next nimitz command starts it", None),
        Start::Off(why) => {
            let fix = format!("nimitz machine set {label} --admiralty-web on");
            r.info(&format!("Admiralty web page: nimitz does not start it: {why}"), why.contains("this machine").then_some(fix.as_str()));
        }
        Start::Failed(at) => {
            let log = web::log_path(&ctx.env);
            let last = std::fs::read_to_string(&log).ok().and_then(|t| t.lines().rev().find(|l| !l.trim().is_empty()).map(|l| l.chars().take(200).collect::<String>()));
            let ago = (nimitz_core::evidence::now() - at).max(0.0) as u64;
            r.warn(
                &format!("Admiralty web page: not running; the start {}m ago ended{}", ago / 60, last.map(|l| format!(": {l}")).unwrap_or_default()),
                Some(&format!("run `admiralty serve` to see why ({} has its output); nimitz tries again {} min after its last start", log.display(), web::RETRY_S as u64 / 60)),
            );
        }
        Start::NoBinary => r.warn("Admiralty web page: no admiralty binary beside nimitz, on PATH or in ~/.cargo/bin", Some("cargo install --locked --path crates/admiralty  # in the claude-nimitz clone")),
        Start::Started(_) | Start::Error(_) => {}
    }
}

/// Signals between machines (`nimitz_core::relay`): the Tailscale CLI, this
/// machine's tailnet address, whether this machine's Admiralty listens there,
/// on macOS whether the application firewall lets it, and envelopes still
/// waiting for another machine.
fn relay_check(ctx: &Ctx, r: &mut Report) {
    use nimitz_core::relay;
    let waiting: Vec<relay::Queued> = relay::outbox(&ctx.env).into_iter().filter(|q| q.state == "queued").collect();
    let old = waiting.iter().filter(|q| nimitz_core::evidence::now() - q.envelope.sent_at > 3600.0).count();
    if old > 0 {
        let q = &waiting[0];
        r.warn(&format!("signals to other machines: {} waiting, {old} for over an hour (first: {}@{}, {})", waiting.len(), q.envelope.to, q.envelope.to_machine, q.note.as_deref().unwrap_or("not reached")), Some("is that machine awake, on the tailnet and running its Admiralty? this machine's Admiralty tries again every 30 s, for a day"));
    } else if !waiting.is_empty() {
        r.info(&format!("signals to other machines: {} waiting (tried again every 30 s)", waiting.len()), None);
    }
    let Some(cli) = relay::tailscale_cli(&ctx.vars) else {
        r.info("signals to other machines: no Tailscale CLI here (PATH, the macOS app, the Windows install), so none are sent or taken in", None);
        return;
    };
    let ip = match relay::self_ip(&cli) {
        Ok(ip) => ip,
        Err(e) => {
            r.warn(&format!("signals to other machines: Tailscale is not up here ({e})"), Some("start Tailscale; the Admiralty web page listens on its address when it starts"));
            return;
        }
    };
    let port = relay::port(&ctx.vars);
    let at = format!("{ip}:{port}");
    let listens = at.parse::<std::net::SocketAddr>().ok().is_some_and(|sa| std::net::TcpStream::connect_timeout(&sa, std::time::Duration::from_secs(1)).is_ok());
    if listens {
        r.ok(&format!("signals from other machines: this machine's Admiralty takes them in at {at}"));
    } else {
        r.warn(&format!("signals from other machines: nothing listens at {at}"), Some("restart the Admiralty web page (an older admiralty has no relay): stop it, and the next nimitz command starts it"));
    }
    #[cfg(target_os = "macos")]
    {
        let fw = "/usr/libexec/ApplicationFirewall/socketfilterfw";
        let ask = |args: &[&str]| std::process::Command::new(fw).args(args).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).to_lowercase());
        if ask(&["--getglobalstate"]).is_some_and(|s| s.contains("enabled")) {
            let admiralty = nimitz_core::env::which("admiralty").unwrap_or_else(|| "admiralty".into());
            if ask(&["--getblockall"]).is_some_and(|s| s.contains("enabled")) {
                r.warn("signals from other machines: the macOS firewall blocks all incoming connections", Some("System Settings > Network > Firewall > Options: turn off \"Block all incoming connections\""));
            } else if ask(&["--getappblocked", &admiralty]).is_some_and(|s| s.contains("blocked") && !s.contains("permitted")) {
                r.warn(&format!("signals from other machines: the macOS firewall blocks {admiralty}"), Some(&format!("sudo {fw} --unblockapp {admiralty}")));
            }
        }
    }
}

fn herdr_plugin_check(ctx: &Ctx, r: &mut Report) {
    let Some(bin) = nimitz_mux::resolve_herdr_bin(&ctx.vars) else { return };
    let version = env!("CARGO_PKG_VERSION");
    let state = match run_bounded(&bin, &["plugin", "list", "--json"], std::time::Duration::from_secs(10)) {
        // (stdout alone: a warning Herdr prints on stderr never reads as the list)
        Ok((0, out, _)) => out.find('{').and_then(|at| nimitz_core::evidence::first_json(&out.as_bytes()[at..])).and_then(|v| herdr_plugin_state(&v, version)),
        Ok(_) | Err(_) => None,
    };
    let Some(state) = state else {
        r.info(&format!("Herdr: `{bin} plugin list --json` gave no plugin list, so the {HERDR_PLUGIN_ID} plugin was not checked (Herdr 0.9 lists plugins)"), None);
        return;
    };
    let dir = herdr_plugin_dir();
    let get = herdr_plugin_get(dir.as_deref());
    let link_step = |r: &mut Report, why: &str| {
        if let Some(d) = &dir {
            r.fixes.steps.push(Step { id: None, cmd: vec![bin.clone(), "plugin".into(), "link".into(), d.to_string_lossy().into_owned()], cwd: None, why: why.into() });
        }
    };
    match state {
        HerdrPlugin::Ready { root } => r.ok(&format!("Herdr: plugin {HERDR_PLUGIN_ID} {version} is linked from {root}")),
        HerdrPlugin::NotLinked => {
            r.warn(&format!("Herdr: plugin {HERDR_PLUGIN_ID} is not linked, so the Admiralty key (admiralty.toggle) does nothing"), Some(&format!("{get}  # then bind a key: herdr-plugin/README.md#install")));
            link_step(r, "link the Herdr plugin of this build's repo");
        }
        HerdrPlugin::Gone { manifest } => {
            r.warn(&format!("Herdr: plugin {HERDR_PLUGIN_ID} is linked from {manifest}, which is gone, so the Admiralty key does nothing"), Some(&format!("herdr plugin unlink {HERDR_PLUGIN_ID} && {get}")));
            if dir.is_some() {
                r.fixes.steps.push(Step { id: None, cmd: vec![bin.clone(), "plugin".into(), "unlink".into(), HERDR_PLUGIN_ID.into()], cwd: None, why: format!("unlink the Herdr plugin whose manifest {manifest} is gone") });
            }
            link_step(r, "link the Herdr plugin of this build's repo");
        }
        HerdrPlugin::Disabled => r.warn(&format!("Herdr: plugin {HERDR_PLUGIN_ID} is linked but disabled, so the Admiralty key does nothing"), Some(&format!("herdr plugin enable {HERDR_PLUGIN_ID}"))),
        HerdrPlugin::Version { root, version: linked, github } => {
            let fix = match (&dir, github) {
                (_, true) => herdr_plugin_get(None),
                (Some(d), false) if Path::new(&root) != d.as_path() => format!("herdr plugin unlink {HERDR_PLUGIN_ID} && {get}"),
                _ => format!("bring {root}'s checkout and both binaries to one version: git pull there, then cargo install --path crates/nimitz and crates/admiralty (README: upgrade)"),
            };
            r.warn(&format!("Herdr: plugin {HERDR_PLUGIN_ID} linked from {root} is {linked}, this nimitz is {version}"), Some(&fix));
        }
    }
}

/// Running nimitz and Admiralty processes older than the binaries installed
/// now (issue #1): an Admiralty started before `cargo install` replaced it
/// keeps the old nimitz-core in memory, and an old core reads a newer
/// registry as corrupt, keeps it aside and rebuilds it in its old shape.
/// The installed binaries are this nimitz and the `admiralty` beside it.
fn stale_processes(r: &mut Report) {
    if !nimitz_core::os::SCANS_PROCESSES {
        // macOS and Windows would need a process walk nimitz has nowhere else
        r.info("older-process check: not done on this OS (quit every Admiralty and long-running nimitz started before an upgrade)", None);
        return;
    }
    let stale: Vec<String> = nimitz_core::os::stale_processes().iter().map(|s| format!("{} pid {} ({})", s.name, s.pid, s.why)).collect();
    if !stale.is_empty() {
        r.warn(
            &format!("{} process(es) run an older nimitz than the one installed: {}; an older nimitz reads a newer registry as corrupt, keeps it aside and rebuilds it in its old shape", stale.len(), stale.join("; ")),
            Some("quit them (q in Admiralty, or kill <pid>), then start them again"),
        );
    }
}

/// The registry files set aside as corrupt (issue #1). One that reads fine
/// was set aside by an older nimitz: `--fix` fills what the registry lacks
/// from it (`registry::restore_from_kept`) and archives it. One that does
/// not parse stays an error, with its own fix.
fn kept_registries(env: &nimitz_core::env::Env, r: &mut Report) {
    let plan = match nimitz_core::registry::restore_from_kept(env, true) {
        Ok(p) => p,
        Err(e) => {
            r.err(&format!("registry: the kept files could not be read: {e}"), None);
            return;
        }
    };
    for k in &plan.newer {
        r.warn(&format!("registry: {} was written by a newer nimitz and set aside by an older one; this nimitz never reads it", k.display()), Some("keep it; install that newer nimitz to read it"));
    }
    for k in &plan.left {
        r.err(&format!("registry: {} did not parse when it was set aside, and still does not; starts are blocked until it is removed", k.display()), Some(&format!("check the members with `nimitz status`, then rm {}*", k.display())));
    }
    if plan.archived.is_empty() {
        return;
    }
    let names: Vec<String> = plan.archived.iter().map(|k| k.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()).collect();
    // an older nimitz still running sets the restored file aside again: it goes first
    let stale = nimitz_core::os::stale_processes();
    if !stale.is_empty() {
        r.err(
            &format!(
                "registry: {} kept file(s) set aside by an older nimitz read fine ({}), but {} still runs: a restore now would be set aside again",
                names.len(),
                names.join(", "),
                stale.iter().map(nimitz_core::os::Stale::short).collect::<Vec<_>>().join(", ")
            ),
            Some("quit them, then nimitz doctor --fix"),
        );
        return;
    }
    let fields = if plan.filled.is_empty() { "nothing is missing from the registry".to_string() } else { format!("{} missing field(s) can be filled from them: {}", plan.filled.len(), plan.filled.join(", ")) };
    r.err(
        &format!("registry: {} kept file(s) set aside by an older nimitz read fine ({}); {fields}; starts are blocked until they are archived", names.len(), names.join(", ")),
        Some("nimitz doctor --fix"),
    );
    r.fixes.steps.push(Step {
        id: None,
        cmd: vec!["registry-restore".into()],
        cwd: None,
        why: format!("fill what the registry lacks from {} (never over a value it has), then archive them as .restored", names.join(", ")),
    });
}

/// The provider (#12): what this machine expects, what Claude Code's own
/// resolver gives for a launch here (no member's settings), what its members
/// were recorded on, and the `claude` binaries a `--claude-bin` could name
/// (listed, never written).
fn provider_lines(ctx: &Ctx, r: &mut Report) {
    use nimitz_core::provider;
    let env = &ctx.env;
    let (label, expected) = match provider::this_machine(env).and_then(|l| provider::expected(env).map(|e| (l, e))) {
        Ok(x) => x,
        Err(e) => {
            let i = provider::unreadable(None, &e);
            r.err(&format!("provider: {} ({})", i.message, i.code), i.fix.as_deref());
            return;
        }
    };
    // the launch's own --settings for the provider: the forced selector, as
    // a launch passes it
    let mut argv = vec![env.claude_bin.clone()];
    if let Some((k, v)) = provider::forced_selector(env) {
        argv.extend(["--settings".to_string(), serde_json::json!({"env": {k: v}}).to_string()]);
    }
    let here = provider::preflight(&argv, Some(&env.home.to_string_lossy()));
    let recorded: std::collections::BTreeMap<String, usize> = provider::records(env).iter().fold(Default::default(), |mut m, rec| {
        *m.entry(provider::name_of(&rec.provider)).or_default() += 1;
        m
    });
    let members = if recorded.is_empty() { "no member recorded yet".to_string() } else { recorded.iter().map(|(p, n)| format!("{n} on {p}")).collect::<Vec<_>>().join(", ") };
    let set = format!("nimitz machine set {label} --provider anthropic|bedrock|vertex");
    match (&expected, &here) {
        (Some(want), Ok(got)) if provider::api_of(want) == Some(got.as_str()) => r.ok(&format!("provider: machine {label} expects {want}; a launch here gives {want}; members: {members}")),
        (Some(want), Ok(got)) => r.err(&format!("provider: machine {label} expects {want}, but a launch here gives {} (cold launches are refused)", provider::name_of(got)), Some("fix the settings that select the provider, or nimitz machine set")),
        (None, Ok(got)) if got == "bedrock" || provider::recorded_on(env, "bedrock") => {
            r.err(&format!("provider: machine {label} names none, and it runs Bedrock (a launch here gives {}; members: {members}): cold launches are refused", provider::name_of(got)), Some(&format!("nimitz machine set {label} --provider bedrock")))
        }
        (None, Ok(got)) => r.info(&format!("provider: machine {label} names none (optional here); a launch here gives {}; members: {members}", provider::name_of(got)), Some(&set)),
        // as a launch would take it: refused where it is strict, else a warning
        (_, Err(e)) if provider::strict(env, expected.as_deref()) => {
            r.err(&format!("provider: machine {label} expects {}; Claude Code's own answer could not be read, so cold launches are refused: {e}", expected.as_deref().unwrap_or("none (it runs Bedrock members)")), Some("check `claude auth status --json`"))
        }
        (_, Err(e)) => r.warn(&format!("provider: machine {label} names none; Claude Code's own answer could not be read (launches go ahead, unchecked): {e}"), Some("check `claude auth status --json`")),
    }
    let cands = provider::claude_bin_candidates(env);
    if !cands.is_empty() {
        r.info(&format!("claude binaries here (for --claude-bin; nothing is written): {}", cands.join(", ")), Some(&format!("nimitz machine set {label} --claude-bin <one of them>")));
    }
}

fn doctor_report(ctx: &Ctx, fix: bool) -> i32 {
    let mut r = Report { errors: 0, fixes: Plan { summary: "doctor fixes".into(), ..Default::default() } };
    let env = &ctx.env;

    // Data root, label, trust.
    if env.home.is_dir() {
        r.ok(&format!("data root {}", env.home.display()));
    } else {
        r.err(&format!("no data root at {}", env.home.display()), Some("nimitz init"));
    }
    let reg = nimitz_core::registry::load(env);
    if reg.machine.is_empty() || !env.registry_path().is_file() {
        r.err("this machine has no label", Some("nimitz init --label <label>"));
    } else {
        r.ok(&format!("machine label {}", reg.machine));
    }
    stale_processes(&mut r);
    kept_registries(env, &mut r);
    if env.home.is_dir() {
        if trusted(ctx, &env.home) {
            r.ok(&format!("Claude Code trusts {}", env.home.display()));
        } else {
            // the real path: Claude Code resolves a linked data root, and (Windows) compares its case
            let real = nimitz_core::env::canon(&env.home);
            match nimitz_core::trust::too_broad(env, &env.home) {
                None => {
                    r.err(&format!("Claude Code does not trust {}", real.display()), Some("nimitz doctor --fix"));
                    r.fixes.steps.push(nimitz_core::trust::step(env, None, &env.home));
                }
                Some(why) => r.err(&format!("Claude Code does not trust {}; {why}", real.display()), None),
            }
        }
    }

    // The native binary and the supported range.
    let range = nimitz_core::compat::supported();
    let native_v = nimitz_core::compat::installed(env);
    let label = nimitz_core::provider::this_machine(env).unwrap_or("<label>".into());
    match &native_v {
        None => r.err(&format!("native claude {} does not answer --version", env.native_claude_bin), Some(&format!("nimitz machine set {label} --native-bin <real binary>, or set NIMITZ_NATIVE_CLAUDE_BIN"))),
        Some(v) => match nimitz_core::compat::position(&range, v) {
            0 => r.ok(&format!("native claude {} is {v} (supported {} - {})", resolved(&env.native_claude_bin), range.min, range.max)),
            1 => r.warn(
                &format!("Claude Code {v} is newer than nimitz is tested with (tested up to {}); launches go ahead", range.max),
                Some("nothing to do; report anything odd, and the tested range widens with the next nimitz"),
            ),
            _ => r.err(&format!("Claude Code {v} is older than the supported floor {}", range.min), Some("update Claude Code")),
        },
    }
    // A resume through a wrapper makes a copy: the native binary must be the real one.
    if is_wrapper(&env.native_claude_bin) {
        // the variable wins over the machine's setting: it is the one to change
        let fix = if env.native_claude_bin_set { "set NIMITZ_NATIVE_CLAUDE_BIN to the real binary".to_string() } else { format!("nimitz machine set {label} --native-bin <real binary>") };
        r.warn(&format!("native claude {} is a script or a wrapper: a resume through it may make a copy", resolved(&env.native_claude_bin)), Some(&fix));
    }
    // The launch binary (cold launches): NIMITZ_CLAUDE_BIN, this machine's claude_bin, or `claude` on PATH.
    let launch = resolved(&env.claude_bin);
    let mut launch_cmd = std::process::Command::new(&env.claude_bin);
    launch_cmd.arg("--version");
    nimitz_core::claude::scrub_child_env(&mut launch_cmd);
    let launch_v = launch_cmd
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| nimitz_core::compat::parse_version(&String::from_utf8_lossy(&o.stdout)));
    let from = match nimitz_core::provider::claude_bin_source(env, &ctx.vars) {
        "NIMITZ_CLAUDE_BIN" => "NIMITZ_CLAUDE_BIN",
        "machines.toml" => "this machine's claude_bin",
        _ => "first `claude` on PATH",
    };
    match &launch_v {
        None => r.err(&format!("launch claude {launch} ({from}) does not answer --version"), Some("set NIMITZ_CLAUDE_BIN")),
        Some(v) => {
            r.ok(&format!("launch claude {launch} ({from}) is {v}"));
            if is_shim(&env.claude_bin) || is_shim(&launch) {
                r.warn(&format!("launch claude {launch} is a version-manager shim; its version can change with the folder"), Some("set NIMITZ_CLAUDE_BIN to the real binary"));
            }
            if let Some(n) = &native_v {
                if !same_version(v, n) {
                    r.warn(&format!("launch claude is {v} but the native claude is {n}: launches and resumes run different builds"), Some(&format!("nimitz machine set {label} --claude-bin <one install>, or --native-bin; NIMITZ_CLAUDE_BIN / NIMITZ_NATIVE_CLAUDE_BIN win over them")));
                }
            }
        }
    }

    provider_lines(ctx, &mut r);

    // Herdr's agent resume on restart (finding 10): with it on, a restart
    // runs `claude --resume` in every agent pane, which holds a stopped or
    // parked member's conversation interactively; a restore then cannot wake
    // it until that process ends (`tab.resumed`). nimitz never edits that file.
    herdr_resume_check(ctx, &mut r);
    // Admiralty's Herdr plugin (#1): not linked, the overlay key does nothing
    herdr_plugin_check(ctx, &mut r);
    admiralty_web_check(ctx, &mut r);
    relay_check(ctx, &mut r);

    // Hooks: the plugin, or nimitz hook commands in the user settings.
    let settings = read_json(&settings_path(ctx)).unwrap_or(json!({}));
    let plugin_on = settings
        .get("enabledPlugins")
        .and_then(Value::as_object)
        .map(|m| m.iter().any(|(k, v)| k.starts_with("nimitz@") && v.as_bool() == Some(true)))
        .unwrap_or(false);
    let in_settings = settings.get("hooks").map(registered_hooks).unwrap_or_default();
    let missing = missing_hooks(&in_settings);
    if plugin_on {
        // The installed copy of the plugin must register every event the
        // binary needs; a plugin updated on disk is read again by /reload-plugins.
        match plugin_hooks_path(ctx) {
            Some(p) => match read_json(&p) {
                Some(v) => {
                    let hooks = v.get("hooks").unwrap_or(&Value::Null);
                    let lacks = missing_hooks(&registered_hooks(hooks));
                    let stringy = string_form_hooks(hooks);
                    if !stringy.is_empty() {
                        // a shell between Claude Code and the hook: the pid chain
                        // usually recovers it, but the plugin's form is command + args
                        r.warn(
                            &format!("hooks: the installed nimitz plugin ({}) gives {} as a command string; such a hook runs under sh -c, so its parent is a shell, not the session", p.display(), stringy.join(", ")),
                            Some(&format!("{}, then /reload-plugins in each live session", plugin_install_fix())),
                        );
                    }
                    if lacks.is_empty() {
                        r.ok(&format!("hooks: the nimitz plugin is enabled and {} registers every event nimitz needs", p.display()));
                    } else {
                        r.err(
                            &format!("hooks: the installed nimitz plugin ({}) does not register {}", p.display(), lacks.join(", ")),
                            Some(PLUGIN_UPDATE_FIX),
                        );
                    }
                    // sessions load Claude Code's cached copy, not the repo: one
                    // older than this binary lacks what it needs
                    let cached = p.parent().and_then(Path::parent).and_then(|d| read_json(&d.join(".claude-plugin/plugin.json"))).and_then(|v| v["version"].as_str().map(str::to_string));
                    if let Some(v) = cached.filter(|v| v != env!("CARGO_PKG_VERSION")) {
                        r.warn(&format!("plugin: the cached nimitz plugin is {v}, this nimitz is {} (sessions load the cached copy, {})", env!("CARGO_PKG_VERSION"), p.parent().and_then(Path::parent).map(|d| d.display().to_string()).unwrap_or_default()), Some(PLUGIN_UPDATE_FIX));
                    }
                }
                None => r.err(&format!("hooks: the nimitz plugin is enabled but {} is missing or not JSON", p.display()), Some(&plugin_install_fix())),
            },
            None => r.warn("hooks: the nimitz plugin is enabled; its installed copy is not listed in plugins/installed_plugins.json, so its hooks were not checked", Some(&plugin_install_fix())),
        }
    } else if missing.is_empty() {
        r.ok("hooks: nimitz hook commands are in the user settings");
    } else {
        r.err(
            &format!("hooks: the nimitz plugin is not enabled in {}", settings_path(ctx).display()),
            Some(&plugin_install_fix()),
        );
    }
    if nimitz_core::env::which("nimitz").is_none() {
        r.warn("`nimitz` is not on PATH; the plugin's hooks call it by name", Some("put the nimitz binary on PATH"));
    }

    // crossSessionInbound: ships and commodores must take each other's signals.
    match settings.get("crossSessionInbound").and_then(Value::as_str) {
        Some("accept") => r.ok("crossSessionInbound is accept"),
        other => {
            let msg = format!("crossSessionInbound is {}; signals between sessions are not delivered", other.unwrap_or("unset"));
            r.err(&msg, Some("nimitz doctor --fix"));
            let mut s = settings.clone();
            if !s.is_object() {
                s = json!({});
            }
            s["crossSessionInbound"] = json!("accept");
            r.fixes.steps.push(Step {
                id: None,
                cmd: vec!["write".into(), settings_path(ctx).to_string_lossy().into_owned(), serde_json::to_string_pretty(&s).unwrap_or_default()],
                cwd: None,
                why: "set crossSessionInbound to accept in the user settings".into(),
            });
        }
    }

    // Role briefs (CLAUDE.md of admirals and commodores): an older generated
    // one is replaced; a hand-edited one is left alone (the rules reach the
    // session at its start either way).
    let mut current = 0;
    for (id, p, state) in nimitz_core::rules::briefs(env) {
        use nimitz_core::rules::BriefState;
        let write = |r: &mut Report, why: &str| {
            r.fixes.steps.push(Step {
                id: Some(id.clone()),
                cmd: vec!["write".into(), p.to_string_lossy().into_owned(), nimitz_core::rules::brief(&id)],
                cwd: None,
                why: format!("{why} {}", p.display()),
            })
        };
        match state {
            BriefState::Current => current += 1,
            BriefState::Old => {
                r.err(&format!("{id}: {} was written by an older nimitz", p.display()), Some("nimitz doctor --fix"));
                write(&mut r, "write the current brief to");
            }
            BriefState::Missing => {
                r.err(&format!("{id}: no brief at {}", p.display()), Some("nimitz doctor --fix"));
                write(&mut r, "write the brief");
            }
            BriefState::Custom => r.warn(
                &format!("{id}: {} is edited by hand; nimitz leaves it alone (the role's rules still arrive at session start)", p.display()),
                Some(&format!("compare it with `nimitz rules {id}`")),
            ),
        }
    }
    if current > 0 {
        r.ok(&format!("{current} role brief(s) current (rules v{})", nimitz_core::rules::VERSION));
    }

    // Pinned formats: only the fields nimitz reads.
    let (mut seen, mut bad) = (0, vec![]);
    let sessions = env.claude_home.join("sessions");
    for e in std::fs::read_dir(&sessions).into_iter().flatten().flatten() {
        let p = e.path();
        if p.extension().map(|x| x != "json").unwrap_or(true) {
            continue;
        }
        seen += 1;
        lacks(&p, &SESSION_FIELDS, &mut bad);
    }
    for e in std::fs::read_dir(env.claude_home.join("jobs")).into_iter().flatten().flatten() {
        let p = e.path().join("state.json");
        if p.is_file() {
            seen += 1;
            lacks(&p, &JOB_FIELDS, &mut bad);
        }
    }
    // nimitz reads past bytes left behind a session file's object; Claude
    // Code does not, and then every resume on the machine is a copy (issue #6)
    for b in nimitz_core::evidence::unparseable_sessions(env) {
        if b.blocks {
            r.err(&format!("Claude Code cannot parse session file {}; while it stays broken, every resume on this machine starts a copy", b.describe()), Some(&b.fix()));
        } else {
            // Claude Code skips a file whose process is gone (or newer than it)
            r.info(&format!("a stale unreadable session file, harmless: {}", b.describe()), Some(&b.fix()));
        }
    }
    match nimitz_core::trust::format_check(env) {
        Ok(n) => r.ok(&format!("pinned formats: Claude Code's trust table reads as nimitz writes it ({n} trusted folder key(s))")),
        Err(e) => bad.push(format!("{e} (nimitz trust needs projects.<path>.hasTrustDialogAccepted)")),
    }
    if bad.is_empty() {
        r.ok(&format!("pinned formats: {seen} session/job file(s) carry every field nimitz reads"));
    } else {
        for b in bad.iter().take(5) {
            r.err(&format!("pinned formats: {b}"), None);
        }
    }

    formats_check(env, &mut r);

    if fix && !r.fixes.steps.is_empty() {
        let fixes = r.fixes.clone();
        match ctx.gate(&fixes) {
            out::Go::Exit(c) => return c.max(1),
            out::Go::Run => {
                for s in &fixes.steps {
                    if s.cmd[0] == "registry-restore" {
                        match nimitz_core::registry::restore_from_kept(&ctx.env, false) {
                            Ok(done) => {
                                out::ok(&format!("fixed: {} field(s) filled, {} kept file(s) archived", done.filled.len(), done.archived.len()));
                                r.errors -= 1;
                            }
                            Err(e) => out::error(&format!("fix failed: {e}")),
                        }
                        continue;
                    }
                    // `herdr plugin link|unlink` (a warning's fix: no error to take back)
                    if s.cmd.get(1).map(String::as_str) == Some("plugin") {
                        let args: Vec<&str> = s.cmd[1..].iter().map(String::as_str).collect();
                        match run_bounded(&s.cmd[0], &args, std::time::Duration::from_secs(30)) {
                            Ok((0, _, _)) => out::ok(&format!("fixed: {}", s.why)),
                            Ok((rc, stdout, stderr)) => out::error(&format!("fix failed: {} (exit {rc}): {}", s.cmd.join(" "), if stderr.trim().is_empty() { stdout.trim() } else { stderr.trim() })),
                            Err(e) => out::error(&format!("fix failed: {e}")),
                        }
                        continue;
                    }
                    if s.cmd[0] == "trust" {
                        match nimitz_core::trust::write(&ctx.env, Path::new(&s.cmd[1])) {
                            Ok(_) => {
                                out::ok(&format!("fixed: {}", s.why));
                                r.errors -= 1;
                            }
                            Err(e) => out::error(&format!("fix failed: {e}")),
                        }
                        continue;
                    }
                    let path = Path::new(&s.cmd[1]);
                    let tmp = path.with_extension("json.nimitz-tmp");
                    let done = path.parent().map(std::fs::create_dir_all).unwrap_or(Ok(())).and_then(|_| std::fs::write(&tmp, &s.cmd[2])).and_then(|_| std::fs::rename(&tmp, path));
                    match done {
                        Ok(()) => {
                            out::ok(&format!("fixed: {}", s.why));
                            r.errors -= 1;
                        }
                        Err(e) => out::error(&format!("fix failed: {e}")),
                    }
                }
            }
        }
    }
    if r.errors == 0 {
        out::ok("doctor: ready");
        0
    } else {
        out::error(&format!("doctor: {} problem(s)", r.errors));
        1
    }
}

/// Formats (docs/design/migrations.md): a step that failed (Error, with its
/// log line and the backup), a file a newer nimitz wrote (Error), the local
/// steps due (Info), the shared ones (Warn: each affects every machine), and
/// the machines of each fleet no nimitz with the guard was seen on (Warn).
fn formats_check(env: &nimitz_core::env::Env, r: &mut Report) {
    use nimitz_core::formats::{self, Scope};
    let mut quiet = true;
    for f in formats::failed(env) {
        let i = f.issue();
        r.err(&format!("formats: {}", i.message), i.fix.as_deref());
        quiet = false;
    }
    for t in formats::too_new(env) {
        let i = t.issue(None);
        r.err(&format!("formats: {}", i.message), i.fix.as_deref());
        quiet = false;
    }
    let due = formats::due(env, formats::ARTIFACTS, None);
    let local = formats::moved(&due.iter().filter(|d| d.scope == Scope::Local).cloned().collect::<Vec<_>>());
    if !local.is_empty() {
        let when = if formats::up_to_date(env) { "nimitz migrate --yes applies them" } else { "the next nimitz command applies them (or nimitz migrate --yes)" };
        r.info(&format!("formats: local step(s) due here: {}; {when}", local.join(", ")), None);
        quiet = false;
    }
    for d in due.iter().filter(|d| d.scope == Scope::Shared) {
        let every = d.min_nimitz.map(|m| format!("each one needs nimitz >= {m} first")).unwrap_or_else(|| "update each one first".into());
        r.warn(&format!("formats: {} due on {} ({}); it affects every machine: {every}", d.label(), d.file.display(), d.summary), Some("nimitz migrate --shared --yes"));
        quiet = false;
    }
    for f in nimitz_core::config::load_all(env).0 {
        for i in formats::machine_issues(&f) {
            r.warn(&format!("{}: {}", f.config.fleet, i.message), i.fix.as_deref());
            quiet = false;
        }
    }
    if quiet {
        r.ok(&format!("formats: every file here is at the format nimitz {} writes; every listed machine runs it", formats::NIMITZ));
    }
}

/// The fix for a cached plugin that is old or lacks a hook: sessions load
/// Claude Code's cached copy (`~/.claude/plugins/cache/claude-nimitz/nimitz/<version>/`),
/// never the repo, so the marketplace and the plugin are updated, then read again.
const PLUGIN_UPDATE_FIX: &str = "claude plugin marketplace update claude-nimitz && claude plugin update nimitz@claude-nimitz, then /reload-plugins in each live session";

/// The marketplace to add: this build's repo when it is still on disk, else GitHub.
pub fn plugin_install_fix() -> String {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let source = match nimitz_core::os::canonical(&repo) {
        Ok(r) if r.join(".claude-plugin/marketplace.json").is_file() => out::quote(&r.to_string_lossy()),
        _ => "avatarye/claude-nimitz".to_string(),
    };
    format!("claude plugin marketplace add {source} && claude plugin install nimitz@claude-nimitz")
}

/// Where a binary is: its path, and `-> <target>` when that is a symlink.
fn resolved(bin: &str) -> String {
    let Some(p) = (if bin.contains('/') { Some(PathBuf::from(bin)) } else { nimitz_core::env::which(bin).map(PathBuf::from) }) else {
        return bin.to_string();
    };
    match nimitz_core::os::canonical(&p) {
        Ok(real) if real != p => format!("{} -> {}", p.display(), real.display()),
        _ => p.to_string_lossy().into_owned(),
    }
}

/// A version-manager shim (mise, asdf, ...) rather than a real install.
fn is_shim(path: &str) -> bool {
    path.contains("/shims/") || path.contains("/mise/") || path.contains("/.asdf/")
}

/// Is this binary a script or a known wrapper? None of npm's launcher (a node
/// script, and the real Claude Code), a pnpm or Nix install, or a version
/// manager's shim adds flags. A `.cmd` or `.bat` still here is no npm shim
/// `which` followed to its `claude.exe`: a script, unless npm's own beside its package.
fn is_wrapper(bin: &str) -> bool {
    use std::io::Read;
    let Some(p) = (if bin.contains('/') || Path::new(bin).is_absolute() { Some(PathBuf::from(bin)) } else { nimitz_core::env::which(bin).map(PathBuf::from) }) else {
        return false;
    };
    let real = nimitz_core::os::canonical(&p).unwrap_or(p);
    let text = real.to_string_lossy().replace('\\', "/");
    if text.contains("/node_modules/@anthropic-ai/claude-code/") || text.contains("/.pnpm/") || text.contains("/nix/store/") || is_shim(&text) || is_shim(bin) {
        return false;
    }
    if real.extension().is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat")) {
        return !real.parent().is_some_and(|d| d.join("node_modules/@anthropic-ai/claude-code").is_dir());
    }
    if real.file_name().is_some_and(|n| n.to_string_lossy().contains("wrapper")) {
        return true;
    }
    let mut head = [0u8; 2];
    std::fs::File::open(&real).and_then(|mut f| f.read_exact(&mut head)).is_ok() && head == *b"#!"
}

/// `2.1.288.1000` (a wrapper's) and `2.1.288` name one build.
fn same_version(a: &str, b: &str) -> bool {
    a == b || a.starts_with(&format!("{b}.")) || b.starts_with(&format!("{a}."))
}

fn lacks(p: &Path, fields: &[&str], bad: &mut Vec<String>) {
    match read_json(p) {
        None => bad.push(format!("{} is not JSON", p.display())),
        Some(v) => {
            let miss: Vec<&str> = fields.iter().copied().filter(|f| v.get(*f).is_none()).collect();
            if !miss.is_empty() {
                bad.push(format!("{} lacks {}", p.display(), miss.join(", ")));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_shims_and_the_plugin_source() {
        assert!(same_version("2.1.288.1000", "2.1.288"));
        assert!(same_version("2.1.288", "2.1.288"));
        assert!(!same_version("2.1.289", "2.1.288"));
        assert!(!same_version("2.1.2881", "2.1.288"));
        assert!(is_shim("/Users/x/.local/share/mise/shims/claude"));
        assert!(is_shim("/Users/x/.asdf/shims/claude"));
        assert!(!is_shim("/opt/tools/bin/claude"));
        let td = tempfile::tempdir().unwrap();
        let file = |rel: &str, body: &[u8]| {
            let p = td.path().join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, body).unwrap();
            p.to_string_lossy().into_owned()
        };
        assert!(is_wrapper(&file("bin/claude", b"#!/bin/sh\nexec real \"$@\"\n")), "a script");
        assert!(is_wrapper(&file("bin/claude-wrapper", b"\x7fELF")), "a known wrapper");
        assert!(!is_wrapper(&file("real/claude", b"\x7fELF")), "a binary");
        assert!(!is_wrapper(&file("lib/node_modules/@anthropic-ai/claude-code/cli.js", b"#!/usr/bin/env node\n")), "npm's launcher");
        assert!(!is_wrapper(&file("store/.pnpm/claude/cli.js", b"#!/usr/bin/env node\n")), "a pnpm install");
        assert!(is_wrapper(&file("corp/claude.cmd", b"@echo off\r\n")), "a Windows wrapper");
        assert!(is_wrapper(&file("corp/claude.BAT", b"@echo off\r\n")), "in any case");
        let cmd = file("npm/claude.cmd", b"@echo off\r\n");
        file("npm/node_modules/@anthropic-ai/claude-code/cli.js", b"x");
        assert!(!is_wrapper(&cmd), "npm's own");
        assert!(!is_wrapper("/nowhere/claude"), "nothing there: the version line reports that");
        let fix = plugin_install_fix();
        assert!(fix.starts_with("claude plugin marketplace add ") && fix.ends_with("claude plugin install nimitz@claude-nimitz"), "{fix}");
        assert!(!fix.contains('<'), "no placeholder: {fix}");
    }

    /// The plugin in this repo registers every event the binary needs; a
    /// copy that lacks one (an older install) is named, matcher and all.
    #[test]
    fn the_repo_plugin_registers_every_needed_hook() {
        let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugin/hooks/hooks.json");
        let v = read_json(&p).expect("plugin/hooks/hooks.json");
        let reg = registered_hooks(&v["hooks"]);
        assert!(missing_hooks(&reg).is_empty(), "{:?}", missing_hooks(&reg));
        assert!(reg.contains(&("PreToolUse".to_string(), "SendMessage".to_string())), "{reg:?}");
        // drop UserPromptSubmit and the AskUserQuestion matcher: both named
        let mut old = v["hooks"].clone();
        old.as_object_mut().unwrap().remove("UserPromptSubmit");
        old["PreToolUse"].as_array_mut().unwrap().retain(|e| e["matcher"] != "AskUserQuestion");
        let lacks = missing_hooks(&registered_hooks(&old));
        assert_eq!(lacks, vec!["UserPromptSubmit".to_string(), "PreToolUse (matcher AskUserQuestion)".to_string(), "UserPromptSubmit:rules".to_string()]);
        // an entry with no matcher covers every tool; a command that is not nimitz counts for nothing
        let any = serde_json::json!({"PreToolUse": [{"hooks": [{"type": "command", "command": "nimitz", "args": ["hook", "PreToolUse"]}]}],
            "Stop": [{"hooks": [{"type": "command", "command": "other-tool", "args": ["hook", "Stop"]}]}]});
        let reg = registered_hooks(&any);
        assert_eq!(reg, vec![("PreToolUse".to_string(), String::new())]);
        let lacks = missing_hooks(&reg);
        assert!(lacks.contains(&"Stop".to_string()) && !lacks.iter().any(|l| l.starts_with("PreToolUse (")), "{lacks:?}");
        assert!(lacks.contains(&"PreToolUse:kb-guard (every tool)".to_string()), "{lacks:?}");
        // the guard's own entry (every tool) is no PreToolUse handler: the matchers are still missing
        let guard_only = serde_json::json!({"PreToolUse": [{"matcher": "*", "hooks": [{"type": "command", "command": "nimitz", "args": ["hook", "kb-guard"]}]}]});
        let lacks = missing_hooks(&registered_hooks(&guard_only));
        assert!(lacks.contains(&"PreToolUse (matcher SendMessage)".to_string()) && !lacks.iter().any(|l| l.contains("kb-guard")), "{lacks:?}");
        // the harness rules' entry is no SessionStart handler, and a plugin without it lacks it
        let rules_only = serde_json::json!({"SessionStart": [{"hooks": [{"type": "command", "command": "nimitz", "args": ["hook", "rules", "harness"]}]}]});
        let lacks = missing_hooks(&registered_hooks(&rules_only));
        assert!(lacks.contains(&"SessionStart".to_string()) && !lacks.contains(&"SessionStart:rules".to_string()), "{lacks:?}");
        let mut no_rules = v["hooks"].clone();
        no_rules["UserPromptSubmit"].as_array_mut().unwrap().retain(|e| e["hooks"][0]["args"][1] != "rules");
        assert_eq!(missing_hooks(&registered_hooks(&no_rules)), vec!["UserPromptSubmit:rules".to_string()]);
    }

    /// A hook given as one command string is named (the repo plugin has none).
    #[test]
    fn a_command_string_hook_is_named() {
        let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugin/hooks/hooks.json");
        let v = read_json(&p).expect("plugin/hooks/hooks.json");
        assert!(string_form_hooks(&v["hooks"]).is_empty());
        let mixed = serde_json::json!({
            "SessionStart": [{"hooks": [{"type": "command", "command": "/x/nimitz hook SessionStart", "timeout": 5}]}],
            "Stop": [{"hooks": [{"type": "command", "command": "nimitz", "args": ["hook", "Stop"]}]}],
            "PreToolUse": [{"matcher": "SendMessage", "hooks": [{"type": "command", "command": "nimitz hook PreToolUse"}]}],
            "Notification": [{"hooks": [{"type": "command", "command": "other-tool hook Notification"}]}]});
        assert_eq!(string_form_hooks(&mixed), vec!["PreToolUse".to_string(), "SessionStart".to_string()]);
        // such entries still count as registered: the fallback finds the session
        assert!(registered_hooks(&mixed).contains(&("SessionStart".to_string(), String::new())));
    }

    /// #1: Herdr 0.9's `plugin list --json`, in the shape a real 0.9.3
    /// prints (an empty registry, a local link, a link whose manifest is
    /// gone), read for Admiralty's plugin.
    #[test]
    fn the_herdr_plugin_list_reads_linked_gone_disabled_and_version() {
        let td = tempfile::tempdir().unwrap();
        let root = td.path().join("herdr-plugin");
        std::fs::create_dir_all(&root).unwrap();
        let manifest = root.join("herdr-plugin.toml");
        std::fs::write(&manifest, "id = \"admiralty\"\n").unwrap();
        let (m, r) = (manifest.to_string_lossy().into_owned(), root.to_string_lossy().into_owned());
        let row = |extra: Value| {
            let mut p = json!({"plugin_id": "admiralty", "name": "Admiralty", "version": "0.7.21", "min_herdr_version": "0.9.0", "manifest_path": m, "plugin_root": r, "enabled": true, "source": {"kind": "local"}});
            for (k, v) in extra.as_object().unwrap() {
                p[k] = v.clone();
            }
            json!({"id": "cli:plugin", "result": {"type": "plugin_list", "plugins": [{"plugin_id": "examples.other", "version": "1.0.0", "manifest_path": "/x", "plugin_root": "/x", "enabled": true}, p]}})
        };
        let empty = json!({"id": "cli:plugin", "result": {"plugins": [], "type": "plugin_list"}});
        assert_eq!(herdr_plugin_state(&empty, "0.7.21"), Some(HerdrPlugin::NotLinked));
        assert_eq!(herdr_plugin_state(&row(json!({})), "0.7.21"), Some(HerdrPlugin::Ready { root: r.clone() }));
        assert_eq!(herdr_plugin_state(&row(json!({})), "0.7.22"), Some(HerdrPlugin::Version { root: r.clone(), version: "0.7.21".into(), github: false }));
        assert_eq!(herdr_plugin_state(&row(json!({"source": {"kind": "github", "owner": "avatarye"}})), "0.7.22"), Some(HerdrPlugin::Version { root: r.clone(), version: "0.7.21".into(), github: true }));
        assert_eq!(herdr_plugin_state(&row(json!({"enabled": false})), "0.7.21"), Some(HerdrPlugin::Disabled));
        // gone: Herdr's warning, or the file not there
        let warned = row(json!({"warnings": ["manifest unavailable: No such file or directory (os error 2)"]}));
        assert_eq!(herdr_plugin_state(&warned, "0.7.21"), Some(HerdrPlugin::Gone { manifest: m.clone() }));
        let moved = row(json!({"manifest_path": "/home/u/old/herdr-plugin/herdr-plugin.toml"}));
        assert_eq!(herdr_plugin_state(&moved, "0.7.21"), Some(HerdrPlugin::Gone { manifest: "/home/u/old/herdr-plugin/herdr-plugin.toml".into() }));
        // not a plugin list: not judged
        assert_eq!(herdr_plugin_state(&json!({"error": {"code": "x", "message": "y"}}), "0.7.21"), None);
        assert_eq!(herdr_plugin_state(&json!({"id": "cli:agent", "result": {"type": "agent_list", "agents": []}}), "0.7.21"), None);
        // the fix: this build's repo when it is on disk, else GitHub at this version's tag
        assert_eq!(herdr_plugin_get(Some(Path::new("/home/u/claude-nimitz/herdr-plugin"))), "herdr plugin link /home/u/claude-nimitz/herdr-plugin");
        assert_eq!(herdr_plugin_get(None), format!("herdr plugin install avatarye/claude-nimitz/herdr-plugin --ref v{} --yes", env!("CARGO_PKG_VERSION")));
        assert!(herdr_plugin_dir().is_some_and(|d| d.join("herdr-plugin.toml").is_file()), "this build's repo is on disk");
    }
}
