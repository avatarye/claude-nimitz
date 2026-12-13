//! `admiralty` (TUI), `admiralty dump`, `admiralty sandbox ...`, and the hidden
//! helpers a sandbox needs (`__fake-claude`, `__fake-herdr`, `hook`).

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use admiralty::actions::Ctx;
use admiralty::app::App;
use admiralty::data::{load_fixture_file, Bundle, CoreSource, DataSource, FixtureSource};
use admiralty::{fixtures, frames, herdr_plugin, render, run, web};

const USAGE: &str = "usage:
  admiralty [--sandbox DIR | --demo | --demo-monitor | --fixture FILE] [--interval SECS] [--exit-after-jump]
  admiralty dump [--width N] [--sandbox DIR | --demo | --fixture FILE]   the list as plain text
       [--ansi]                     with its colours (24-bit ANSI)
       [--height N]                 the whole screen N rows tall, as the TUI draws it
       [--select ID [--detail]]     the cursor on a row (`MAIN/ARGOS/BOLT` or a row id `M:MAIN/ARGOS/BOLT`), its actions menu (`x`) open, the row's detail below it
  admiralty serve [--port N] [--token T | --new-token] [--interval SECS] [--open] [--sandbox DIR | --demo | --fixture FILE]
                                     the side-panel web GUI on 127.0.0.1; live, it keeps its port and token in
                                     NIMITZ_STATE/admiralty-serve.json, so its URL stays the same (first port 7690;
                                     --port 0 picks a free one; --token T or --new-token replaces the kept token).
                                     nimitz starts it when none runs (`nimitz machine set <label> --admiralty-web off`)
  admiralty sandbox create [--herdr]|env DIR                             a fake world (fake claude, optional fake herdr)
  admiralty herdr toggle|watch|rezoom OVERLAY TAB                         the Herdr plugin's action, overlay pane, and zoom restore

env: NIMITZ_HOME, NIMITZ_STATE, NIMITZ_CLAUDE_HOME, NIMITZ_MUX ... (contracts.md section 2),
     ADMIRALTY_ICONS=ascii (no Nerd Font), ADMIRALTY_STATE (where folds and filters are saved),
     ADMIRALTY_EXIT_AFTER_JUMP=1 (same as --exit-after-jump: quit once a pane jump lands),
     ADMIRALTY_INSET=rows,cols (left blank at the bottom and right: the Herdr overlay hides them),
     ADMIRALTY_MOUSE=0 (start without mouse capture: the terminal selects text; M turns it on),
     NIMITZ_NO_ANIM=1 or NO_COLOR (no status motion)";

enum Source {
    Core,
    Fixture(Bundle),
}

