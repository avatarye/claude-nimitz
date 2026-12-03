//! What the web GUI shows about a session's model and context, and about the
//! account's usage limits. Read on the loader thread, never on a request.
//!
//! - Context: the tail (`TAIL_BYTES`) of each live session's transcript
//!   (`evidence::transcript` finds it): the last main-conversation assistant
//!   message's `message.model` and `usage`. Cached by file size and mtime.
//! - The window (200k or 1M) is not in the transcript: the status line saves
//!   Claude Code's `context_window` per session to `$NIMITZ_HOME/ctx/<sid>.json`;
//!   without it the window comes from the model generation (`window_of`).
//! - Crew: each crew member's own log (`evidence::subagent_log`), a side chain;
//!   the parent's window when it runs the parent's model.
//! - Usage limits: `$NIMITZ_HOME/usage.json`, written by the user's
//!   status-line command from Claude Code's `rate_limits` (nimitz cannot read
//!   those itself). See the admiralty README.

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::Serialize;
use serde_json::Value;

/// How much of a transcript's end is read.
pub const TAIL_BYTES: u64 = 256 * 1024;
/// The 200K window: Claude models before the 4.6 generation (Haiku 4.5,
/// Opus 4.5, Sonnet 4.5, Claude 3 and older) and models that are not Claude.
pub const WINDOW: u64 = 200_000;
/// The 1M window: every Claude model from the 4.6 generation on (Opus 4.6
/// to 5.5, Sonnet 4.6 to 5.5, Haiku 5.5, Fable, Mythos), any model with
/// `[1m]` in its id, and any session that used more than `WINDOW`.
pub const WINDOW_1M: u64 = 1_000_000;

/// A session's context window, from its model id and what it used. A
/// session's use drops below 200K after a compaction, so the window cannot
/// be read from use alone.
pub fn window_of(model: &str, used: u64) -> u64 {
    if model.contains("[1m]") || used > WINDOW {
        return WINDOW_1M;
    }
    let Some(rest) = model.strip_prefix("claude-") else { return WINDOW };
    let t: Vec<&str> = rest.split(['-', '@', '[']).collect();
    let num = |i: usize| t.get(i).filter(|x| x.len() <= 2).and_then(|x| x.parse::<u32>().ok());
    match t.first().copied() {
        // claude-3-5-sonnet and older ids put the version first
        Some(v) if v.chars().all(|c| c.is_ascii_digit()) => WINDOW,
        Some("opus" | "sonnet" | "haiku") => match (num(1), num(2)) {
            (Some(major), minor) if major < 4 || (major == 4 && minor.unwrap_or(0) < 6) => WINDOW,
            (Some(_), _) => WINDOW_1M,
            (None, _) => WINDOW,
        },
        // Fable, Mythos and later families: 1M
        Some(_) => WINDOW_1M,
        None => WINDOW,
    }
}
/// usage.json older than this is shown as stale.
pub const USAGE_STALE_S: f64 = 15.0 * 60.0;

/// A session's model and context, from its transcript's tail.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Ctx {
    pub model: String,
    /// input + cache creation + cache read tokens of the last assistant message
    pub used: u64,
    pub window: u64,
    pub pct: f64,
    /// output tokens summed over the assistant messages in the tail
    pub tokens_out: u64,
}

fn u(v: &Value, k: &str) -> u64 {
    v.get(k).and_then(Value::as_u64).unwrap_or(0)
}

/// The context of a transcript tail. `whole`: the text starts at the file's
/// start (else its first line is a part of one, and dropped). Sub-agent
/// lines (`isSidechain`) and synthetic messages (API errors) do not count.
pub fn parse_tail(text: &str, whole: bool) -> Option<Ctx> {
    parse_tail_as(text, whole, false)
}