fn main() -> ExitCode {
    let mut args: Vec<String> = nimitz_core::os::args();
    let mut watch = None;
    // the Herdr plugin's commands (herdr-plugin/herdr-plugin.toml)
    if args.first().map(String::as_str) == Some("herdr") {
        let vars: HashMap<String, String> = nimitz_core::os::env_vars();
        match args.get(1).map(String::as_str) {
            Some("toggle") => return code(herdr_plugin::toggle(&vars)),
            Some("rezoom") if args.len() == 4 => return code(herdr_plugin::rezoom(&vars, &args[2], &args[3])),
            Some("watch") => {
                // the terminal the overlay's box, before the TUI reads its size
                let fill = herdr_plugin::fill_overlay(&vars);
                watch = Some(fill);
                let (env, extra) = herdr_plugin::watch_setup(&vars, fill);
                for (k, v) in env {
                    std::env::set_var(k, v);
                }
                std::env::remove_var("ADMIRALTY_WATCH_EXIT_AFTER_JUMP");
                args = extra; // the TUI, with the overlay's extra arguments
            }
            _ => return fail(&format!("usage: admiralty herdr toggle|watch|rezoom OVERLAY TAB\n{USAGE}")),
        }
    }
    match args.first().map(String::as_str) {
        Some("__fake-claude") if args.len() >= 2 => return code(nimitz_core::sandbox::fake_claude(&PathBuf::from(&args[1]), &args[2..])),
        Some("__fake-herdr") if args.len() >= 2 => return code(nimitz_mux::fake::fake_herdr(&PathBuf::from(&args[1]), &args[2..])),
        Some("hook") => return hook(args.get(1).cloned().unwrap_or_default()),
        Some("sandbox") => return sandbox_cmd(&args[1..]),
        Some("-h" | "--help") => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        _ => {}
    }
    let mut vars: HashMap<String, String> = nimitz_core::os::env_vars();
    let mut dump = false;
    let mut width = 160u16;
    let (mut ansi, mut height, mut select, mut detail): (bool, Option<u16>, Option<String>, bool) = (false, None, None, false);
    let mut interval = 2.0f64;
    let mut source = Source::Core;
    let (mut serve, mut port, mut token, mut open_browser, mut sandboxed): (bool, Option<u16>, Option<String>, bool, bool) = (false, None, None, false, false);
    let mut new_token = false;
    let mut demo = false;
    let mut exit_after_jump = ["ADMIRALTY_WATCH_EXIT_AFTER_JUMP", "ADMIRALTY_EXIT_AFTER_JUMP"].iter().any(|k| vars.get(*k).map(|v| v == "1").unwrap_or(false));
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "dump" => dump = true,
            "serve" if i == 0 => serve = true,
            "--open" => open_browser = true,
            "--new-token" => new_token = true,
            "--ansi" => ansi = true,
            "--detail" => detail = true,
            "--exit-after-jump" => exit_after_jump = true,
            "--demo" => (source, demo) = (Source::Fixture(fixtures::demo()), true),
            "--demo-monitor" => (source, demo) = (Source::Fixture(fixtures::demo_monitor_only()), true),
            "--interval" | "--width" | "--height" | "--select" | "--fixture" | "--sandbox" | "--port" | "--token" => {
                let flag = args[i].clone();
                i += 1;
                let Some(v) = args.get(i) else { return fail(&format!("{flag} needs a value")) };
                match flag.as_str() {
                    "--interval" => interval = v.parse().unwrap_or(2.0),
                    "--width" => width = v.parse().unwrap_or(160),
                    "--height" => height = v.parse().ok(),
                    "--select" => select = Some(v.clone()),
                    "--port" => match v.parse() {
                        Ok(p) => port = Some(p),
                        Err(_) => return fail(&format!("--port {v}: a port number (0 picks a free one)")),
                    },
                    "--token" if !nimitz_core::admiralty_web::token_valid(v) => return fail(&format!("--token {v:?}: 1 to 128 of A-Z a-z 0-9 - _ . ~ (it goes in the URL as it is)")),
                    "--token" => token = Some(v.clone()),
                    "--fixture" => match load_fixture_file(&PathBuf::from(v)) {
                        Ok(b) => (source, demo) = (Source::Fixture(b), false),
                        Err(e) => return fail(&e),
                    },
                    _ => {
                        let dir = PathBuf::from(v);
                        sandboxed = true;
                        if !dir.join("world.json").exists() {
                            return fail(&format!("{} is not a sandbox; create it with `admiralty sandbox create {}`", dir.display(), dir.display()));
                        }
                        // the children (fake claude, hooks) must see the sandbox too; a
                        // multiplexer chosen by the caller (a private or fake Herdr) stays,
                        // else the sandbox's own fake herdr, if it has one
                        for (k, val) in sandbox_env(&dir) {
                            if matches!(k.as_str(), "NIMITZ_MUX" | "NIMITZ_HERDR_BIN") && vars.contains_key(&k) {
                                continue;
                            }
                            std::env::set_var(&k, &val);
                            vars.insert(k, val);
                        }
                    }
                }
            }
            other => return fail(&format!("unknown argument {other}\n{USAGE}")),
        }
        i += 1;
    }
    if serve {
        if new_token && token.is_some() {
            return fail("--token and --new-token: one of them");
        }
        let token = if new_token { Some(TokenAsk::New) } else { token.map(TokenAsk::Given) };
        return serve_cmd(source, demo, sandboxed, &vars, port, token, interval, open_browser);
    }
    let ascii = ["ADMIRALTY_ICONS", "ADMIRALTY_WATCH_ICONS"].iter().any(|k| vars.get(*k).map(|v| v.eq_ignore_ascii_case("ascii")).unwrap_or(false));
    let (ctx, state_path, make, fixed_now): (Ctx, Option<PathBuf>, run::SourceMaker, Option<f64>) = match source {
        Source::Core => {
            let env = nimitz_core::env::Env::from_vars(&vars);
            let state = vars.get("ADMIRALTY_STATE").map(PathBuf::from).unwrap_or_else(|| env.state.join("admiralty-ui.json"));
            let v2 = vars.clone();
            // outside a Herdr pane, the Herdr server the user's commands recorded
            // (a running one when that one is down: `nimitz_mux::resolve`)
            let mux_vars = nimitz_mux::resolve(&env, &vars, true).vars;
            let ctx = Ctx { env, mux: nimitz_mux::detect(&mux_vars), live: true, exit_after_jump };
            (ctx, Some(state), Box::new(move || Box::new(CoreSource { first: true, ..CoreSource::detect(&v2) }) as Box<dyn DataSource>), None)
        }
        Source::Fixture(b) => {
            let ctx = Ctx { env: fixtures::demo_env(), mux: Box::new(nimitz_mux::none::NoMux), live: false, exit_after_jump };
            (ctx, None, Box::new(move || Box::new(FixtureSource { bundle: b }) as Box<dyn DataSource>), Some(fixtures::NOW))
        }
    };
    let mut app = App::new(ctx, state_path, ascii);
    // (live: actions follow the Herdr server the panes come from)
    if app.ctx.live {
        app.follow_herdr(vars.clone());
    }
    // rows,cols the terminal never shows (0,0 in Herdr's overlay since 0.7.9)
    if let Some((r, c)) = vars.get("ADMIRALTY_INSET").and_then(|v| v.split_once(',')) {
        app.inset = (r.trim().parse().unwrap_or(0), c.trim().parse().unwrap_or(0));
    }
    app.mouse = vars.get("ADMIRALTY_MOUSE").is_none_or(|v| v != "0");
    app.fixed_now = fixed_now;
    // the demo and a dump render the same clock every time
    if fixed_now.is_some() || dump {
        app.fixed_wall = Some(fixtures::WALL);
    }
    // the nimitz it runs, read off the UI thread (the live view only)
    if app.ctx.live && !dump {
        app.read_nimitz_version();
    } else if dump {
        // a dump renders the same every time: Admiralty's own release
        *app.nimitz_version.lock().unwrap() = Some(env!("CARGO_PKG_VERSION").to_string());
    }
    if dump {
        let mut src = make();
        app.apply(src.load());
        if let Some(id) = &select {
            let row = if id.contains(':') { id.clone() } else { format!("M:{id}") };
            if !app.goto_id(&row) {
                return fail(&format!("no row {row} to select"));
            }
        }
        // the whole screen: a height asked for, or the actions menu with the
        // row's detail with it
        if height.is_some() || detail {
            if detail {
                app.open_actions();
            }
            let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(width, height.unwrap_or(48))).expect("a test terminal");
            if let Err(e) = term.draw(|f| render::draw(&mut app, f)) {
                return fail(&e.to_string());
            }
            for l in render::screen_lines(term.backend().buffer(), ansi) {
                println!("{l}");
            }
            return ExitCode::SUCCESS;
        }
        for (l, _) in frames::frame_lines(&app.rows, width, usize::MAX, app.icons) {
            println!("{}", if ansi { render::ansi(&l) } else { render::plain(&l) });
        }
        return ExitCode::SUCCESS;
    }
    app.interval = Duration::from_secs_f64(interval.max(0.5));
    let every = app.interval;
    let ran = run::run(app, make, every);
    if let Some(fill) = watch {
        // a watch that quit on its own (q, a jump): one Herdr closed is gone
        if ran.is_ok() {
            herdr_plugin::settle_zoom(&vars, fill);
        }
        herdr_plugin::rezoom_later(&vars, fill);
    }
    match ran {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => fail(&e.to_string()),
    }
}

/// The token `serve` was asked for.
enum TokenAsk {
    Given(String),
    New,
}

/// `admiralty serve`: the web GUI until SIGINT or SIGTERM, then the discovery
/// file is removed. Live (the fleets, or a sandbox's), its port and token are
/// the kept ones (`admiralty_web::Record`), and its record says it runs; a
/// fixture's or the demo's take a new token each time, and keep nothing.
#[allow(clippy::too_many_arguments)]
fn serve_cmd(source: Source, demo: bool, sandboxed: bool, vars: &HashMap<String, String>, port: Option<u16>, token: Option<TokenAsk>, interval: f64, open_browser: bool) -> ExitCode {
    use nimitz_core::admiralty_web as kept;
    let user_env = nimitz_core::env::Env::from_vars(vars);
    let discovery = Some(web::discovery_path(&user_env));
    let keeps = matches!(source, Source::Core);
    if keeps {
        // 0.7.26 and older kept it in the home, which machines may share
        kept::clean_legacy(&user_env);
    }
    let record = if keeps { kept::read(&user_env).unwrap_or_default() } else { Default::default() };
    let (asked_port, token) = (port, match token {
        Some(TokenAsk::Given(t)) => Some(t),
        Some(TokenAsk::New) => None,
        None => record.token.clone().filter(|t| kept::token_valid(t)),
    });
    let port = port.or(record.port).unwrap_or(web::DEFAULT_PORT);
    let (env, live, mode, fixed_now, version, make): (_, _, _, _, _, web::SourceMaker) = match source {
        Source::Core => {
            let v2 = vars.clone();
            (user_env.clone(), true, if sandboxed { "sandbox" } else { "live" }, None, None, Box::new(move || Box::new(CoreSource { first: true, ..CoreSource::detect(&v2) }) as Box<dyn DataSource>))
        }
        Source::Fixture(b) => {
            let mode = if demo { "demo" } else { "fixture" };
            (fixtures::demo_env(), false, mode, Some(fixtures::NOW), Some(env!("CARGO_PKG_VERSION").to_string()), Box::new(move || Box::new(FixtureSource { bundle: b }) as Box<dyn DataSource>))
        }
    };
    let cfg = web::Config {
        port,
        token,
        interval: Duration::from_secs_f64(interval.max(0.5)),
        discovery,
        env,
        live,
        mode: mode.to_string(),
        fixed_now,
        // (resolved per action: `web::Config::mux_vars`)
        mux_vars: vars.clone(),
        nimitz_version: version,
        usage_file: live.then(|| admiralty::usage::usage_path(&user_env)),
        transcripts: live,
        ui_state: live.then(|| vars.get("ADMIRALTY_STATE").map(PathBuf::from).unwrap_or_else(|| user_env.state.join("admiralty-ui.json"))),
    };
    let server = match web::start(cfg, make) {
        Ok(s) => s,
        Err(e) => return fail(&e),
    };
    if keeps {
        if let Err(e) = kept::mark_running(&user_env, asked_port, server.port, &server.token) {
            eprintln!("[WARN] the port and token are not kept ({e}): the next start may get another URL");
        }
    }
    println!("[OK] Admiralty ({mode}) at {}", server.url);
    if live {
        println!("     actions run against this machine's fleets; the token guards them");
    } else {
        println!("     {mode} data: plans are shown, nothing runs");
    }
    // signals between machines: this machine's fleets only (a sandbox's
    // only when a test names the address)
    let relay = (keeps && (!sandboxed || vars.contains_key("NIMITZ_RELAY_BIND"))).then(|| admiralty::relay_server::start(&user_env, vars));
    match relay.as_ref().map(|r| (&r.listen, &r.why_not)) {
        Some((Some(at), _)) => println!("     signals from the fleet's other machines: POST /api/relay at {at}"),
        Some((None, Some(why))) => println!("     no relay for other machines' signals: {why}"),
        _ => {}
    }
    println!("     ctrl-c stops it");
    if open_browser {
        web::open_in_browser(&server.url);
    }
    web::wait_for_stop_signal();
    if let Some(r) = relay {
        r.shutdown();
    }
    server.shutdown();
    if keeps {
        kept::mark_stopped(&user_env);
    }
    println!("[OK] stopped");
    ExitCode::SUCCESS
}