/// `parse_tail`, for a crew member's log when `sidechain` (every entry of a
/// subagent's log is a side-chain one).
pub fn parse_tail_as(text: &str, whole: bool, sidechain: bool) -> Option<Ctx> {
    let body = if whole { text } else { text.split_once('\n').map(|x| x.1).unwrap_or("") };
    let mut last: Option<(String, u64)> = None;
    let mut out = 0u64;
    for l in body.lines().filter(|l| l.contains("\"assistant\"") && l.contains("\"usage\"")) {
        let Ok(v) = serde_json::from_str::<Value>(l) else { continue };
        if v.get("type").and_then(Value::as_str) != Some("assistant") || v.get("isSidechain").and_then(Value::as_bool).unwrap_or(false) != sidechain {
            continue;
        }
        let Some(m) = v.get("message") else { continue };
        let model = m.get("model").and_then(Value::as_str).unwrap_or("");
        let Some(us) = m.get("usage") else { continue };
        if model.is_empty() || model.starts_with('<') {
            continue;
        }
        out += u(us, "output_tokens");
        let used = u(us, "input_tokens") + u(us, "cache_creation_input_tokens") + u(us, "cache_read_input_tokens");
        if used > 0 {
            last = Some((model.to_string(), used));
        }
    }
    let (model, used) = last?;
    let window = window_of(&model, used);
    Some(Ctx { model, used, window, pct: pct_of(used, window), tokens_out: out })
}

fn pct_of(used: u64, window: u64) -> f64 {
    (((used as f64 / window as f64) * 1000.0).round() / 10.0).min(100.0)
}

/// What the status line saved for a session: `$NIMITZ_HOME/ctx/<sid>.json`.
#[derive(Clone, Debug, PartialEq)]
pub struct Reported {
    pub window: u64,
    pub pct: Option<f64>,
    pub captured_at: f64,
}

pub fn read_reported(home: &Path, sid: &str) -> Option<Reported> {
    let v: Value = serde_json::from_slice(&std::fs::read(home.join("ctx").join(format!("{sid}.json"))).ok()?).ok()?;
    let window = v.get("context_window_size").and_then(Value::as_u64).filter(|w| *w > 0)?;
    Some(Reported { window, pct: v.get("used_percentage").and_then(Value::as_f64), captured_at: v.get("captured_at").and_then(Value::as_f64).unwrap_or(0.0) })
}

/// The transcript's figures with the window Claude Code reported. Its own
/// percentage wins when it was taken after the transcript last changed
/// (it is what the user's status line shows); else used / its window.
pub fn apply_reported(mut c: Ctx, r: &Reported, transcript_mtime: f64) -> Ctx {
    c.window = r.window.max(1);
    c.pct = match r.pct {
        Some(p) if r.captured_at + 2.0 >= transcript_mtime => (p * 10.0).round() / 10.0,
        _ => pct_of(c.used, c.window),
    };
    c
}