fn hook(event: String) -> ExitCode {
    use std::io::Read;
    let mut stdin = String::new();
    let _ = std::io::stdin().read_to_string(&mut stdin);
    let vars: HashMap<String, String> = nimitz_core::os::env_vars();
    let env = nimitz_core::env::Env::from_vars(&vars);
    let out = nimitz_core::hook::handle(&env, &event, &stdin, &vars);
    if !out.is_empty() {
        println!("{out}");
    }
    ExitCode::SUCCESS // a hook never fails the session
}

fn sandbox_cmd(args: &[String]) -> ExitCode {
    let herdr = args.iter().any(|a| a == "--herdr");
    let args: Vec<&String> = args.iter().filter(|a| *a != "--herdr").collect();
    let (Some(sub), Some(dir)) = (args.first(), args.get(1)) else { return fail("usage: admiralty sandbox create [--herdr]|env DIR") };
    let dir = PathBuf::from(dir);
    match sub.as_str() {
        "create" => {
            let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("admiralty"));
            match nimitz_core::sandbox::create(&dir, &exe).and_then(|()| if herdr { add_fake_herdr(&dir, &exe) } else { Ok(()) }) {
                Ok(()) => {
                    let d = nimitz_core::os::canonical(&dir).unwrap_or(dir);
                    println!("[OK] sandbox at {}", d.display());
                    println!("     watch it: admiralty --sandbox {}", d.display());
                    ExitCode::SUCCESS
                }
                Err(e) => fail(&e),
            }
        }
        "env" => {
            for (k, v) in sandbox_env(&dir) {
                println!("export {k}={v}");
            }
            ExitCode::SUCCESS
        }
        _ => fail("usage: admiralty sandbox create|env DIR"),
    }
}

/// The sandbox's env, with its fake herdr when `sandbox create --herdr` made
/// one (the same rule as `nimitz sandbox env`).
fn sandbox_env(dir: &std::path::Path) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = nimitz_core::sandbox::env_for(dir).into_iter().collect();
    let herdr = nimitz_core::os::canonical(&dir).unwrap_or_else(|_| dir.to_path_buf()).join("bin").join(nimitz_core::os::exe_name("herdr"));
    if herdr.is_file() {
        v.retain(|(k, _)| k != "NIMITZ_MUX");
        v.push(("NIMITZ_MUX".into(), "herdr".into()));
        v.push(("NIMITZ_HERDR_BIN".into(), herdr.to_string_lossy().into_owned()));
        v.push(("HERDR_ENV".into(), "1".into()));
    }
    v.sort();
    v
}

/// `sandbox create --herdr`: a fake herdr in the sandbox, with a small world.
fn add_fake_herdr(dir: &std::path::Path, exe: &std::path::Path) -> Result<(), String> {
    let base = nimitz_core::os::canonical(&dir).map_err(|e| e.to_string())?;
    let hb = base.join("herdr");
    nimitz_mux::fake::write_world(&hb, None).map_err(|e| e.to_string())?;
    nimitz_core::os::write_shim(&base.join("bin").join("herdr"), exe, &["__fake-herdr".into(), hb.to_string_lossy().into_owned()]).map(|_| ()).map_err(|e| e.to_string())
}

fn code(rc: i32) -> ExitCode {
    ExitCode::from(rc.clamp(0, 255) as u8)
}

fn fail(msg: &str) -> ExitCode {
    eprintln!("[ERROR] {msg}");
    ExitCode::from(2)
}