fn mtime_of(p: &Path) -> f64 {
    std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

/// The key of a crew member's context in `CtxCache::load`'s map.
pub fn crew_key(sid: &str, agent_id: &str) -> String {
    format!("{sid}/{agent_id}")
}

/// The tail of a file, and whether it is the whole file.
pub fn read_tail(path: &Path, bytes: u64) -> Option<(String, bool)> {
    let mut f = std::fs::File::open(path).ok()?;
    let size = f.seek(SeekFrom::End(0)).ok()?;
    let start = size.saturating_sub(bytes);
    f.seek(SeekFrom::Start(start)).ok()?;
    let mut raw = vec![];
    f.read_to_end(&mut raw).ok()?;
    Some((String::from_utf8_lossy(&raw).into_owned(), start == 0))
}

/// Each live session's context, kept between loads: a transcript is read
/// again only when its size or mtime moved.
#[derive(Default)]
pub struct CtxCache {
    files: nimitz_core::evidence::FileCache,
    paths: HashMap<String, PathBuf>,
    read: HashMap<PathBuf, (u64, Option<SystemTime>, Option<Ctx>)>,
    /// how many tails were read (tests)
    pub reads: usize,
}

impl CtxCache {
    /// The context of a transcript file, from the cache when it has not changed.
    pub fn of_file(&mut self, path: &Path) -> Option<Ctx> {
        self.of_log(path, false)
    }

    /// `of_file` for a main transcript, or a crew member's log (`sidechain`).
    pub fn of_log(&mut self, path: &Path, sidechain: bool) -> Option<Ctx> {
        let meta = std::fs::metadata(path).ok()?;
        let (len, mtime) = (meta.len(), meta.modified().ok());
        if let Some((l, m, c)) = self.read.get(path) {
            if *l == len && *m == mtime {
                return c.clone();
            }
        }
        self.reads += 1;
        let ctx = read_tail(path, TAIL_BYTES).and_then(|(t, whole)| parse_tail_as(&t, whole, sidechain));
        self.read.insert(path.to_path_buf(), (len, mtime, ctx.clone()));
        ctx
    }

    /// Every live member session's context in the snapshot, by session id,
    /// and its crew's, by `crew_key`.
    pub fn load(&mut self, env: &nimitz_core::env::Env, snap: &nimitz_core::Snapshot) -> HashMap<String, Ctx> {
        let mut out = HashMap::new();
        let mut live = vec![];
        for f in &snap.fleets {
            for m in f.members() {
                if let Some(s) = m.session.as_ref().filter(|s| s.pid.is_some()) {
                    let crew: Vec<(String, Option<String>)> = m.crew.iter().map(|c| (c.agent_id.clone(), c.workflow.clone())).collect();
                    live.push((s.session_id.clone(), s.cwd.clone(), crew));
                }
            }
        }
        self.paths.retain(|key, _| live.iter().any(|(s, _, crew)| key == s || crew.iter().any(|(a, _)| *key == crew_key(s, a))));
        let mut keep: Vec<PathBuf> = vec![];
        for (sid, cwd, crew) in live {
            let path = match self.paths.get(&sid) {
                Some(p) if p.exists() => Some(p.clone()),
                _ => {
                    let cwd = Some(cwd.as_str()).filter(|c| !c.is_empty());
                    let p = nimitz_core::evidence::transcript(env, &mut self.files, cwd, &sid);
                    if let Some(p) = &p {
                        self.paths.insert(sid.clone(), p.clone());
                    }
                    p
                }
            };
            let reported = read_reported(&env.home, &sid);
            let mut main: Option<Ctx> = None;
            if let Some(path) = path {
                keep.push(path.clone());
                if let Some(c) = self.of_file(&path) {
                    let c = match &reported {
                        Some(r) => apply_reported(c, r, mtime_of(&path)),
                        None => c,
                    };
                    main = Some(c.clone());
                    out.insert(sid.clone(), c);
                }
            }
            for (agent, wf) in crew {
                let key = crew_key(&sid, &agent);
                let path = match self.paths.get(&key) {
                    Some(p) if p.exists() => Some(p.clone()),
                    _ => nimitz_core::evidence::subagent_log(env, &mut self.files, &sid, &agent, wf.as_deref()).inspect(|p| {
                        self.paths.insert(key.clone(), p.clone());
                    }),
                };
                let Some(path) = path else { continue };
                keep.push(path.clone());
                if let Some(mut c) = self.of_log(&path, true) {
                    // the parent's window when it runs the parent's model (a reported 1M one)
                    let parent_window = main.as_ref().filter(|m| m.model == c.model).map(|m| m.window).or_else(|| reported.as_ref().filter(|_| main.is_none()).map(|r| r.window));
                    if let Some(w) = parent_window.filter(|w| *w > c.window) {
                        c.window = w;
                        c.pct = pct_of(c.used, w);
                    }
                    out.insert(key, c);
                }
            }
        }
        self.read.retain(|p, _| keep.contains(p));
        out
    }
}

// ------------------------------------------------------------------ usage limits

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Limit {
    pub used_percentage: f64,
    /// unix seconds, when known
    pub resets_at: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Usage {
    /// ok, stale, absent, bad
    pub state: &'static str,
    pub captured_at: Option<f64>,
    pub five_hour: Option<Limit>,
    pub seven_day: Option<Limit>,
    /// why it is bad, or the file it would be read from
    pub note: String,
}

/// `$NIMITZ_HOME/usage.json`.
pub fn usage_path(env: &nimitz_core::env::Env) -> PathBuf {
    env.home.join("usage.json")
}

/// A reset time as unix seconds: a number, or an RFC 3339 / ISO 8601 string.
pub fn parse_time(v: &Value) -> Option<f64> {
    if let Some(n) = v.as_f64() {
        // milliseconds
        return Some(if n > 1e12 { n / 1000.0 } else { n });
    }
    iso_seconds(v.as_str()?)
}

/// `2026-11-29T22:05:00Z`, `...+01:00`, `...123Z`, or a date and time with a space.
fn iso_seconds(s: &str) -> Option<f64> {
    let s = s.trim();
    let num = |a: &str| a.parse::<i64>().ok();
    let (date, rest) = s.split_at(s.find(['T', ' '])?);
    let rest = &rest[1..];
    let mut d = date.split('-');
    let (y, mo, da) = (num(d.next()?)?, num(d.next()?)?, num(d.next()?)?);
    let (time, off) = match rest.find(['Z', '+', '-']) {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "Z"),
    };
    let mut t = time.split(':');
    let (h, mi) = (num(t.next()?)?, num(t.next()?)?);
    let sec: f64 = t.next().map(|x| x.parse().unwrap_or(0.0)).unwrap_or(0.0);
    let offset = match off {
        "Z" | "" => 0,
        o => {
            let sign = if o.starts_with('-') { -1 } else { 1 };
            let o = o[1..].replace(':', "");
            sign * (num(&o[..2.min(o.len())])? * 3600 + num(o.get(2..4).unwrap_or("0"))? * 60)
        }
    };
    // days from the civil date (Howard Hinnant's algorithm)
    let (y2, m2) = if mo <= 2 { (y - 1, mo + 9) } else { (y, mo - 3) };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * m2 + 2) / 5 + da - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    Some((days * 86400 + h * 3600 + mi * 60 - offset) as f64 + sec)
}

fn limit(v: Option<&Value>) -> Option<Limit> {
    let v = v?;
    let p = v.get("used_percentage").or_else(|| v.get("used_percent")).or_else(|| v.get("utilization")).and_then(Value::as_f64)?;
    Some(Limit { used_percentage: p.clamp(0.0, 100.0), resets_at: v.get("resets_at").and_then(parse_time) })
}

/// Read usage.json: absent (no file), bad (not readable as one), stale
/// (captured over `USAGE_STALE_S` ago), else ok.
pub fn read_usage(path: &Path, now: f64) -> Usage {
    let none = |state, note: String| Usage { state, captured_at: None, five_hour: None, seven_day: None, note };
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(_) => return none("absent", path.display().to_string()),
    };
    let v: Value = match serde_json::from_slice(&bytes) {
        Ok(v) => v,
        Err(e) => return none("bad", format!("{}: {e}", path.display())),
    };
    // the file itself, or Claude Code's status-line `rate_limits` saved whole
    let lim = v.get("rate_limits").unwrap_or(&v);
    let (five, seven) = (limit(lim.get("five_hour")), limit(lim.get("seven_day")));
    if five.is_none() && seven.is_none() {
        return none("bad", format!("{}: no five_hour or seven_day used_percentage", path.display()));
    }
    let captured = v.get("captured_at").and_then(parse_time).or_else(|| {
        let m = std::fs::metadata(path).ok()?.modified().ok()?;
        Some(m.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_secs_f64())
    });
    let stale = captured.is_none_or(|c| now - c > USAGE_STALE_S);
    Usage { state: if stale { "stale" } else { "ok" }, captured_at: captured, five_hour: five, seven_day: seven, note: path.display().to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    const JSONL: &str = r#"{"type":"user","message":{"role":"user","content":"hi"}}
{"type":"assistant","message":{"model":"claude-opus-5-5","usage":{"input_tokens":10,"cache_creation_input_tokens":1000,"cache_read_input_tokens":20000,"output_tokens":300}}}
{"type":"assistant","isSidechain":true,"message":{"model":"claude-haiku-4-5","usage":{"input_tokens":9,"cache_creation_input_tokens":0,"cache_read_input_tokens":900000,"output_tokens":5}}}
{"type":"assistant","message":{"model":"<synthetic>","usage":{"input_tokens":0,"output_tokens":0}}}
{"type":"assistant","message":{"model":"claude-opus-5-5","usage":{"input_tokens":2,"cache_creation_input_tokens":2000,"cache_read_input_tokens":48000,"output_tokens":200}}}
{"type":"user","message":{"role":"user","content":"thanks"}}
"#;

    #[test]
    fn the_last_main_assistant_message_gives_model_and_context() {
        let c = parse_tail(JSONL, true).unwrap();
        assert_eq!(c.model, "claude-opus-5-5");
        assert_eq!(c.used, 50_002);
        assert_eq!(c.window, WINDOW_1M);
        assert_eq!(c.pct, 5.0);
        assert_eq!(c.tokens_out, 500, "the sub-agent's and the synthetic message's are not counted");
    }

    #[test]
    fn a_1m_window_by_its_id_or_by_what_is_used() {
        let big = r#"{"type":"assistant","message":{"model":"claude-opus-5-5","usage":{"input_tokens":1,"cache_read_input_tokens":560000,"output_tokens":1}}}"#;
        let c = parse_tail(big, true).unwrap();
        assert_eq!((c.window, c.pct), (WINDOW_1M, 56.0));
        let tagged = r#"{"type":"assistant","message":{"model":"claude-sonnet-5[1m]","usage":{"input_tokens":100000,"output_tokens":1}}}"#;
        assert_eq!(parse_tail(tagged, true).unwrap().window, WINDOW_1M);
    }

    #[test]
    fn the_window_by_model_generation() {
        for m in ["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5", "claude-fable-5-2", "claude-mythos-5-2", "claude-opus-4-6", "claude-sonnet-4-6", "claude-opus-4-8", "claude-opus-5"] {
            assert_eq!(window_of(m, 1_000), WINDOW_1M, "{m}");
        }
        for m in ["claude-haiku-4-5", "claude-opus-4-5", "claude-sonnet-4-5", "claude-sonnet-4-20250514", "claude-opus-4-1-20250805", "claude-3-5-sonnet-20241022", "gpt-5"] {
            assert_eq!(window_of(m, 1_000), WINDOW, "{m}");
        }
        // after a compaction a 1M session uses little, and stays 1M
        assert_eq!(window_of("claude-opus-5-5", 190_000), WINDOW_1M);
        assert_eq!(window_of("claude-sonnet-4-5[1m]", 1_000), WINDOW_1M);
        assert_eq!(window_of("claude-haiku-4-5", 250_000), WINDOW_1M);
    }

    #[test]
    fn a_cut_first_line_and_no_assistant_message() {
        // past the file's start the first line is a part of one: dropped
        let cut = format!("{}\n{}", &JSONL.lines().nth(4).unwrap()[40..], JSONL.lines().nth(1).unwrap());
        assert_eq!(parse_tail(&cut, false).unwrap().used, 21_010);
        assert!(parse_tail(r#"{"type":"user","message":{"content":"x"}}"#, true).is_none());
        assert!(parse_tail("not json\n", true).is_none());
    }

    #[test]
    fn a_transcript_is_read_again_only_when_it_changed() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("s.jsonl");
        std::fs::write(&p, JSONL).unwrap();
        let mut c = CtxCache::default();
        assert_eq!(c.of_file(&p).unwrap().used, 50_002);
        assert_eq!(c.of_file(&p).unwrap().used, 50_002);
        assert_eq!(c.reads, 1);
        let more = r#"{"type":"assistant","message":{"model":"claude-opus-5-5","usage":{"input_tokens":70000,"output_tokens":1}}}"#;
        std::fs::write(&p, format!("{JSONL}{more}\n")).unwrap();
        assert_eq!(c.of_file(&p).unwrap().used, 70_000);
        assert_eq!(c.reads, 2);
        // a big file: only its tail
        let filler = format!("{{\"type\":\"user\",\"pad\":\"{}\"}}\n", "x".repeat(1000));
        std::fs::write(&p, format!("{}{JSONL}", filler.repeat(400))).unwrap();
        let (t, whole) = read_tail(&p, TAIL_BYTES).unwrap();
        assert!(!whole && t.len() as u64 == TAIL_BYTES);
        assert_eq!(c.of_file(&p).unwrap().used, 50_002);
    }

    #[test]
    fn a_crew_log_is_read_from_its_side_chain_entries() {
        let side = r#"{"type":"assistant","isSidechain":true,"message":{"model":"claude-sonnet-5-5","usage":{"input_tokens":2,"cache_read_input_tokens":49998,"output_tokens":7}}}"#;
        assert!(parse_tail(side, true).is_none());
        let c = parse_tail_as(side, true, true).unwrap();
        assert_eq!((c.used, c.window, c.pct, c.tokens_out), (50_000, WINDOW_1M, 5.0, 7));
    }

    #[test]
    fn the_status_lines_window_and_percentage_win() {
        let c = Ctx { model: "claude-opus-5-5".into(), used: 176_472, window: WINDOW, pct: 88.2, tokens_out: 1 };
        // taken after the transcript last changed: Claude Code's own figure
        let r = Reported { window: WINDOW_1M, pct: Some(18.0), captured_at: 100.0 };
        let a = apply_reported(c.clone(), &r, 99.0);
        assert_eq!((a.window, a.pct), (WINDOW_1M, 18.0));
        // older than the transcript: used over the reported window
        let b = apply_reported(c, &r, 200.0);
        assert_eq!((b.window, b.pct), (WINDOW_1M, 17.6));
    }

    #[test]
    fn reported_context_files() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("ctx")).unwrap();
        std::fs::write(d.path().join("ctx/s1.json"), r#"{"captured_at":5,"model":"claude-opus-5-5","context_window_size":1000000,"used_percentage":18}"#).unwrap();
        std::fs::write(d.path().join("ctx/s2.json"), r#"{"context_window_size":0}"#).unwrap();
        assert_eq!(read_reported(d.path(), "s1"), Some(Reported { window: WINDOW_1M, pct: Some(18.0), captured_at: 5.0 }));
        assert_eq!(read_reported(d.path(), "s2"), None);
        assert_eq!(read_reported(d.path(), "none"), None);
    }

    #[test]
    fn iso_and_unix_reset_times() {
        assert_eq!(parse_time(&Value::from(1_790_000_000)), Some(1_790_000_000.0));
        assert_eq!(parse_time(&Value::from(1_790_000_000_000u64)), Some(1_790_000_000.0));
        assert_eq!(parse_time(&Value::from("1970-01-02T00:00:00Z")), Some(86400.0));
        assert_eq!(parse_time(&Value::from("2026-11-29T22:05:00Z")), Some(1_795_989_900.0));
        assert_eq!(parse_time(&Value::from("2026-11-29T23:05:00+01:00")), Some(1_795_989_900.0));
        assert_eq!(parse_time(&Value::from("2026-11-29T22:05:00.500Z")), Some(1_795_989_900.5));
        assert_eq!(parse_time(&Value::from("soon")), None);
    }

    #[test]
    fn usage_json_present_stale_absent_and_bad() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("usage.json");
        let now = 1_796_000_000.0;
        assert_eq!(read_usage(&p, now).state, "absent");
        std::fs::write(&p, format!(r#"{{"captured_at":{},"five_hour":{{"used_percentage":64,"resets_at":{}}},"seven_day":{{"used_percentage":38.5,"resets_at":"2026-12-03T09:00:00Z"}}}}"#, now - 60.0, now + 3600.0)).unwrap();
        let u = read_usage(&p, now);
        assert_eq!(u.state, "ok");
        assert_eq!(u.five_hour, Some(Limit { used_percentage: 64.0, resets_at: Some(now + 3600.0) }));
        assert_eq!(u.seven_day.as_ref().unwrap().used_percentage, 38.5);
        assert!(u.seven_day.unwrap().resets_at.is_some());
        // captured 16 minutes ago
        assert_eq!(read_usage(&p, now + 16.0 * 60.0).state, "stale");
        // Claude Code's rate_limits saved whole works too
        std::fs::write(&p, format!(r#"{{"captured_at":{now},"rate_limits":{{"five_hour":{{"used_percentage":12}}}}}}"#)).unwrap();
        assert_eq!(read_usage(&p, now).five_hour.unwrap().used_percentage, 12.0);
        // the status line's shape: {captured_at, rate_limits verbatim}, resets_at ISO or null, a window missing
        std::fs::write(&p, format!(r#"{{"captured_at":{now},"rate_limits":{{"five_hour":{{"used_percentage":64,"resets_at":"2026-11-29T23:45:00Z"}},"seven_day":{{"used_percentage":38,"resets_at":null}}}}}}"#)).unwrap();
        let u = read_usage(&p, now);
        assert_eq!(u.state, "ok");
        assert_eq!(u.five_hour, Some(Limit { used_percentage: 64.0, resets_at: Some(1_795_995_900.0) }));
        assert_eq!(u.seven_day, Some(Limit { used_percentage: 38.0, resets_at: None }));
        std::fs::write(&p, format!(r#"{{"captured_at":{now},"rate_limits":{{"seven_day":{{"used_percentage":5,"resets_at":null}}}}}}"#)).unwrap();
        assert_eq!(read_usage(&p, now).five_hour, None, "a missing window is absent");
        // a window that is null
        std::fs::write(&p, format!(r#"{{"captured_at":{now},"five_hour":{{"used_percentage":23.5,"resets_at":1796006720}},"seven_day":null}}"#)).unwrap();
        let u = read_usage(&p, now);
        assert_eq!((u.state, u.seven_day, u.five_hour.map(|l| l.used_percentage)), ("ok", None, Some(23.5)));
        std::fs::write(&p, "{").unwrap();
        assert_eq!(read_usage(&p, now).state, "bad");
        std::fs::write(&p, "{}").unwrap();
        assert_eq!(read_usage(&p, now).state, "bad");
    }
}
