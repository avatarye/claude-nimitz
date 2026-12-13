//! TUI tests on fixtures: frames, alignment, several fleets, widths, splits,
//! keys, modals, forms, monitor-only mode, issue visibility, pane dots.

mod common;

use admiralty::actions::{self, Act, Target};
use admiralty::app::{Effect, Modal};
use admiralty::fixtures;
use admiralty::forms::Form;
use admiralty::theme::mono;
use admiralty::view::Kind;
use common::*;
use nimitz_core::{Id, Status};
use ratatui::crossterm::event::KeyCode;

// ------------------------------------------------------------------ frames

/// A squadron's rows show its shape: the ships sit two columns in from their
/// commodore, under its icon, and their crew with them; the columns right of
/// NAME stay put and a long name is cut, not pushed, at 80 and at 120. `h`
/// on a ship still goes to the squadron, `h` on its crew to the ship.
#[test]
fn ships_sit_in_from_their_commodore() {
    for (w, h) in [(80u16, 40u16), (120, 40)] {
        let mut t = demo();
        tab(&mut t.app, "MAIN");
        let ls = lines(&draw(&mut t.app, w, h));
        let name_x = |l: &str, word: &str| l.chars().collect::<Vec<_>>().windows(word.len()).position(|c| c.iter().collect::<String>() == word);
        let row = |word: &str| ls.iter().find(|l| name_x(l, word).is_some()).unwrap_or_else(|| panic!("{word} at {w}: {ls:#?}")).clone();
        let (lead, ship, idle) = (row("COMMODORE"), row("BOOM"), row("INGEST"));
        assert_eq!(name_x(&ship, "BOOM").unwrap(), name_x(&lead, "COMMODORE").unwrap() + 2, "at {w}:\n{lead}\n{ship}");
        assert_eq!(name_x(&idle, "INGEST"), name_x(&ship, "BOOM"), "at {w}");
        for l in [&lead, &ship] {
            assert_eq!(l.chars().count(), w as usize, "{l}");
        }
        assert!(name_x(&ship, "idle").is_some() && name_x(&lead, "busy").is_some());
        assert_eq!(name_x(&ship, "idle"), name_x(&lead, "busy"), "STATUS starts where it did, at {w}");
    }
    let mut t = demo();
    tab(&mut t.app, "MAIN");
    goto(&mut t.app, "M:MAIN/ARGOS/BOOM");
    let r = t.app.current().unwrap();
    assert_eq!(r.prefix, "  ");
    goto(&mut t.app, "M:MAIN/ARGOS/BOLT");
    keys(&mut t.app, "j");
    assert!(t.app.current().unwrap().prefix.starts_with("  ") && t.app.current().unwrap().prefix.contains('\u{2500}'), "crew keep the indent");
    keys(&mut t.app, "h");
    assert_eq!(t.app.current().unwrap().node.id, "M:MAIN/ARGOS/BOLT", "h on a crew row goes to its ship");
    keys(&mut t.app, "hh");
    assert_eq!(t.app.current().unwrap().node.kind, Kind::SquadronBand, "h folds the ship, then h goes to its squadron, past the commodore");
}

/// Every section is a filled bar over a box: the fleet's (its admiral and
/// crew, a thick box), each squadron's and the stowaways' (rounded). A bar
/// is titled by its path, filled with the worst state in its section, the
/// text dark; the tab still carries the fleet's own state and counts. The
/// box sides stay neutral.
#[test]
fn every_section_is_a_bar_over_a_box_the_fleets_too() {
    let mut t = demo();
    for fleet in ["MAIN", "FORGE", "LAB"] {
        tab(&mut t.app, fleet);
        let ls = lines(&draw(&mut t.app, 200, 60));
        assert!(!ls.iter().any(|l| l.starts_with('\u{2554}') || l.starts_with('\u{2551}') || l.starts_with('\u{255a}')), "no double frame on {fleet}");
        assert!(is_bar(&ls[2]) && ls[2].contains(&format!(" {fleet} ")), "{fleet}: the list starts with the fleet's bar:\n{}", ls.join("\n"));
        assert!(!ls.iter().any(|l| is_bar(l) && (l.contains(" - admiral") || l.contains(" - commodore"))), "titles are paths alone");
    }
    tab(&mut t.app, "MAIN");
    let buf = draw(&mut t.app, 200, 60);
    let ls = lines(&buf);
    assert!(ls[0].contains("MAIN") && ls[0].contains("needs you"), "the tab carries the state: {}", ls[0]);
    let y = 2;
    let x = ls[y].find("MAIN").unwrap() as u16;
    // the admiral's section: the admiral idle, its crew busy
    assert_eq!((buf[(x, y as u16)].bg, buf[(x, y as u16)].fg), (mono::BUSY, mono::INK), "the fleet bar: the worst in its section (a busy crew)");
    assert!(buf[(x, y as u16)].modifier.contains(ratatui::style::Modifier::BOLD));
    let adm = ls.iter().position(|l| l.starts_with('\u{2503}') && l.contains("ADMIRAL   ")).unwrap();
    assert_eq!(adm, y + 1, "the admiral right under the fleet's bar, in a thick box");
    assert_eq!(buf[(0, adm as u16)].fg, mono::LINE, "the sides stay neutral");
    assert!(ls[adm + 2].starts_with('\u{2517}') && ls[adm + 2].ends_with('\u{251b}'), "the thick box closes after its crew: {}", ls[adm + 2]);
    // the fleet row is that bar: fleet actions keep a row to stand on
    goto(&mut t.app, "F:MAIN");
    assert_eq!(t.app.current().unwrap().node.kind, Kind::FleetBand);
    // squadron bars: titled by path, filled in the status colour, dark text, a rounded box
    let kits = ls.iter().position(|l| l.contains(" MAIN/KITS ") && is_sq_bar(l)).unwrap();
    let x = ls[kits].find("KITS").unwrap() as u16;
    assert_eq!((buf[(x, kits as u16)].bg, buf[(x, kits as u16)].fg), (mono::NEEDS, mono::INK), "KITS needs you");
    assert_eq!(buf[(0, (kits + 1) as u16)].fg, mono::LINE, "the sides stay neutral");
    assert!(ls[kits + 1].starts_with('\u{2502}'), "a rounded box: {}", ls[kits + 1]);
    let icons = t.app.icons;
    let glyph = format!("{} needs you", icons.s_needs);
    assert!(ls[kits].contains(&glyph) && ls[kits].trim_end().ends_with(&format!("{} 2", icons.ship)), "{}", ls[kits]);
    let at = ls[kits].find(&glyph).unwrap();
    let x = ls[kits][..at].chars().count() as u16;
    assert_eq!((buf[(x, kits as u16)].bg, buf[(x, kits as u16)].fg), (mono::NEEDS, mono::INK), "the glyph at {x}: {}", ls[kits]);
    let argos = ls.iter().position(|l| l.contains("ARGOS") && is_sq_bar(l)).unwrap();
    let b = t.app.bundle.clone().unwrap();
    let argos_sq = b.snap.fleets.iter().flat_map(|f| f.squadrons.iter()).find(|q| q.id.0 == "MAIN/ARGOS").unwrap();
    let members: Vec<&nimitz_core::Member> = std::iter::once(&argos_sq.commodore).chain(argos_sq.ships.iter()).collect();
    let want = match admiralty::view::squadron_status_color(&members) {
        c if c == mono::LINE => mono::MUTED,
        c => c,
    };
    assert_eq!(buf[(2, argos as u16)].bg, want);
    assert!(ls[argos - 1].trim().is_empty() && ls[kits - 1].trim().is_empty(), "blank lines between the boxes");
    let s = ls.iter().position(|l| is_bar(l) && l.contains(" STOWAWAYS ")).unwrap();
    assert_eq!(buf[(2, s as u16)].bg, mono::WARN, "the stowaways: yellow while one is live");
    // the cursor on a bar keeps its fill and dark text (the contrast holds)
    for id in ["SQ:MAIN/KITS", "F:MAIN"] {
        goto(&mut t.app, id);
        let buf = draw(&mut t.app, 200, 60);
        let ls = lines(&buf);
        let name = if id == "F:MAIN" { " MAIN " } else { "KITS" };
        let y = ls.iter().position(|l| l.contains(name) && is_bar(l)).unwrap();
        let x = (ls[y].find(name).unwrap() + 1) as u16;
        let c = &buf[(x, y as u16)];
        assert_eq!(c.fg, mono::INK, "{id} selected: same text");
        assert!(c.modifier.contains(ratatui::style::Modifier::UNDERLINED), "{id} selected: underlined");
        assert_eq!(buf[(0, y as u16)].bg, mono::ACCENT, "{id} selected: the bar's end in the cursor colour");
    }
}

/// The column of `needle`'s first character in `l` (every glyph is one cell).
fn char_col(l: &str, needle: &str) -> Option<usize> {
    l.find(needle).map(|at| l[..at].chars().count())
}

/// A bar's state starts in the member rows' STATUS column, glyph over glyph,
/// on the fleet's bar, a squadron's and the stowaways', at every width it
/// shows (the same `frames::status_x` the rows go by).
#[test]
fn a_bars_state_sits_in_the_rows_status_column() {
    let mut t = demo();
    tab(&mut t.app, "MAIN");
    let icons = t.app.icons;
    for w in [200u16, 160, 120, 100, 80, 70, 60] {
        let ls = lines(&draw(&mut t.app, w, 90));
        let row = |name: &str| ls.iter().find(|l| (l.starts_with('\u{2502}') || l.starts_with('\u{2503}')) && l.contains(name)).unwrap_or_else(|| panic!("{name} at {w}:\n{}", ls.join("\n")));
        // the rows' STATUS column, read off the screen
        let x = char_col(row("ADMIRAL "), &format!("{} idle", icons.s_idle)).unwrap();
        assert_eq!(char_col(row("COMMODO"), &format!("{} busy", icons.s_busy)), Some(x), "{w}: the rows agree");
        assert_eq!(x, admiralty::frames::status_x(w as usize, admiralty::frames::spacing_for(w as usize)), "{w}");
        let bars: Vec<&String> = ls.iter().filter(|l| is_bar(l)).collect();
        assert_eq!(bars.len(), 4, "{w}: MAIN, ARGOS, KITS, the stowaways");
        let bar = |title: &str| bars[["MAIN", "ARGOS", "KITS", "stowaways"].iter().position(|t| *t == title).unwrap()].as_str();
        assert_eq!(char_col(bar("MAIN"), &format!("{} idle", icons.s_idle)), Some(x), "{w}: the fleet's bar\n{}", bar("MAIN"));
        assert_eq!(char_col(bar("ARGOS"), &format!("{} busy", icons.s_busy)), Some(x), "{w}: ARGOS\n{}", bar("ARGOS"));
        assert_eq!(char_col(bar("KITS"), &format!("{} needs you", icons.s_needs)), Some(x), "{w}: KITS\n{}", bar("KITS"));
        if w >= 80 {
            assert_eq!(char_col(bar("stowaways"), "no labels"), Some(x), "{w}: the stowaways\n{}", bar("stowaways"));
        }
    }
}

/// On the right every bar ends in one count with its icon, no words: the
/// fleet's squadrons, a squadron's ships, the stowaways; the icons in one
/// column down the list. No status counts.
#[test]
fn every_bar_ends_in_one_count_with_its_icon() {
    let mut t = demo();
    tab(&mut t.app, "MAIN");
    let icons = t.app.icons;
    for w in [200u16, 120, 80] {
        let ls = lines(&draw(&mut t.app, w, 60));
        let bars: Vec<&String> = ls.iter().filter(|l| is_bar(l)).collect();
        assert_eq!(bars.len(), 4, "MAIN, ARGOS, KITS, the stowaways:\n{}", ls.join("\n"));
        for (b, want) in bars.iter().zip([format!("{} 2", icons.squadron), format!("{} 3", icons.ship), format!("{} 2", icons.ship), format!("{} 2", icons.stowaway)]) {
            let cs: Vec<char> = b.chars().collect();
            assert_eq!(cs.len(), w as usize);
            let end: String = cs[w as usize - 2 - want.chars().count()..w as usize - 2].iter().collect();
            assert_eq!(end, want, "{w}: {b}");
            assert!(!b.contains(" ships") && !b.contains(" crew") && !b.contains(&format!("{} 0", icons.s_busy)), "{w}: no words, no status counts: {b}");
        }
    }
}

/// The fleet bar's KB, each state: in step (age of the last commit, pages),
/// edits not committed, a conflict, commits not pushed, none. It is on the
/// fleet's bar only, on the right, before its count.
#[test]
fn the_kb_label_for_each_state() {
    use admiralty::view::kb_badge;
    use nimitz_core::kb::Facts;
    let icons = &admiralty::theme::NERD;
    let now = 1_000_000.0;
    let ok = Facts { committed_at: Some(now - 180.0), pages: 142, branch: Some("main".into()), upstream: Some("origin/main".into()), ..Facts::default() };
    let label = |l: Option<&admiralty::data::KbLook>| kb_badge(l, now, icons).map(|b| b.text(9));
    assert_eq!(label(Some(&Ok(ok.clone()))).unwrap(), "KB \u{2713} 3m \u{b7} 142 pages");
    assert_eq!(label(Some(&Ok(Facts { edits: 3, ..ok.clone() }))).unwrap(), format!("KB {} 3 edits", icons.kb_edits));
    assert_eq!(label(Some(&Ok(Facts { edits: 1, ..ok.clone() }))).unwrap(), format!("KB {} 1 edit", icons.kb_edits));
    assert_eq!(label(Some(&Ok(Facts { op: Some("rebase".into()), edits: 2, ..ok.clone() }))).unwrap(), "KB \u{2717} conflict", "a conflict outranks edits");
    assert_eq!(label(Some(&Ok(Facts { ahead: 2, ..ok.clone() }))).unwrap(), "KB \u{2191}2");
    assert_eq!(label(Some(&Ok(Facts { ahead: 2, edits: 1, ..ok.clone() }))).unwrap(), format!("KB {} 1 edit", icons.kb_edits), "edits outrank commits not pushed");
    assert_eq!(label(Some(&Ok(Facts { behind: 3, ..ok.clone() }))).unwrap(), "KB \u{2193}3", "behind is never in step");
    assert_eq!(label(Some(&Ok(Facts { ahead: 2, behind: 3, ..ok.clone() }))).unwrap(), "KB \u{2191}2 \u{2193}3");
    assert_eq!(label(Some(&Ok(Facts { upstream: None, ..ok.clone() }))).unwrap(), format!("KB {} no upstream", icons.kb_edits));
    assert_eq!(label(Some(&Ok(Facts { branch: None, upstream: None, ..ok.clone() }))).unwrap(), format!("KB {} detached", icons.kb_edits));
    use nimitz_core::kb::Miss;
    assert_eq!(label(Some(&Err(Miss::Absent("no kb".into())))).unwrap(), "KB \u{2013}");
    assert_eq!(label(Some(&Err(Miss::Broken("bad origin".into())))).unwrap(), "KB \u{2717} broken", "a broken clone is not a missing one");
    assert_eq!(label(None), None, "not looked at yet: nothing, never a guess");
    // the details go first, the last one first
    let b = kb_badge(Some(&Ok(ok)), now, icons).unwrap();
    assert_eq!((b.text(1), b.text(0)), ("KB \u{2713} 3m".to_string(), "KB \u{2713}".to_string()));
    // the demo: a healthy KB, one with edits, and none, each on its fleet's
    // bar, right of its state, before its count
    let mut t = demo();
    let icons = t.app.icons;
    for (fleet, want, state) in [("MAIN", format!("KB {} 3m \u{b7} 142 pages", icons.kb_ok), "idle"), ("FORGE", format!("KB {} 3 edits", icons.kb_edits), "busy"), ("LAB", format!("KB {}", icons.kb_none), "elsewhere")] {
        tab(&mut t.app, fleet);
        let ls = lines(&draw(&mut t.app, 200, 50));
        let at = char_col(&ls[2], &want).unwrap_or_else(|| panic!("{fleet}: {}", ls[2]));
        assert!(at > char_col(&ls[2], state).unwrap(), "{fleet}: right of the state: {}", ls[2]);
        assert!(ls[2].contains(&format!("{want}   {}", icons.squadron)), "{fleet}: before its count: {}", ls[2]);
        assert!(!ls.iter().filter(|l| is_bar(l) && !l.contains(&format!(" {fleet} "))).any(|l| l.contains("KB ")), "{fleet}: the fleet's bar only");
    }
}

/// A bar never drops a part that would still fit: at every width from 24
/// to 200, each part it leaves out (the state, the count, the KB, a KB
/// detail) would overflow it. Every bar is exactly the width, one line, and
/// the state it shows sits in the rows' STATUS column.
#[test]
fn a_bar_drops_a_part_only_when_it_would_overflow() {
    use admiralty::frames::{bar_cols, bar_fit, bar_fits, spacing_for, status_x, BarFit};
    let mut t = demo();
    for fleet in ["MAIN", "FORGE"] {
        tab(&mut t.app, fleet);
        for w in (24u16..=200).rev() {
            let ls = lines(&draw(&mut t.app, w, 60));
            for l in ls.iter().filter(|l| is_bar(l)) {
                assert_eq!(l.chars().count(), w as usize, "{w}: {l}");
            }
            let (sp, cols) = (spacing_for(w as usize), bar_cols(&t.app.rows));
            for r in t.app.rows.iter().filter(|r| r.node.head.is_some()) {
                let h = r.node.head.as_ref().unwrap();
                let fit = bar_fit(r, w as usize, sp, cols, t.app.icons);
                assert!(fit == BarFit::default() || bar_fits(r, w as usize, sp, cols, t.app.icons, fit), "{w} {}", r.node.id);
                let mut more: Vec<BarFit> = vec![];
                if h.state.is_some() && !fit.state {
                    more.push(BarFit { state: true, ..fit });
                }
                if !fit.block {
                    more.push(BarFit { block: true, ..fit });
                }
                if let Some(kb) = &h.kb {
                    if !fit.kb {
                        more.push(BarFit { kb: true, ..fit });
                    } else if fit.kb_parts < kb.parts.len() {
                        more.push(BarFit { kb_parts: fit.kb_parts + 1, ..fit });
                    }
                }
                for m in more {
                    assert!(!bar_fits(r, w as usize, sp, cols, t.app.icons, m), "{fleet} {w}: {} left out {m:?} though it fits", r.node.id);
                }
                if let (true, Some(state)) = (fit.state, &h.state) {
                    if let Some(l) = ls.iter().find(|l| is_bar(l) && l.contains(state.as_str())) {
                        assert_eq!(char_col(l, state), Some(status_x(w as usize, sp)), "{w}: {l}");
                    }
                }
            }
        }
    }
    // at 120 columns everything; at 80 the state, the KB's age and the count
    tab(&mut t.app, "MAIN");
    let (sp, cols) = (spacing_for(120), bar_cols(&t.app.rows));
    let r = t.app.rows.iter().find(|r| r.node.id == "F:MAIN").unwrap();
    let fit = bar_fit(r, 120, sp, cols, t.app.icons);
    assert!(fit.state && fit.block && fit.kb && fit.kb_parts == 2, "{fit:?}");
    let ls = lines(&draw(&mut t.app, 80, 24));
    let main = ls.iter().find(|l| is_bar(l) && l.contains(" MAIN ")).unwrap();
    assert!(main.contains("idle") && main.contains("KB ") && main.trim_end().ends_with(&format!("{} 2", t.app.icons.squadron)), "{main}");
}

/// Dark text on every fill passes WCAG AA (4.5:1); the neutral fill is the
/// muted step, so it still reads as a bar.
#[test]
fn the_bar_text_passes_contrast_on_every_fill() {
    let rgb = |c: ratatui::style::Color| match c {
        ratatui::style::Color::Rgb(r, g, b) => [r, g, b],
        _ => panic!("{c:?}"),
    };
    let lum = |c| {
        let f = |v: u8| {
            let v = v as f64 / 255.0;
            if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        let [r, g, b] = rgb(c);
        0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b)
    };
    for fill in [mono::NEEDS, mono::ERROR, mono::WARN, mono::BUSY, mono::MUTED] {
        let (a, b) = (lum(fill), lum(mono::INK));
        let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
        assert!(ratio >= 4.5, "{fill:?}: {ratio:.2}");
    }
    assert!(lum(mono::MUTED) > lum(mono::BG) * 3.0, "the neutral bar stands out from the background");
}

/// The order of a squadron's colour: needs you > error > warning > busy >
/// neutral; parked, stopped and not started are neutral.
#[test]
fn a_squadrons_colour_is_its_worst_member_in_the_theme_order() {
    use nimitz_core::{Issue, Severity};
    let b = fixtures::demo();
    let base = b.snap.fleets[0].squadrons[0].commodore.clone();
    let with = |status: Status, sev: Option<Severity>| {
        let mut m = base.clone();
        m.status = status;
        m.issues = sev.map(|s| vec![Issue { code: "x".into(), severity: s, message: "m".into(), fix: None, id: None }]).unwrap_or_default();
        m
    };
    let c = |ms: &[nimitz_core::Member]| admiralty::view::squadron_status_color(&ms.iter().collect::<Vec<_>>());
    assert_eq!(c(&[with(Status::Idle, None), with(Status::Parked, None), with(Status::Stopped, None), with(Status::NotStarted, None)]), mono::LINE);
    assert_eq!(c(&[with(Status::Idle, Some(Severity::Info)), with(Status::Busy, None)]), mono::BUSY);
    assert_eq!(c(&[with(Status::Busy, None), with(Status::Idle, Some(Severity::Warn))]), mono::WARN);
    assert_eq!(c(&[with(Status::Busy, Some(Severity::Warn)), with(Status::Stopped, Some(Severity::Error))]), mono::ERROR);
    assert_eq!(c(&[with(Status::Stopped, Some(Severity::Error)), with(Status::NeedsYou, None)]), mono::NEEDS);
}

/// Spacing goes first: below 71 columns no padding and single gaps; the
/// blank lines between boxes stay at any width while the list fits the
/// height, and go (all of them, the one before the stowaways too) when it does not.
#[test]
fn spacing_collapses_before_content() {
    use admiralty::frames::{spacing_for, ROOMY, TIGHT};
    assert_eq!(spacing_for(200), ROOMY);
    assert_eq!(spacing_for(80), ROOMY);
    assert_eq!(spacing_for(71), ROOMY);
    assert_eq!((spacing_for(70).pad, spacing_for(70).gap), (TIGHT.pad, TIGHT.gap));
    for w in [56, 55, 50, 30] {
        assert_eq!((spacing_for(w).pad, spacing_for(w).gap), (TIGHT.pad, TIGHT.gap), "{w}: no spacing where columns are cut");
    }
    let mut t = demo();
    let between = |ls: &[String], top: &str| -> bool {
        let y = ls.iter().position(|l| l.contains(top)).unwrap();
        ls[y - 1].trim().is_empty()
    };
    for w in [200u16, 90] {
        let ls = lines(&draw(&mut t.app, w, 80));
        for top in ["ARGOS", "KITS", "STOWAWAYS"] {
            assert!(between(&ls, top), "{w}: a blank line above {top}");
        }
    }
    let ls = lines(&draw(&mut t.app, 80, 24));
    for top in ["ARGOS", "KITS"] {
        assert!(!between(&ls, top), "80x24: no blank above {top}:\n{}", ls.join("\n"));
    }
    assert!(ls.iter().skip(2).take(20).all(|l| !l.trim().is_empty()), "80x24: no blank line at all:\n{}", ls.join("\n"));
}

/// The admiral's box is square, as every box: the fleet's bar as wide as
/// the window, its sides and bottom corner in the last column.
#[test]
fn the_admiral_box_corners_line_up() {
    let mut t = demo();
    for w in [200u16, 80] {
        let ls = lines(&draw(&mut t.app, w, 60));
        let top = ls.iter().find(|l| is_bar(l)).unwrap();
        let side = ls.iter().find(|l| l.starts_with('\u{2503}')).unwrap();
        let bottom = ls.iter().find(|l| l.starts_with('\u{2517}')).unwrap();
        let end = |l: &str, c: char| l.chars().position(|x| x == c).unwrap();
        assert!(top.contains(" MAIN ") && top.chars().count() == w as usize, "{w}: {top}");
        assert_eq!(side.chars().collect::<Vec<_>>().iter().rposition(|x| *x == '\u{2503}').unwrap(), w as usize - 1);
        assert_eq!(end(bottom, '\u{251b}'), w as usize - 1);
    }
}

/// A collapsed squadron or stowaway box is one open line (`╶ … ╴`); the
/// state filter's note sits outside every box.
#[test]
fn collapsed_boxes_and_the_state_filter_note_sit_outside() {
    let mut t = demo();
    goto(&mut t.app, "STOW");
    let id = t.app.current().unwrap().node.id.clone();
    press(&mut t.app, KeyCode::Char('z'));
    let ls = lines(&draw(&mut t.app, 200, 60));
    let s = ls.iter().position(|l| l.contains("STOWAWAYS")).unwrap();
    assert!(!ls.get(s + 1).is_some_and(|l| l.starts_with('\u{2502}')), "{id}: folded, a bar alone: {}", ls[s]);
    // hide busy squadrons: the note says so, below the last box, not in it
    t.app.fleet_states[admiralty::view::FleetState::Busy.index()] = false;
    t.app.rebuild();
    let ls = lines(&draw(&mut t.app, 200, 60));
    let n = ls.iter().position(|l| l.contains("hidden by the state filter")).unwrap_or_else(|| panic!("the note:\n{}", ls.join("\n")));
    {

        assert!(!ls[n].starts_with('\u{2502}') && !ls[n].starts_with('\u{2503}'), "{}", ls[n]);
        let above = ls[..n].iter().rev().find(|l| !l.trim().is_empty()).unwrap();
        assert!(above.starts_with('\u{2570}') || above.starts_with('\u{2517}'), "the box above closes before the note:\n{}", ls.join("\n"));
    }
}

/// The shown fleet's tab carries its state word (in its hue) and its
/// counts (`icon n`, slashes between); under 100 columns only needs-you and
/// errors stay. Squadron bars' counts end in one column.
#[test]
fn the_tab_carries_the_fleets_state_and_counts() {
    let mut t = demo();
    tab(&mut t.app, "FORGE");
    let buf = draw(&mut t.app, 200, 60);
    let ls = lines(&buf);
    let x = ls[0].find("broken").expect(&ls[0]) as u16;
    assert_eq!(buf[(x, 0)].fg, mono::ERROR, "the state word carries the hue (bold, 3.66:1 on dark cyan)");
    assert!(ls[0].contains("^9 / ^4 / *2 / -1 / x2 / o3 / ?1"), "{}", ls[0]);
    tab(&mut t.app, "MAIN");
    let ls = lines(&draw(&mut t.app, 200, 60));
    assert!(ls[0].contains("needs you") && ls[0].contains("!2 / *3 / -2 / x1"), "needs-you first: {}", ls[0]);
    let end = |l: &str| l.trim_end().chars().count();
    let argos = ls.iter().find(|l| l.contains("ARGOS") && is_sq_bar(l)).unwrap();
    let kits = ls.iter().find(|l| l.contains("KITS") && is_sq_bar(l)).unwrap();
    assert_eq!(end(argos), end(kits), "{argos}\n{kits}");
    let ls = lines(&draw(&mut t.app, 90, 40));
    assert!(ls[0].contains("!2") && !ls[0].contains("*4"), "narrow: {}", ls[0]);
    tab(&mut t.app, "FORGE");
    let ls = lines(&draw(&mut t.app, 90, 40));
    assert!(ls[0].contains("^9") && !ls[0].contains("^4"), "narrow: errors only: {}", ls[0]);
}

#[test]
fn columns_line_up_across_fleet_squadron_and_stowaway_frames() {
    let mut t = demo();
    let ls = lines(&draw(&mut t.app, 200, 60));
    // no column-name row: the row under the fleet tabs is blank
    assert!(ls[1].trim().is_empty() && !ls.iter().any(|l| l.contains("STATUS")), "{}", ls[1]);
    let admiral = col_of(&ls, "ADMIRAL   ", "- idle");
    let ship = col_of(&ls, "BOOM", "- idle");
    tab(&mut t.app, "FORGE");
    let forge = lines(&draw(&mut t.app, 200, 60));
    let stow = col_of(&forge, "scratch-run", "* live");
    let cast = forge.iter().find(|l| l.contains("CAST") && l.contains("- idle")).unwrap();
    let forge_ship = cast[..cast.find("- idle").unwrap()].chars().count();
    assert_eq!(admiral, ship);
    assert_eq!(ship, stow);
    assert_eq!(ship, forge_ship);
    // no KIND column; the kind icon sits right before the name, and no
    // issue mark before it (ASCII: ship `S`, issue `^`)
    assert!(!ls.iter().any(|l| l.contains("KIND")), "{}", ls.join("\n"));
    let boom = ls.iter().find(|l| l.contains("BOOM") && l.contains("- idle")).unwrap();
    assert!(boom.contains("S [MAIN.ARGOS]-BOOM") || boom.contains("S BOOM"), "{boom}");
    assert!(!boom.contains("ship "), "{boom}");
    for l in &ls {
        if let Some(x) = l.find("S [") {
            assert!(!l[..x].contains('^'), "no issue mark before the name: {l}");
        }
    }
}

/// The shown fleet's tab is one strip: its name on cyan, then its state and
/// counts on dark cyan, every cell up to where the next tab starts, in text
/// that reads there; the other tabs keep the plain background.
#[test]
fn the_shown_tab_counts_are_a_dark_cyan_strip_up_to_the_next_tab() {
    use admiralty::theme::contrast;
    for nerd in [false, true] {
        let mut t = demo();
        if nerd {
            t.app.icons = &admiralty::theme::NERD;
            t.app.rebuild();
        }
        for (fleet, next) in [("MAIN", " 2 FORGE"), ("FORGE", " 3 LAB")] {
            tab(&mut t.app, fleet);
            for w in [120u16, 200] {
                let buf = draw(&mut t.app, w, 40);
                let cells: Vec<_> = (0..w).map(|x| buf[(x, 0)].clone()).collect();
                let line: String = cells.iter().map(|c| c.symbol().to_string()).collect();
                let name_end = cells.iter().rposition(|c| c.bg == mono::ACCENT).expect(&line) + 1;
                let next_at = cells.iter().map(|c| c.symbol().to_string()).collect::<Vec<_>>().windows(next.chars().count()).position(|win| win.concat() == next).expect(&line);
                assert!(next_at > name_end + 2, "{fleet} {w}: counts sit between: {line:?}");
                for (x, c) in cells.iter().enumerate().take(next_at).skip(name_end) {
                    assert_eq!(c.bg, mono::ACCENT_DIM, "{fleet} {w} nerd={nerd}: cell {x} {:?} in {line:?}", c.symbol());
                    let need = admiralty::theme::min_contrast(c.modifier.contains(ratatui::style::Modifier::BOLD));
                    assert!(contrast(c.fg, mono::ACCENT_DIM).unwrap() >= need, "{fleet} {w}: cell {x} {:?} fg {:?}", c.symbol(), c.fg);
                }
                assert!(cells[next_at..].iter().all(|c| c.bg != mono::ACCENT_DIM && c.bg != mono::ACCENT), "{fleet} {w}: the next tabs stay plain: {line:?}");
            }
        }
    }
}

/// A band's counts: a Nerd Font icon a terminal may draw two cells wide
/// has a blank cell after it, so it never covers its number, at any width
/// (the squadron bars, the fleet band, the tabs).
#[test]
fn band_count_icons_never_touch_their_numbers() {
    use admiralty::backend::risky;
    let mut t = demo();
    t.app.icons = &admiralty::theme::NERD;
    t.app.rebuild();
    let mut seen = 0;
    for fleet in ["MAIN", "FORGE"] {
        tab(&mut t.app, fleet);
        for w in [60u16, 90, 91, 120, 200] {
            let buf = draw(&mut t.app, w, 60);
            for y in 0..buf.area.height {
                let row: Vec<String> = (0..w).map(|x| buf[(x, y)].symbol().to_string()).collect();
                for x in 0..row.len().saturating_sub(1) {
                    if risky(&row[x]) && row[x + 1].chars().all(|c| c.is_ascii_digit()) && !row[x + 1].is_empty() {
                        panic!("{fleet} {w} cols, line {y}: {:?} touches {:?}\n{}", row[x], row[x + 1], row.concat());
                    }
                    if risky(&row[x]) && row[x + 1] == " " && row.get(x + 2).is_some_and(|c| c.chars().all(|c| c.is_ascii_digit()) && !c.is_empty()) {
                        seen += 1;
                    }
                }
            }
        }
    }
    assert!(seen > 0, "some count was drawn with Nerd Font icons");
}

#[test]
fn column_widths_grow_to_their_maxima_and_keep_detail_on_narrow_screens() {
    use admiralty::frames::{col_widths, COL_MAX, COL_MIN};
    let narrow = col_widths(96);
    assert!(narrow[3] >= 20, "DETAIL keeps room at 100 columns: {narrow:?}");
    let wide = col_widths(400);
    assert_eq!(wide[..3], COL_MAX[..3]);
    assert_eq!(wide[3], 400 - 3 - COL_MAX[..3].iter().sum::<u16>(), "DETAIL takes all the rest");
    let tiny = col_widths(10);
    assert_eq!(tiny, COL_MIN);
}

/// NAME, STATUS and AGE stop at their maxima; DETAIL takes the rest of the
/// row at 80, 120 and 200 columns (and a fullscreen terminal).
#[test]
fn name_status_and_age_are_capped_and_detail_fills_the_row() {
    let t = demo();
    for (w, name) in [(80u16, 20usize), (120, 29), (200, 29)] {
        let ls: Vec<String> = admiralty::frames::frame_lines(&t.app.rows, w, usize::MAX, t.app.icons)
            .into_iter()
            .map(|(l, _)| l.spans.iter().map(|s| s.content.to_string()).collect())
            .collect();
        let row = ls.iter().find(|l| l.contains("COMMODORE") && l.contains("Reviewing BOLT")).unwrap_or_else(|| panic!("{w}: the commodore row:\n{}", ls.join("\n")));
        let cells: Vec<char> = row.chars().collect();
        assert_eq!(cells.len(), w as usize, "{w}: a row is the width: {row}");
        // `│ ` then NAME, two spaces, STATUS (14), two spaces, AGE (5), two spaces
        let status_x = 2 + name + 2;
        let detail_x = status_x + 14 + 2 + 5 + 2;
        let at = |x: usize| cells[x..].iter().collect::<String>();
        assert!(at(status_x).starts_with(&format!("{} busy", t.app.icons.s_busy)), "{w}: STATUS at {status_x}: {row}");
        assert!(at(detail_x).starts_with("Reviewing BOLT"), "{w}: DETAIL at {detail_x}: {row}");
        assert_eq!(&at(w as usize - 2), " \u{2502}", "{w}: DETAIL runs to the border: {row}");
    }
}

/// Below the columns' minimums (33 columns) a row is cut at the width: no
/// line is ever wider than the list.
#[test]
fn rows_never_overflow_a_narrow_list() {
    use unicode_width::UnicodeWidthStr;
    let t = demo();
    for w in [12u16, 16, 20, 26, 32, 33] {
        for (l, _) in admiralty::frames::frame_lines(&t.app.rows, w, usize::MAX, t.app.icons) {
            let text: String = l.spans.iter().map(|s| s.content.to_string()).collect();
            assert!(text.width() <= w as usize, "{w}: {} wide: {text}", text.width());
        }
    }
}

#[test]
fn several_fleets_in_config_order_and_an_elsewhere_fleet_is_folded() {
    let mut t = demo();
    // a tab per fleet, in config order; each tab shows its own fleet only
    assert_eq!(t.app.tabs(), ["MAIN", "FORGE", "LAB"]);
    let bands = |t: &TestApp| -> Vec<String> { t.app.rows.iter().filter(|r| r.node.kind == Kind::FleetBand).map(|r| r.node.name.clone()).collect() };
    assert_eq!(bands(&t), ["[MAIN]"]);
    tab(&mut t.app, "LAB");
    assert_eq!(bands(&t), ["[LAB]"]);
    let lab = t.app.rows.iter().find(|r| r.node.name == "[LAB]").unwrap();
    assert!(!lab.expanded, "a fleet that does not run here starts folded");
    assert!(!t.app.rows.iter().any(|r| r.node.id == "M:LAB/OPTICS/LENS"));
    let ls = lines(&draw(&mut t.app, 200, 60));
    assert!(ls[0].contains("elsewhere"), "its tab says where: {}", ls[0]);
    let bar = ls.iter().position(|l| l.starts_with("  \u{25b8} ") && l.contains(" LAB ")).expect("folded: one line, named");
    assert!(ls[bar].contains("elsewhere") && ls[bar + 1].trim().is_empty(), "folded: its bar alone: {}", ls[bar]);
}

#[test]
fn renders_at_narrow_and_wide_sizes() {
    for (w, h) in [(100, 30), (200, 50), (60, 20), (300, 80)] {
        let mut t = demo();
        assert!(screen(&mut t.app, w, h).contains("ADMIRALTY"), "{w}x{h}");
        keys(&mut t.app, "x");
        let s = screen(&mut t.app, w, h);
        assert!(s.contains("15:42"), "{w}x{h}");
        assert!(s.contains("actions: "), "{w}x{h}");
    }
}

/// The `x` panel names a row by its path, as the bars do (`MAIN`,
/// `MAIN/ARGOS`, `MAIN/ARGOS/BOLT`; a lead by its own path, the admiral's
/// `MAIN`), in its title and the detail's first line, with no picture; the
/// session's name is a field of its SESSION block.
#[test]
fn the_x_panel_names_rows_by_their_path_with_no_picture() {
    let mut t = demo();
    tab(&mut t.app, "MAIN");
    for (id, path, what) in [("F:MAIN", "MAIN", "fleet"), ("SQ:MAIN/ARGOS", "MAIN/ARGOS", "squadron"), ("M:MAIN/ARGOS/BOLT", "MAIN/ARGOS/BOLT", "ship"), ("M:MAIN/ARGOS", "MAIN/ARGOS", "commodore"), ("M:MAIN", "MAIN", "admiral")] {
        goto(&mut t.app, id);
        keys(&mut t.app, "x");
        let ls = lines(&draw(&mut t.app, 200, 50));
        assert!(ls.iter().any(|l| l.contains(&format!("actions: {path} "))), "{id}: the menu's title\n{}", ls.join("\n"));
        let det = ls.iter().position(|l| l.contains(" detail ")).unwrap();
        assert!(ls[det + 1].contains(&format!("\u{2503} {path}   {what} ")), "{id}: the detail's first line: {}", ls[det + 1]);
        for art in ["_O_", "~~~~~~~", "|\\", "|__\\", "\\_______/", ".-\"\"-."] {
            assert!(!ls.iter().any(|l| l.contains(art)), "{id}: no picture ({art})\n{}", ls.join("\n"));
        }
        assert!(!ls.iter().any(|l| l.contains("FLEET [") || l.contains("SQUADRON MAIN") || l.contains("identity  ")), "{id}: no old titles");
        if id == "M:MAIN/ARGOS/BOLT" {
            assert!(ls.iter().any(|l| l.contains("name        [MAIN.ARGOS]-BOLT")), "the session's name as a field");
        }
        keys(&mut t.app, "\u{1b}");
        press(&mut t.app, KeyCode::Esc);
    }
}

/// 0.7.8: no `w` panel. `x` shows the row's actions and, below them, its
/// detail (what `w` showed, minus its ACTIONS), at 80 and 120 columns alike;
/// a long detail scrolls (ctrl-e / ctrl-y, PgDn / PgUp).
#[test]
fn x_shows_the_actions_with_the_rows_detail_below_and_w_opens_nothing() {
    let mut t = demo();
    let ls = lines(&draw(&mut t.app, 200, 50));
    let band = ls.iter().find(|l| l.contains("ADMIRAL ")).unwrap();
    assert!(band.trim_end().chars().count() > 190, "the list spans the window: {band}");
    keys(&mut t.app, "w");
    assert!(t.app.modal.is_none(), "w opens nothing");
    assert!(!screen(&mut t.app, 200, 50).contains(" detail "), "no detail panel on the list");
    goto(&mut t.app, "M:MAIN/ARGOS/BOOM");
    keys(&mut t.app, "x");
    for (w, h) in [(80u16, 24u16), (120, 40), (200, 50)] {
        let ls = lines(&draw(&mut t.app, w, h));
        let menu = ls.iter().position(|l| l.contains("actions: MAIN/ARGOS/BOOM")).unwrap_or_else(|| panic!("{w}x{h}: the menu\n{}", ls.join("\n")));
        let det = ls.iter().position(|l| l.contains(" detail ")).unwrap_or_else(|| panic!("{w}x{h}: the detail\n{}", ls.join("\n")));
        if w < 120 {
            assert!(det > menu + 5, "{w}x{h}: the detail sits below the menu");
        } else {
            assert!(det == menu && ls[det].find(" detail ") > ls[det].find("actions: "), "{w}x{h}: the detail sits beside the menu");
        }
        let s = ls.join("\n");
        assert!(s.contains("MAIN/ARGOS/BOOM   ship") && s.contains("WHY THIS STATUS"), "{w}x{h}: the row's detail\n{s}");
        assert!(!s.contains("ACTIONS"), "{w}x{h}: no ACTIONS block under the menu\n{s}");
        assert!(ls[h as usize - 1].trim_end().ends_with("15:42"), "{w}x{h}: the status rows stay clear\n{s}");
    }
    // the panel ends with what enter on the row does
    press(&mut t.app, KeyCode::Esc);
    goto(&mut t.app, "M:MAIN");
    keys(&mut t.app, "x");
    assert!(screen(&mut t.app, 200, 50).contains("\u{23ce} on the row  jump to its pane p1"));
    press(&mut t.app, KeyCode::Esc);
    let mut m = fixture_app(fixtures::demo_monitor_only(), false);
    goto(&mut m.app, "M:FORGE/IRON/ANVIL");
    keys(&mut m.app, "x");
    assert!(screen(&mut m.app, 200, 50).contains("\u{23ce} on the row  monitor-only"));
    goto(&mut t.app, "M:MAIN/ARGOS/BOOM");
    keys(&mut t.app, "x");
    // a long detail scrolls at 80x24, and the keys say so
    assert!(screen(&mut t.app, 80, 24).contains("ctrl-e/ctrl-y PgDn/PgUp scroll"));
    let top = screen(&mut t.app, 80, 24);
    press(&mut t.app, KeyCode::PageDown);
    assert!(t.app.detail_scroll > 0 && screen(&mut t.app, 80, 24) != top, "PgDn scrolls the detail");
    ctrl(&mut t.app, 'y');
    let back = t.app.detail_scroll;
    ctrl(&mut t.app, 'e');
    assert_eq!(t.app.detail_scroll, back + 1, "ctrl-e scrolls one line");
    assert!(matches!(t.app.modal, Some(Modal::Menu { .. })), "a control key picks no entry");
    // esc closes it; the next `x` starts at the top
    press(&mut t.app, KeyCode::Esc);
    assert!(t.app.modal.is_none());
    keys(&mut t.app, "x");
    assert_eq!(t.app.detail_scroll, 0);
    press(&mut t.app, KeyCode::Esc);
    // `c` is a plain menu: no detail
    keys(&mut t.app, "c");
    assert!(!screen(&mut t.app, 200, 50).contains(" detail "));
    press(&mut t.app, KeyCode::Esc);
    assert!(!admiralty::app::help_keys().iter().any(|(k, _)| *k == "w"));
    assert!(admiralty::app::help_keys().iter().any(|(k, d)| *k == "x" && d.contains("detail")));
    assert!(!admiralty::app::help_keys().iter().any(|(k, _)| k.contains("v / s")));
    // `s` and `v` no longer do anything on the list
    let before = t.app.rows.len();
    keys(&mut t.app, "s");
    assert!(t.app.modal.is_none() && t.app.rows.len() == before);
}

#[test]
fn a_saved_state_with_the_old_split_setting_still_loads() {
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join("ui.json");
    std::fs::write(
        &state,
        r#"{"expanded": {"F:MAIN": false}, "filter": "", "fleet_states": [true, true, true, true, true, true, true], "flagged_only": true, "show_stowaways": true, "split": "horizontal", "tab": "FORGE"}"#,
    )
    .unwrap();
    let ctx = admiralty::actions::Ctx { env: fixtures::demo_env(), mux: Box::new(TestMux::default()), live: false, exit_after_jump: false };
    let app = admiralty::app::App::new(ctx, Some(state), true);
    assert!(app.flagged_only, "the rest of the saved state came back");
    assert_eq!(app.tab.as_deref(), Some("FORGE"));
    assert!(app.modal.is_none(), "nothing opens at start whatever was saved");
}

// ------------------------------------------------------------------ keys

#[test]
fn vim_motion_and_folding() {
    let mut t = demo();
    let n = t.app.rows.len();
    keys(&mut t.app, "G");
    assert_eq!(t.app.cursor, n - 1);
    keys(&mut t.app, "gg");
    assert_eq!(t.app.cursor, 0);
    keys(&mut t.app, "jj");
    assert_eq!(t.app.cursor, 2);
    keys(&mut t.app, "k");
    assert_eq!(t.app.cursor, 1);
    ctrl(&mut t.app, 'd');
    assert!(t.app.cursor > 1);
    ctrl(&mut t.app, 'u');
    // h on a fleet band folds it; l unfolds
    goto(&mut t.app, "F:MAIN");
    let before = t.app.rows.len();
    keys(&mut t.app, "h");
    assert!(t.app.rows.len() < before);
    keys(&mut t.app, "l");
    assert_eq!(t.app.rows.len(), before);
    // h on a member goes to its parent band
    goto(&mut t.app, "M:MAIN/ARGOS/BOOM");
    keys(&mut t.app, "h");
    assert_eq!(t.app.current().unwrap().node.id, "SQ:MAIN/ARGOS");
    // z toggles (space opens the finder)
    press(&mut t.app, KeyCode::Char('z'));
    assert!(!t.app.rows.iter().any(|r| r.node.id == "M:MAIN/ARGOS/BOOM"));
    press(&mut t.app, KeyCode::Char('z'));
    assert!(t.app.rows.iter().any(|r| r.node.id == "M:MAIN/ARGOS/BOOM"));
}

#[test]
fn filter_next_match_and_pane_steps() {
    let mut t = demo();
    keys(&mut t.app, "/anvil");
    press(&mut t.app, KeyCode::Enter);
    assert!(t.app.rows.iter().any(|r| r.node.id == "M:FORGE/IRON/ANVIL"));
    assert!(!t.app.rows.iter().any(|r| r.node.id == "M:MAIN/ARGOS/BOLT"));
    keys(&mut t.app, "n");
    assert_eq!(t.app.current().unwrap().node.id, "M:FORGE/IRON/ANVIL");
    press(&mut t.app, KeyCode::Esc);
    assert!(t.app.rows.iter().any(|r| r.node.id == "M:MAIN/ARGOS/BOLT"));
    // J / K: rows with a pane
    goto(&mut t.app, "F:MAIN");
    keys(&mut t.app, "J");
    assert_eq!(t.app.current().unwrap().node.id, "M:MAIN");
    keys(&mut t.app, "J");
    assert_eq!(t.app.current().unwrap().node.id, "M:MAIN/ARGOS");
    keys(&mut t.app, "K");
    assert_eq!(t.app.current().unwrap().node.id, "M:MAIN");
}

#[test]
fn flagged_only_stowaways_and_fleet_state_filter() {
    let mut t = demo();
    keys(&mut t.app, "F");
    let ids = |t: &TestApp| -> Vec<String> { t.app.rows.iter().filter(|r| matches!(r.node.kind, Kind::Member(_))).map(|r| r.node.id.clone()).collect() };
    assert!(ids(&t).contains(&"M:MAIN/KITS/PIPELINE".to_string()), "needs you is flagged");
    assert!(!ids(&t).contains(&"M:MAIN/ARGOS/BOOM".to_string()), "a clean idle ship is not");
    tab(&mut t.app, "FORGE");
    assert!(ids(&t).contains(&"M:FORGE/IRON/ANVIL".to_string()), "an issue is flagged");
    tab(&mut t.app, "MAIN");
    keys(&mut t.app, "F");
    assert!(t.app.rows.iter().any(|r| r.node.id == "STOW"));
    keys(&mut t.app, "I");
    assert!(!t.app.rows.iter().any(|r| r.node.id == "STOW"));
    keys(&mut t.app, "I");
    // f: hide broken fleets
    keys(&mut t.app, "f");
    assert!(matches!(t.app.modal, Some(Modal::FleetFilter { .. })));
    keys(&mut t.app, "j "); // second state = broken
    press(&mut t.app, KeyCode::Esc);
    assert!(!t.app.rows.iter().any(|r| r.node.id == "F:FORGE"));
    let s = screen(&mut t.app, 200, 50);
    assert!(s.contains("filtered: no broken (f clears)"), "the status bar says what the filter hides:\n{}", s.lines().rev().nth(1).unwrap());
}

#[test]
fn enter_on_a_pane_row_focuses_it_and_exit_after_jump_quits() {
    let mut t = fixture_app(fixtures::demo(), true);
    goto(&mut t.app, "M:MAIN/ARGOS");
    let e = press(&mut t.app, KeyCode::Enter);
    assert!(e.is_none());
    assert_eq!(t.mux.calls.lock().unwrap().as_slice(), ["focus p2"]);
    t.app.ctx.exit_after_jump = true;
    let e = press(&mut t.app, KeyCode::Enter);
    assert!(matches!(e, Some(Effect::Quit)));
    // a member row with no pane: `nimitz start <id> -p` plans one (confirm first)
    goto(&mut t.app, "M:MAIN/ARGOS/BOOM");
    assert!(press(&mut t.app, KeyCode::Enter).is_none());
    let Some(Modal::Confirm(p)) = t.app.modal.take() else { panic!("{}", toast(&t.app)) };
    assert_eq!(p.command, "nimitz open MAIN/ARGOS/BOOM --tab");
}

#[test]
fn y_yanks_and_q_quits() {
    let mut t = demo();
    goto(&mut t.app, "M:MAIN/ARGOS/BOLT");
    keys(&mut t.app, "y");
    assert!(toast(&t.app).contains("ac33ac33-0000"));
    assert!(matches!(press(&mut t.app, KeyCode::Char('q')), Some(Effect::Quit)));
}

// ------------------------------------------------------------------ modals

#[test]
fn help_has_a_legend_line_for_each_icon() {
    let mut t = demo();
    keys(&mut t.app, "?");
    let s = screen(&mut t.app, 200, 120);
    for what in ["errors (orange) and warnings (yellow)", "needs you: waiting", "busy", "parked (idle an hour", "stowaway: a session", "pane dot: idle", "Band counts read"] {
        assert!(s.contains(what), "legend has {what}");
    }
}

#[test]
fn the_status_rows_end_on_keys_and_the_clock_at_every_width() {
    for w in [40u16, 60, 80, 120, 200] {
        let mut t = demo();
        let ls = lines(&draw(&mut t.app, w, 24));
        // no key row: the ADMIRALTY row ends on `? keys` (from 60 columns),
        // the row under it on the local date and time (shorter as the
        // window narrows), both flush to the right edge
        if w >= 60 {
            assert!(ls[22].trim_end().ends_with("? keys") && ls[22].chars().count() == w as usize, "{w}: {}", ls[22]);
        }
        let clock = match w {
            0..=60 => " 15:42",
            61..=119 => " 10-14 15:42",
            _ => " 2026-10-14 15:42",
        };
        assert!(ls[23].trim_end().ends_with(clock), "{w}: {}", ls[23]);
        assert!(!ls[23].contains("q quit") && !ls[23].contains("every ") && !ls[23].contains("ago"), "{w}: {}", ls[23]);
        assert!(!ls.iter().any(|l| l.contains("? help") || l.contains("q/esc")), "{w}: the key row is gone");
    }
}

/// The second status row: the nimitz version, Claude Code and its support,
/// the machine, then the local date and time flush right; in words, then
/// short words at 80 columns.
#[test]
fn the_second_status_row_names_versions_machine_and_the_clock() {
    let mut t = fixture_app(fixtures::demo(), true);
    let ours = env!("CARGO_PKG_VERSION");
    *t.app.nimitz_version.lock().unwrap() = Some(ours.to_string());
    let snap = &mut t.app.bundle.as_mut().unwrap().snap;
    (snap.cc_version, snap.compat_ok) = (Some("2.1.291".into()), true);
    let ls = lines(&draw(&mut t.app, 120, 24));
    assert!(ls[23].starts_with(&format!(" Nimitz: v{ours}  Claude Code: v2.1.291 (supported)  Machine: west-mac ")), "{}", ls[23]);
    assert!(ls[23].ends_with(" 2026-10-14 15:42 ") && ls[23].chars().count() == 120, "{}", ls[23]);
    assert!(!ls[22].contains("Claude Code") && !ls[22].contains("Nimitz"), "the ADMIRALTY row keeps the fleets: {}", ls[22]);
    let ls = lines(&draw(&mut t.app, 80, 24));
    assert!(ls[23].starts_with(&format!(" v{ours}  CC v2.1.291  west-mac ")) && ls[23].ends_with(" 10-14 15:42 "), "{}", ls[23]);
    // the mismatch, short at 80 columns, still a warning
    *t.app.nimitz_version.lock().unwrap() = Some("0.0.1".to_string());
    let ls = lines(&draw(&mut t.app, 80, 24));
    assert!(ls[23].starts_with(&format!(" v0.0.1 \u{2260} v{ours}")), "{}", ls[23]);
    // Claude Code out of range: on this row, never the ADMIRALTY one (in
    // words where they fit beside the mismatch)
    let snap = &mut t.app.bundle.as_mut().unwrap().snap;
    (snap.cc_version, snap.compat_ok) = (Some("2.1.280".into()), false);
    let ls = lines(&draw(&mut t.app, 200, 24));
    assert!(ls[23].contains("Claude Code: v2.1.280 (unsupported)") && !ls[22].contains("Claude Code"), "{}\n{}", ls[22], ls[23]);
    let buf = draw(&mut t.app, 200, 24);
    let x = ls[23].find("Claude Code").unwrap() as u16;
    assert_eq!(buf[(x, 23)].fg, admiralty::theme::mono::ERROR, "unsupported: an error");
    // newer than tested: a warning
    let snap = &mut t.app.bundle.as_mut().unwrap().snap;
    (snap.cc_version, snap.compat_ok) = (Some("2.9.999".into()), false);
    let buf = draw(&mut t.app, 200, 24);
    let l = lines(&buf)[23].clone();
    assert!(l.contains("Claude Code: v2.9.999 (newer than tested"), "{l}");
    assert_eq!(buf[(l.find("Claude Code").unwrap() as u16, 23)].fg, admiralty::theme::mono::WARN, "newer: a warning");
    // not installed: said so, never "(unsupported)"
    let snap = &mut t.app.bundle.as_mut().unwrap().snap;
    (snap.cc_version, snap.compat_ok) = (None, false);
    let l = lines(&draw(&mut t.app, 200, 24))[23].clone();
    assert!(l.contains("Claude Code: not found  Machine") && !l.contains("unsupported"), "{l}");
}

/// The refresh's age shows only when the data is stale (no load for more
/// than 3 intervals), as a warning before the clock; the demo never says it.
#[test]
fn the_second_status_row_says_stale_only_when_no_load_landed_for_3_intervals() {
    let mut t = fixture_app(fixtures::demo(), true);
    t.app.interval = std::time::Duration::from_secs(2);
    let taken = t.app.bundle.as_ref().unwrap().snap.taken_at;
    t.app.fixed_now = Some(taken + 6.0);
    let l = lines(&draw(&mut t.app, 160, 24))[23].clone();
    assert!(!l.contains("stale") && !l.contains("ago"), "3 intervals is not stale yet: {l}");
    t.app.fixed_now = Some(taken + 12.0);
    let l = lines(&draw(&mut t.app, 160, 24))[23].clone();
    assert!(l.ends_with(" stale 12s  2026-10-14 15:42 "), "{l}");
    let buf = draw(&mut t.app, 160, 24);
    let x = l.find("stale").map(|i| l[..i].chars().count()).unwrap() as u16;
    assert_eq!(buf[(x, 23)].fg, admiralty::theme::mono::WARN, "styled as a warning");
    let l = lines(&draw(&mut t.app, 80, 24))[23].clone();
    assert!(l.ends_with(" stale 12s  10-14 15:42 "), "{l}");
    // the demo's data never refreshes, and is never stale
    let mut d = demo();
    d.app.fixed_now = Some(taken + 600.0);
    assert!(!lines(&draw(&mut d.app, 160, 24))[23].contains("stale"));
}

/// `?` opens the keys panel and `?` closes it; its title says so.
#[test]
fn question_mark_toggles_the_keys_panel() {
    let mut t = demo();
    keys(&mut t.app, "?");
    assert!(matches!(t.app.modal, Some(Modal::Help { .. })));
    assert!(screen(&mut t.app, 200, 120).contains("? or esc close"));
    keys(&mut t.app, "?");
    assert!(t.app.modal.is_none(), "? closes it");
}

#[test]
fn help_lists_every_key() {
    let mut t = demo();
    keys(&mut t.app, "?");
    let s = screen(&mut t.app, 200, 60);
    for k in ["gg / G", "ctrl-d / ctrl-u", "J / K", "c / e / D", "f / F"] {
        assert!(s.contains(k), "help shows {k}");
    }
    assert!(admiralty::app::help_keys().iter().any(|(k, d)| *k == "x" && d.contains("the row's detail beside them")), "help says x shows the detail");
    assert!(!s.contains("floating detail panel"), "no w panel in help");
    press(&mut t.app, KeyCode::Esc);
    assert!(t.app.modal.is_none());
}

#[test]
fn issues_view_lists_every_issue_code_with_its_fix() {
    let mut t = demo();
    keys(&mut t.app, "i");
    let s = screen(&mut t.app, 220, 70);
    for code in [
        "config.invalid",
        "config.layout",
        "folder.missing",
        "folder.untrusted",
        "name.drift",
        "name.taken",
        "labels.missing",
        "labels.mismatch",
        "dup.live",
        "copy.rows",
        "lineage.broken",
        "held",
        "ship.elsewhere",
        "cc.version",
        "stowaway",
    ] {
        assert!(s.contains(code), "issues view shows {code}");
    }
    assert!(s.contains("nimitz restart FORGE/IRON/ANVIL"));
    assert!(s.contains("ERROR"));
    // worst first; enter goes to the row
    let issues = t.app.issues();
    assert_eq!(issues[0].severity, nimitz_core::Severity::Error);
    press(&mut t.app, KeyCode::Enter);
    assert!(t.app.modal.is_none());
    assert_eq!(t.app.current().unwrap().node.member.as_ref(), issues[0].id.as_ref());
}

#[test]
fn broken_shapes_are_marked_on_their_rows_and_in_the_detail_pane() {
    let mut t = demo();
    tab(&mut t.app, "FORGE");
    let buf = draw(&mut t.app, 200, 60);
    let ls = lines(&buf);
    for (row, code) in [
        ("ANVIL-2", "dup.live"),
        ("ANVIL-2", "name.drift"),
        ("COMMODORE ", "labels.missing"),
        ("HAMMER", "copy.rows"),
        ("HAMMER", "lineage.broken"),
        ("ADMIRAL   ", "held"),
    ] {
        let l = ls.iter().find(|l| l.contains(row)).unwrap_or_else(|| panic!("{row}"));
        assert!(l.contains(code), "{row} shows {code}: {l}");
        let y = ls.iter().position(|x| x == l).unwrap() as u16;
        // the issue mark is DETAIL's first word, after the name; nothing before it
        let x = col_of(&ls, row, "^ ") as u16;
        assert!(x > col_of(&ls, row, row.trim()) as u16, "{row}: no mark before the name: {l}");
        let c = buf[(x, y)].fg;
        assert!(c == mono::ERROR || c == mono::WARN, "{row} mark is coloured by severity");
    }
    goto(&mut t.app, "M:FORGE/IRON/ANVIL");
    keys(&mut t.app, "x");
    let s = screen(&mut t.app, 200, 60);
    assert!(s.contains("WHY THIS STATUS"));
    assert!(s.contains("ISSUES (2)"));
    assert!(s.contains("fix  nimitz stop cc33dupe"));
    assert!(s.contains("expected [FORGE.IRON]-ANVIL"));
    // top bar counts errors
    assert!(s.contains("9 errors"), "top bar");
}

#[test]
fn pane_dots_at_row_start_in_herdr_colours() {
    let mut t = demo();
    for (fleet, row, dot, color) in [
        // the pane dot reuses the status hues: idle and done neutral, working busy
        ("MAIN", "ADMIRAL   ", "\u{25cb}", mono::FG),
        ("MAIN", "COMMODORE ", "\u{25cf}", mono::BUSY),
        ("FORGE", "ADMIRAL   ", "\u{25cf}", mono::MUTED),
        ("FORGE", "scratch-run", "\u{00b7}", mono::FAINT),
    ] {
        tab(&mut t.app, fleet);
        let buf = draw(&mut t.app, 200, 60);
        let ls = lines(&buf);
        let y = ls.iter().position(|l| l.contains(row)).unwrap();
        assert_eq!(buf[(2, y as u16)].symbol(), dot, "{row}");
        assert_eq!(buf[(2, y as u16)].fg, color, "{row}");
    }
    tab(&mut t.app, "MAIN");
    let buf = draw(&mut t.app, 200, 60);
    let ls = lines(&buf);
    // KITS commodore's pane is blocked: needs you, and the dot takes the needs-you hue
    let kits_bar = ls.iter().position(|l| l.contains("KITS") && is_sq_bar(l)).unwrap();
    let y = kits_bar + 1 + ls[kits_bar + 1..].iter().position(|l| l.contains("COMMODORE ")).unwrap();
    assert_eq!(buf[(2, y as u16)].fg, mono::NEEDS);
    assert!(ls[y].contains("needs you"));
    let boom = ls.iter().find(|l| l.contains("BOOM")).unwrap();
    assert!(boom.starts_with("\u{2502}   "), "no pane: no dot: {boom}");
}

#[test]
fn a_blocked_pane_turns_a_live_member_into_needs_you_with_the_reason() {
    let mut b = fixtures::demo();
    b.panes.iter_mut().find(|p| p.pane.pane_id == "p1").unwrap().state = "blocked".into();
    let t = fixture_app(b, false);
    let m = actions::find_member(&t.app.bundle.as_ref().unwrap().snap, &Id("MAIN".into())).unwrap();
    assert_eq!(m.status, Status::NeedsYou);
    assert!(m.reasons[0].contains("blocked"));
}

#[test]
fn a_done_pane_turns_an_idle_member_done_and_leaves_a_busy_one_busy() {
    let mut b = fixtures::demo();
    b.panes.iter_mut().find(|p| p.pane.pane_id == "p1").unwrap().state = "done".into();
    b.panes.iter_mut().find(|p| p.pane.pane_id == "p2").unwrap().state = "done".into();
    let t = fixture_app(b, false);
    let snap = &t.app.bundle.as_ref().unwrap().snap;
    let admiral = actions::find_member(snap, &Id("MAIN".into())).unwrap();
    assert_eq!(admiral.status, Status::Done, "idle, with a turn nobody looked at");
    assert!(admiral.reasons[0].contains("finished a turn"));
    let argos = actions::find_member(snap, &Id("MAIN/ARGOS".into())).unwrap();
    assert_ne!(argos.status, Status::Done, "only an idle member is done: {:?}", argos.status);
}

#[test]
fn needs_you_list_and_jump() {
    let mut t = demo();
    keys(&mut t.app, "!");
    let s = screen(&mut t.app, 200, 50);
    assert!(s.contains("question: ship the flaky test fix?"));
    assert!(s.contains("permission prompt"));
    keys(&mut t.app, "j");
    press(&mut t.app, KeyCode::Enter);
    assert_eq!(t.app.current().unwrap().node.id, "M:MAIN/KITS/PIPELINE");
}

#[test]
fn start_shows_a_confirm_dialog_with_the_command_and_core_plan() {
    let mut t = demo();
    goto(&mut t.app, "M:MAIN/KITS/DOCS");
    keys(&mut t.app, "a");
    let Some(Modal::Confirm(p)) = &t.app.modal else { panic!("confirm: {}", toast(&t.app)) };
    assert_eq!(p.command, "nimitz start MAIN/KITS/DOCS");
    assert_eq!(p.act, Act::Start);
    let s = screen(&mut t.app, 200, 50);
    assert!(s.contains("nimitz start MAIN/KITS/DOCS"));
    assert!(s.contains("STEPS") || s.contains("REFUSED"));
    // demo data: y runs nothing
    keys(&mut t.app, "y");
    assert!(toast(&t.app).contains("demo data, nothing ran") || t.app.modal.is_some());
}

#[test]
fn action_menu_greys_out_what_does_not_apply_with_the_reason() {
    let mut t = demo();
    goto(&mut t.app, "M:FORGE/IRON/HAMMER");
    keys(&mut t.app, "x");
    let Some(Modal::Menu { items, .. }) = &t.app.modal else { panic!() };
    let sweep = items.iter().find(|i| i.key == 'w').unwrap();
    assert!(sweep.enabled.is_ok(), "hammer has stale rows to sweep");
    let stop = items.iter().find(|i| i.key == 's').unwrap();
    assert_eq!(stop.enabled, Err("not running".to_string()));
    let s = screen(&mut t.app, 200, 50);
    assert!(s.contains("adopt is for stowaways"));
    keys(&mut t.app, "w");
    assert!(matches!(t.app.modal, Some(Modal::Confirm(_))));
}

/// Issue #4, one panel since 0.7.8: on every kind of row `x` lists the
/// row's actions in order, a closed one with why, and the row's detail below
/// them with no ACTIONS block of its own.
#[test]
fn x_lists_the_actions_over_the_rows_detail_on_every_row_kind() {
    use admiralty::view::Kind as K;
    for (fixture, mux) in [(fixtures::demo(), true), (fixtures::demo_monitor_only(), false)] {
        let mut t = fixture_app(fixture, mux);
        // the first row of each kind, over every tab (a fold opened to reach it)
        let mut seen: Vec<String> = vec![];
        let want = |k: &K| match k {
            K::FleetBand => Some("fleet band"),
            K::SquadronBand => Some("squadron band"),
            K::Member(nimitz_core::Role::Admiral) => Some("admiral"),
            K::Member(nimitz_core::Role::Commodore) => Some("commodore"),
            K::Member(nimitz_core::Role::Ship) => Some("ship"),
            K::Stowaway => Some("stowaway"),
            K::ExtraRow => Some("extra row"),
            _ => None,
        };
        for tab_name in t.app.tabs() {
            tab(&mut t.app, &tab_name);
            // open every fold until nothing more opens
            loop {
                let shut: Vec<String> = t.app.rows.iter().filter(|r| !r.expanded && !r.node.children.is_empty()).map(|r| r.node.id.clone()).collect();
                if shut.iter().all(|id| t.app.expanded.get(id) == Some(&true)) {
                    break;
                }
                for id in shut {
                    t.app.expanded.insert(id, true);
                }
                t.app.rebuild();
            }
            let rows: Vec<(String, &'static str)> = t.app.rows.iter().filter_map(|r| want(&r.node.kind).map(|w| (r.node.id.clone(), w))).collect();
            for (id, what) in rows {
                if seen.iter().any(|s| s == what) {
                    continue;
                }
                seen.push(what.to_string());
                goto(&mut t.app, &id);
                actions_over_detail(&mut t.app, what);
            }
        }
        // a legacy session (a stowaway an old fleet ran): `x d` adopts it as the
        // identity its fix names
        goto(&mut t.app, "SW:ab99ab99-0000-4000-8000-000000000000");
        assert!(t.app.legacy_adopt().is_some());
        let listed = actions_over_detail(&mut t.app, "legacy");
        assert!(listed.iter().any(|l| l.trim_start().starts_with("d ") && l.contains("adopt this legacy session as MAIN/KITS")), "{listed:?}");
        assert!(t.app.action_menu().iter().any(|i| i.key == 'd' && matches!(i.action, admiralty::app::MenuAction::AdoptAs(..)) && i.enabled.is_ok()));
        for what in ["fleet band", "squadron band", "admiral", "commodore", "ship", "stowaway", "extra row"] {
            assert!(seen.iter().any(|s| s == what), "the fixture has no {what} row: {seen:?}");
        }
    }
}

/// `x` on the selected row, drawn at 200x50 and closed again: its menu lines
/// (one per entry, in the menu's order, with its key, its label when open,
/// the start of why when closed), above the row's detail.
fn actions_over_detail(app: &mut admiralty::app::App, what: &str) -> Vec<String> {
    let menu = app.action_menu();
    keys(app, "x");
    let ls = lines(&draw(app, 200, 50));
    press(app, KeyCode::Esc);
    let s = ls.join("\n");
    // the menu's inside: what sits between its borders
    let inner = |l: &String| -> String { l.split('\u{2503}').nth(1).unwrap_or_default().to_string() };
    let top = ls.iter().position(|l| l.contains("actions: ")).unwrap_or_else(|| panic!("{what}: no menu\n{s}"));
    // one entry a row, or more when it wraps under itself: each starts with its key
    let mut listed: Vec<String> = vec![];
    for l in ls[top + 1..].iter().map(inner) {
        let next = menu.get(listed.len()).map(|it| format!("{}   ", it.key));
        if next.is_some_and(|k| l.trim_start().starts_with(&k)) {
            listed.push(l);
        } else if l.trim().is_empty() {
            break;
        } else if let Some(last) = listed.last_mut() {
            last.push_str(l.trim());
        }
    }
    assert_eq!(listed.len(), menu.len(), "{what}\n{s}");
    for (it, l) in menu.iter().zip(&listed) {
        assert!(l.trim_start().starts_with(&format!("{}   ", it.key)), "{what}: {l} / {}", it.key);
        let head: String = it.label.chars().take(30).collect();
        assert!(l.contains(&head), "{what}: {l} / {}", it.label);
        match &it.enabled {
            Ok(()) => {}
            // the reason may run past the menu's edge after a long label:
            // its start is there
            _ if it.label.chars().count() > 70 => {}
            Err(why) if why == actions::MONITOR_ONLY => assert!(l.contains("monitor-only"), "{what}: {l}"),
            Err(why) => {
                let start: String = why.chars().take(12).collect();
                assert!(l.contains(&start), "{what}: {l} / {why}");
            }
        }
    }
    assert!(ls[top].contains(" detail "), "{what}: the detail is beside the menu\n{s}");
    assert!(!s.contains("ACTIONS"), "{what}: no ACTIONS block\n{s}");
    listed
}

#[test]
fn message_goes_to_the_member_itself_a_ship_too() {
    let mut t = fixture_app(fixtures::demo(), true);
    // a ship: its own pane, never its commodore's (0.7.3)
    goto(&mut t.app, "M:MAIN/ARGOS/BOLT");
    match t.app.message_plan() {
        Ok(p) => assert_eq!(p.via, p.to, "never relayed"),
        Err(why) => assert!(why.starts_with("MAIN/ARGOS/BOLT ") && !why.contains("[MAIN.ARGOS]") && !why.contains("COMMODORE"), "{why}"),
    }
    goto(&mut t.app, "M:MAIN");
    let p = t.app.message_plan().unwrap();
    assert_eq!(p.pane.pane_id, "p1");
    // a stopped ship's commodore is live, but the ship is not
    goto(&mut t.app, "M:MAIN/KITS/DOCS");
    assert!(t.app.message_plan().unwrap_err().contains("not running"));
    goto(&mut t.app, "SW:ee11ee11-0000-4000-8000-000000000000");
    assert!(t.app.message_plan().unwrap_err().contains("stowaway"));
}

#[test]
fn open_attaches_a_background_session_in_a_new_pane() {
    let mut t = fixture_app(fixtures::demo(), true);
    goto(&mut t.app, "M:MAIN/ARGOS/BOLT");
    // `A` with no pane: `nimitz start <id> -p` plans it (its tab, a split
    // beside its commodore, a new tab) and runs it; Admiralty opens nothing itself
    keys(&mut t.app, "A");
    let Some(Modal::Confirm(p)) = t.app.modal.take() else { panic!("{}", toast(&t.app)) };
    assert_eq!(p.command, "nimitz open MAIN/ARGOS/BOLT --tab");
    assert!(p.panes.is_empty(), "the CLI makes the pane");
    assert!(t.mux.calls.lock().unwrap().is_empty(), "nothing opened by Admiralty");
    // a lead is a job too (0.4.0): `A` attaches to it in its own tab
    goto(&mut t.app, "M:MAIN/ARGOS");
    assert!(t.app.available(Act::Open).is_ok());
    // a process with no job (an old interactive lead) is not attached; it lives in its terminal
    goto(&mut t.app, "SW:ab99ab99-0000-4000-8000-000000000000");
    assert!(t.app.available(Act::Open).unwrap_err().contains("no job"));
}

// ------------------------------------------------------------------ monitor-only

#[test]
fn no_multiplexer_means_monitor_only_with_the_reason_shown() {
    let mut t = fixture_app(fixtures::demo_monitor_only(), false);
    let s = screen(&mut t.app, 200, 50);
    assert!(s.contains("MONITOR-ONLY"));
    // a ship needs no pane: its start opens the confirm dialog
    goto(&mut t.app, "M:MAIN/KITS/DOCS");
    keys(&mut t.app, "a");
    assert!(matches!(t.app.modal, Some(Modal::Confirm(_))), "{}", toast(&t.app));
    press(&mut t.app, KeyCode::Esc);
    // a commodore is a job too (0.4.0): no pane to open, so no multiplexer needed
    goto(&mut t.app, "M:FORGE/MOLD");
    keys(&mut t.app, "a");
    assert!(matches!(t.app.modal, Some(Modal::Confirm(_))), "{}", toast(&t.app));
    press(&mut t.app, KeyCode::Esc);
    // open, message and jump need one
    goto(&mut t.app, "M:MAIN/KITS/DOCS");
    keys(&mut t.app, "A");
    assert!(toast(&t.app).contains("monitor-only"));
    keys(&mut t.app, "m");
    assert!(toast(&t.app).contains("monitor-only"));
    goto(&mut t.app, "M:MAIN");
    press(&mut t.app, KeyCode::Enter);
    assert!(toast(&t.app).contains("monitor-only"));
    let s = screen(&mut t.app, 200, 50);
    assert!(s.contains("monitor-only: no multiplexer here"), "the detail pane says why");
    // stop, sweep, rm and config edits need no multiplexer
    assert!(actions::available(Default::default(), &t.app.bundle.as_ref().unwrap().snap, &Target::Member(Id("FORGE/IRON/HAMMER".into())), Act::Sweep).is_ok());
}

// ------------------------------------------------------------------ forms

#[test]
fn new_fleet_form_validates_inline_and_shows_the_command() {
    let mut t = demo();
    keys(&mut t.app, "c");
    keys(&mut t.app, "f");
    let Some(Modal::Form(_)) = &t.app.modal else { panic!() };
    keys(&mut t.app, "lab2");
    let Some(Modal::Form(f)) = &t.app.modal else { panic!() };
    assert!(f.fields[0].error.as_deref().unwrap().contains("UPPERCASE"));
    assert!(!f.ok());
    let s = screen(&mut t.app, 200, 50);
    assert!(s.contains("must be UPPERCASE"));
    assert!(s.contains("nimitz fleet new lab2 --machine west-mac"));
    ctrl(&mut t.app, 'u');
    keys(&mut t.app, "LAB2");
    let Some(Modal::Form(f)) = &t.app.modal else { panic!() };
    assert!(f.fields[0].error.is_none());
    assert!(f.ok(), "{:?}", f.problems);
    assert_eq!(f.command, "nimitz fleet new LAB2 --machine west-mac");
    assert!(f.plan.steps.iter().any(|s| s.cmd[0] == "write" && s.cmd[1].ends_with("fleet.toml")));
    ctrl(&mut t.app, 's');
    let Some(Modal::Confirm(p)) = &t.app.modal else { panic!() };
    assert!(p.config);
    press(&mut t.app, KeyCode::Esc);
}

#[test]
fn new_ship_form_needs_a_prompt_and_reports_what_core_refuses() {
    let env = fixtures::demo_env();
    let snap = fixtures::demo_snapshot();
    let mut f = Form::new_ship("MAIN", "ARGOS", "west-mac");
    f.set("ship", "NEWSHIP");
    f.validate(&env, &snap);
    assert!(f.fields.iter().find(|x| x.key == "prompt").unwrap().error.is_some());
    f.set("prompt", "You build the importer.");
    f.set("dir", "relative/path");
    f.validate(&env, &snap);
    assert!(f.fields.iter().find(|x| x.key == "dir").unwrap().error.is_some());
    f.set("dir", "/work/importer");
    f.set("mode", "auto");
    f.validate(&env, &snap);
    // the demo env has no fleet MAIN on disk: core refuses, and the form says so
    assert!(!f.problems.is_empty());
    assert_eq!(f.command, "nimitz ship new MAIN/ARGOS/NEWSHIP --dir /work/importer --machine west-mac --prompt 'You build the importer.' --mode auto");
}

#[test]
fn forms_open_where_the_cursor_is() {
    let mut t = demo();
    goto(&mut t.app, "M:MAIN/ARGOS/BOLT");
    let menu = t.app.create_menu();
    assert!(menu.iter().any(|i| i.label == "new squadron in MAIN" && i.enabled.is_ok()));
    assert!(menu.iter().any(|i| i.label == "new ship in MAIN/ARGOS" && i.enabled.is_ok()));
    assert!(menu.iter().any(|i| i.label == "edit ship MAIN/ARGOS/BOLT" && i.enabled.is_ok()));
    goto(&mut t.app, "STOW");
    let menu = t.app.create_menu();
    assert!(menu.iter().any(|i| i.key == 'p' && i.enabled.is_err()));
}

#[test]
fn adopt_opens_a_form_prefilled_from_the_issue_fix() {
    let mut t = demo();
    goto(&mut t.app, "SW:ee11ee11-0000-4000-8000-000000000000");
    keys(&mut t.app, "x");
    keys(&mut t.app, "d");
    let Some(Modal::Form(f)) = &t.app.modal else { panic!("{}", toast(&t.app)) };
    assert_eq!(f.get("id"), "FORGE/IRON/<ship>");
    assert!(f.command.starts_with("nimitz adopt ee11ee11"));
}

#[test]
fn ascii_icons_have_no_nerd_glyphs() {
    let mut t = demo();
    let s = screen(&mut t.app, 200, 60);
    assert!(!s.chars().any(|c| ('\u{e000}'..='\u{f8ff}').contains(&c) || c >= '\u{f0000}'), "ASCII mode has no private-use glyphs");
}

#[test]
fn a_legacy_session_has_its_own_marker_and_adopt_is_prefilled() {
    let mut t = demo();
    let buf = draw(&mut t.app, 200, 70);
    let ls = lines(&buf);
    let y = ls.iter().position(|l| l.contains("[KITS]-LEAD")).unwrap();
    let x = col_of(&ls, "[KITS]-LEAD", "L legacy");
    assert!(x > col_of(&ls, "[KITS]-LEAD", "[KITS]-LEAD"), "the marker is in DETAIL, not before the name: {}", ls[y]);
    assert_eq!(buf[(x as u16, y as u16)].fg, mono::WARN);
    assert!(ls[y].contains("legacy"));
    goto(&mut t.app, "SW:ab99ab99-0000-4000-8000-000000000000");
    assert_eq!(t.app.legacy_adopt(), Some(("ab99ab99".into(), "MAIN/KITS".into())));
    keys(&mut t.app, "x");
    let Some(Modal::Menu { items, .. }) = &t.app.modal else { panic!() };
    let it = items.iter().find(|i| i.key == 'd').unwrap();
    assert_eq!(it.label, "adopt this legacy session as MAIN/KITS");
    assert!(it.enabled.is_ok());
    keys(&mut t.app, "d");
    let Some(Modal::Form(f)) = &t.app.modal else { panic!("{}", toast(&t.app)) };
    assert_eq!(f.get("id"), "MAIN/KITS");
    assert_eq!(f.command, "nimitz adopt ab99ab99 MAIN/KITS");
}

#[test]
fn layout_and_machine_entries_are_where_they_belong() {
    let mut t = demo();
    goto(&mut t.app, "SQ:MAIN/ARGOS");
    assert!(t.app.create_menu().iter().all(|i| i.key != 't'), "no tender entry");
    goto(&mut t.app, "F:MAIN");
    let menu = t.app.action_menu();
    for k in ['L', 'S', 'M', 'w'] {
        assert!(menu.iter().any(|i| i.key == k), "fleet band menu has {k}");
    }
    // the demo's mux has layout; demo data has no nimitz binary path guarantee, so only check monitor-only refuses
    let mut m = fixture_app(fixtures::demo_monitor_only(), false);
    goto(&mut m.app, "F:MAIN");
    assert!(m.app.available(Act::Layout).unwrap_err().contains("monitor-only"));
}

#[test]
fn sweep_from_a_band_is_scoped_to_that_band() {
    let mut t = demo();
    goto(&mut t.app, "SQ:FORGE/IRON");
    keys(&mut t.app, "x");
    keys(&mut t.app, "w");
    let Some(Modal::Confirm(p)) = &t.app.modal else { panic!("{}", toast(&t.app)) };
    assert_eq!(p.command, "nimitz sweep FORGE/IRON/...");
    press(&mut t.app, KeyCode::Esc);
    goto(&mut t.app, "F:FORGE");
    keys(&mut t.app, "x");
    keys(&mut t.app, "w");
    let Some(Modal::Confirm(p)) = &t.app.modal else { panic!() };
    assert_eq!(p.command, "nimitz sweep FORGE/...");
}

// ------------------------------------------------------------------ 80x24 (BUG-36)

#[test]
fn at_80x24_the_essentials_stay_on_screen() {
    let mut t = fixture_app(fixtures::demo_monitor_only(), false);
    goto(&mut t.app, "M:FORGE/IRON/ANVIL");
    let ls = lines(&draw(&mut t.app, 80, 24));
    let status = &ls[ls.len() - 2];
    assert!((status.contains("MONITOR-ONLY") || status.contains("NO MUX")) && status.contains("? keys"), "the ADMIRALTY row keeps the mux state and the keys: {status}");
    assert!(ls[23].trim_end().ends_with("10-14 15:42"), "the last row keeps the clock: {}", ls[23]);
    let row = ls.iter().find(|l| l.contains("ANVIL-2")).unwrap_or_else(|| panic!("{}", ls.join("\n")));
    assert!(row.contains("name.drift"), "DETAIL keeps the issue code: {row}");
    // the actions menu and the detail below it, on the same small screen
    keys(&mut t.app, "x");
    let ls = lines(&draw(&mut t.app, 80, 24));
    let s = ls.join("\n");
    assert!(s.contains("WHY THIS STATUS"), "a short detail pane still shows the reasons:\n{s}");
    // and ctrl-e scrolls it to the fix
    for _ in 0..12 {
        ctrl(&mut t.app, 'e');
    }
    let s = screen(&mut t.app, 80, 24);
    assert!(s.contains("fix  nimitz"), "the fix is reachable by scrolling:\n{s}");
}

#[test]
fn at_80x24_the_issues_view_wraps_and_help_scrolls() {
    let mut t = demo();
    keys(&mut t.app, "i");
    let s = screen(&mut t.app, 80, 24);
    assert!(s.contains("expected [FORGE.IRON]-ANVIL") || s.contains("[FORGE.IRON]-ANVIL-2,"), "messages wrap, not cut:\n{s}");
    press(&mut t.app, KeyCode::Esc);
    keys(&mut t.app, "?");
    let first = screen(&mut t.app, 80, 24);
    assert!(first.contains("j/k scroll"), "help says it scrolls:\n{first}");
    for _ in 0..200 {
        keys(&mut t.app, "j");
    }
    let last = screen(&mut t.app, 80, 24);
    assert!(last.contains("100 columns"), "help scrolls to its end:\n{last}");
}

#[test]
fn wrapped_text_keeps_its_indent() {
    use admiralty::frames::wrap;
    use ratatui::text::Span;
    let ls = wrap(vec![Span::raw("  warn legacy      "), Span::raw("a long message that has to wrap onto a second line here")], 40, 19);
    assert!(ls.len() >= 2);
    for l in &ls[1..] {
        let t: String = l.spans.iter().map(|s| s.content.as_ref()).collect();
        assert!(t.starts_with(&" ".repeat(19)) && !t[19..].starts_with(' '), "{t:?}");
    }
}

#[test]
fn a_ship_cannot_take_the_commodores_address() {
    let mut f = Form::new_ship("MAIN", "ARGOS", "west-mac");
    f.set("ship", "COMMODORE");
    f.set("prompt", "x");
    f.validate(&fixtures::demo_env(), &fixtures::demo_snapshot());
    assert!(f.fields.iter().find(|x| x.key == "ship").unwrap().error.as_deref().unwrap_or("").contains("address"));
}

#[test]
fn bug43_messages_are_sanitised_in_preview_command_and_send_and_empty_ones_refused() {
    let mut t = fixture_app(fixtures::demo(), true);
    goto(&mut t.app, "M:MAIN");
    let plan = t.app.message_plan().unwrap();
    let raw = "\u{1b}[31mhello\u{1b}[0m\nthere\u{7}\u{1b}]0;title\u{7}";
    t.app.modal = Some(Modal::Message { plan: plan.clone(), text: raw.into(), output: None, back: 0 });
    let s = screen(&mut t.app, 200, 50);
    assert!(s.contains("> hello there"), "preview shows what will be sent:\n{s}");
    assert!(s.contains("nimitz signal MAIN 'hello there'"), "and so does the command");
    press(&mut t.app, KeyCode::Enter);
    assert_eq!(t.mux.calls.lock().unwrap().as_slice(), ["type p1 hello there"]);
    // nothing left after cleaning: refused, the box stays open
    t.app.modal = Some(Modal::Message { plan, text: "\u{1b}[2J\n\t \u{7}".into(), output: None, back: 0 });
    press(&mut t.app, KeyCode::Enter);
    assert!(matches!(t.app.modal, Some(Modal::Message { .. })));
    assert!(toast(&t.app).contains("empty"));
    assert_eq!(t.mux.calls.lock().unwrap().len(), 1, "nothing more was typed");
}

#[test]
fn the_header_shortens_counts_instead_of_cutting_words() {
    for w in [200u16, 120, 100, 80, 60, 50] {
        let mut t = demo();
        let top = status_bar(&mut t.app, w);
        let top = top.trim_end().trim_end_matches("? keys").to_string();
        assert!(!top.contains("warni ") && !top.trim_end().ends_with("warni"), "{w}: {top}");
        let words: Vec<&str> = top.split_whitespace().collect();
        let last = words.last().copied().unwrap_or("");
        assert!(
            ["warnings", "warn", "(i)", "range", "unsupported", "untested", "CC!"].iter().any(|x| last.ends_with(x)) || last.ends_with(")") || last.ends_with('w') || last.ends_with('e') || last.ends_with('!'),
            "{w}: the header ends on a whole piece, not a cut word: {top:?}"
        );
    }
    let mut t = demo();
    let top80 = status_bar(&mut t.app, 80);
    assert!(top80.contains("7 warn") || top80.contains("7w"), "80 columns keep the warning count: {top80}");
}

#[test]
fn a_filter_is_always_marked_in_the_header_even_when_saved_and_narrow() {
    // a filter saved by the last run comes back on launch
    let mut t = demo();
    keys(&mut t.app, "/anvil");
    press(&mut t.app, KeyCode::Enter);
    keys(&mut t.app, "F");
    let state = t.dir.path().join("ui.json");
    let ctx = admiralty::actions::Ctx { env: fixtures::demo_env(), mux: Box::new(TestMux::default()), live: false, exit_after_jump: false };
    let mut again = admiralty::app::App::new(ctx, Some(state), true);
    again.fixed_now = Some(fixtures::NOW);
    again.apply(fixtures::demo());
    for w in [200u16, 120, 80, 60, 50] {
        let top = status_bar(&mut again, w);
        assert!(top.contains("filtered:") || top.contains("FILTERED"), "{w}: no filter marker: {top}");
        assert!(top.contains("esc") && top.contains('F'), "{w}: the marker says how to clear it: {top}");
    }
    let top = status_bar(&mut again, 200);
    assert!(top.contains("filtered: \"anvil\", flagged (esc/F clears)"), "{top}");
}

#[test]
fn bug45_a_missing_or_absurd_age_shows_a_question_mark() {
    let mut b = fixtures::demo();
    for f in &mut b.snap.fleets {
        if let Some(s) = f.admiral.session.as_mut() {
            s.started_at = None;
            s.status_since = None;
        }
        for sq in &mut f.squadrons {
            if let Some(s) = sq.commodore.session.as_mut() {
                s.status_since = Some(fixtures::NOW + 1.0e9); // in the future: not believable
                s.started_at = None;
            }
        }
    }
    let mut t = fixture_app(b, false);
    let ls = lines(&draw(&mut t.app, 200, 60));
    for name in ["ADMIRAL   ", "COMMODORE "] {
        let l = ls.iter().find(|l| l.contains(name)).unwrap();
        let age = &l[l.find(name).unwrap()..];
        assert!(age.contains(" ? "), "{name}: AGE shows ?: {l}");
    }
    // no session at all: the cell stays empty
    tab(&mut t.app, "FORGE");
    let ls = lines(&draw(&mut t.app, 200, 60));
    let l = ls.iter().find(|l| l.contains("QUENCH")).unwrap();
    assert!(!l.contains(" ? "), "{l}");
}

// ------------------------------------------------------------------ fleet tabs

#[test]
fn a_tab_per_fleet_and_tab_keys_switch_them() {
    let mut t = demo();
    assert_eq!(t.app.tabs(), ["MAIN", "FORGE", "LAB"], "every stowaway of the demo sits in a fleet's folders");
    assert_eq!(t.app.tab.as_deref(), Some("MAIN"), "the first tab shows first");
    let ls = lines(&draw(&mut t.app, 200, 60));
    assert!(ls[0].contains("1 MAIN") && ls[0].contains("2 FORGE") && ls[0].contains("3 LAB"), "tab bar on top: {}", ls[0]);
    assert!(ls[0].contains("!2"), "MAIN's tab says two members need you: {}", ls[0]);
    assert!(ls[ls.len() - 2].contains("ADMIRALTY"), "the status bar sits right above the key bar: {}", ls[ls.len() - 2]);
    press(&mut t.app, KeyCode::Tab);
    assert_eq!(t.app.tab.as_deref(), Some("FORGE"));
    assert_eq!(t.app.current().unwrap().node.id, "F:FORGE", "the cursor starts at the tab's top");
    press(&mut t.app, KeyCode::Tab);
    press(&mut t.app, KeyCode::Tab);
    assert_eq!(t.app.tab.as_deref(), Some("MAIN"), "wraps");
    press(&mut t.app, KeyCode::BackTab);
    assert_eq!(t.app.tab.as_deref(), Some("LAB"));
    // alt (or ctrl) and a digit: that tab; a plain digit is a quick switch slot
    t.app.on_key(ratatui::crossterm::event::KeyEvent::new(KeyCode::Char('2'), ratatui::crossterm::event::KeyModifiers::ALT));
    assert_eq!(t.app.tab.as_deref(), Some("FORGE"));
    t.app.on_key(ratatui::crossterm::event::KeyEvent::new(KeyCode::Char('9'), ratatui::crossterm::event::KeyModifiers::ALT));
    assert_eq!(t.app.tab.as_deref(), Some("FORGE"), "no tab 9: nothing happens");
    keys(&mut t.app, "1");
    assert_eq!(t.app.tab.as_deref(), Some("FORGE"), "a plain digit no longer switches tabs");
    // a jump to a row on another tab (needs-you list, issue list) shows that tab
    assert!(t.app.goto_id("M:MAIN/KITS/PIPELINE"));
    assert_eq!(t.app.tab.as_deref(), Some("MAIN"));
}

#[test]
fn stowaways_show_on_their_fleets_tab_and_the_rest_on_unassigned() {
    let mut b = fixtures::demo();
    let mut loose = b.snap.stowaways[0].clone();
    loose.session_id = "dd44dd44-0000-4000-8000-000000000000".into();
    loose.name = "loose-run".into();
    loose.cwd = "/home/u/.claude-nimitz/scratch".into();
    b.snap.stowaways.push(loose);
    let mut t = fixture_app(b, false);
    assert_eq!(t.app.tabs(), ["MAIN", "FORGE", "LAB", admiralty::view::UNASSIGNED]);
    let stow = |t: &TestApp| -> Vec<String> { t.app.rows.iter().filter(|r| r.node.kind == Kind::Stowaway).map(|r| r.node.name.clone()).collect() };
    assert_eq!(stow(&t), ["one-off probe", "[KITS]-LEAD"], "MAIN: the ones in MAIN's folders");
    tab(&mut t.app, "FORGE");
    assert_eq!(stow(&t), ["scratch-run"]);
    tab(&mut t.app, admiralty::view::UNASSIGNED);
    assert_eq!(stow(&t), ["loose-run"], "under the nimitz home, in no fleet's folders");
    assert!(!t.app.rows.iter().any(|r| r.node.kind == Kind::FleetBand), "no fleet on the unassigned tab");
    let s = screen(&mut t.app, 200, 60);
    assert!(s.lines().next().unwrap().contains("4 unassigned"), "{}", s.lines().next().unwrap());
    assert!(s.contains("in no fleet's folders"), "the band says what the list is");
}

#[test]
fn a_name_search_spans_every_fleet() {
    let mut t = demo();
    keys(&mut t.app, "/anvil");
    press(&mut t.app, KeyCode::Enter);
    assert_eq!(t.app.tab.as_deref(), Some("MAIN"));
    assert!(t.app.rows.iter().any(|r| r.node.id == "M:FORGE/IRON/ANVIL"), "found on another fleet's tab");
    let s = screen(&mut t.app, 200, 60);
    assert!(s.lines().next().unwrap().contains("search: every fleet"), "{}", s.lines().next().unwrap());
    press(&mut t.app, KeyCode::Esc);
    assert!(!t.app.rows.iter().any(|r| r.node.id == "M:FORGE/IRON/ANVIL"), "cleared: the tab again");
}

#[test]
fn the_state_filter_hides_squadrons_on_a_fleet_tab() {
    // MAIN's tab holds squadrons in different states; `f` must hide the
    // squadrons whose state is unticked, not the whole fleet (or nothing)
    let mut t = demo();
    let snap = t.app.bundle.as_ref().unwrap().snap.clone();
    let main = snap.fleets.iter().find(|f| f.id.0 == "MAIN").unwrap();
    let states: Vec<(String, admiralty::view::FleetState)> =
        main.squadrons.iter().map(|sq| (format!("SQ:{}", sq.id.0), admiralty::view::FleetState::of_squadron(main, sq))).collect();
    let shown = |t: &TestApp| -> Vec<String> { t.app.rows.iter().filter(|r| r.node.kind == Kind::SquadronBand).map(|r| r.node.id.clone()).collect() };
    assert_eq!(shown(&t).len(), states.len(), "every squadron at first");
    // untick the state of the first squadron
    let (gone, state) = states[0].clone();
    let at = admiralty::view::FleetState::ALL.iter().position(|s| *s == state).unwrap();
    keys(&mut t.app, "f");
    for _ in 0..at {
        keys(&mut t.app, "j");
    }
    keys(&mut t.app, " ");
    press(&mut t.app, KeyCode::Esc);
    let now = shown(&t);
    assert!(!now.contains(&gone), "{gone} ({state:?}) is hidden: {now:?}");
    for (id, s) in &states {
        assert_eq!(now.contains(id), *s != state, "{id} ({s:?})");
    }
    assert!(t.app.rows.iter().any(|r| r.node.id == "F:MAIN"), "the fleet itself stays on its tab");
    assert!(t.app.rows.iter().any(|r| r.node.name.contains("hidden by the state filter")), "a note says what is hidden");
}

// ------------------------------------------------------------------ crew window

fn crew_of(id: &str, parent: Option<&str>, label: &str, running: bool, age_s: f64) -> nimitz_core::Crew {
    nimitz_core::Crew { agent_id: id.into(), parent_id: parent.map(String::from), label: label.into(), agent_type: Some("general-purpose".into()), description: Some(label.into()), teammate: false, running, failed: false, last_write: fixtures::NOW - age_s, workflow: None, workflow_name: None, phase: None }
}

/// The demo's BOLT, with crew of every age: running (sa-1, its child sa-2),
/// finished 10 min ago, finished 40 min ago (sa-3), finished 3 h ago, and a
/// 5 h old crew whose nested child still runs.
fn crew_world() -> (admiralty::data::Bundle, String) {
    let mut b = fixtures::demo();
    let mut id = String::new();
    for f in &mut b.snap.fleets {
        for sq in &mut f.squadrons {
            for m in &mut sq.ships {
                if m.crew.iter().any(|c| c.agent_id == "sa-1") {
                    m.crew.push(crew_of("recent", None, "recent review", false, 600.0));
                    m.crew.push(crew_of("old-a", None, "old audit", false, 3.0 * 3600.0));
                    m.crew.push(crew_of("old-b", None, "old parent", false, 5.0 * 3600.0));
                    m.crew.push(crew_of("old-b-kid", Some("old-b"), "kid still running", true, 10.0));
                    id = m.id.0.clone();
                }
            }
        }
    }
    assert!(!id.is_empty());
    (b, id)
}

/// A member's crew rows by what they do (DETAIL), its fold row by its name.
fn crew_rows(app: &admiralty::app::App, id: &str) -> Vec<String> {
    app.rows
        .iter()
        .filter(|r| r.node.id.starts_with(&format!("C:{id}:")) || r.node.id == format!("CF:{id}"))
        .map(|r| if r.node.id.starts_with("CF:") { r.node.name.clone() } else { r.node.detail.iter().map(|s| s.content.to_string()).collect() })
        .collect()
}

/// Running crew and crew finished within 30 min show; older finished crew
/// fold into one `+N done` row; a running child keeps its old parent in
/// view; the member's "N crew busy" counts every running crew.
#[test]
fn old_finished_crew_fold_into_one_row_and_running_children_keep_their_parent() {
    let (b, id) = crew_world();
    let mut t = fixture_app(b, false);
    goto(&mut t.app, &format!("M:{id}"));
    let rows = crew_rows(&t.app, &id);
    assert_eq!(rows, ["review the importer diff", "fix layout bug", "old parent", "recent review", "+2 done"], "{rows:?}");
    let parent = t.app.rows.iter().find(|r| r.node.id == format!("C:{id}:old-b")).unwrap();
    assert_eq!(parent.node.children.iter().map(|c| c.detail[0].content.to_string()).collect::<Vec<_>>(), ["kid still running"], "nested crew follow their parent");
    let member = t.app.rows.iter().find(|r| r.node.id == format!("M:{id}")).unwrap();
    assert!(member.node.detail.iter().any(|s| s.content.contains("3 crew busy")), "{:?}", member.node.detail);
    // z on the member opens the fold; z on a crew row inside it closes it again
    press(&mut t.app, KeyCode::Char('z'));
    let rows = crew_rows(&t.app, &id);
    assert!(rows.contains(&"old audit".to_string()) && rows.contains(&"summarize probe logs".to_string()), "{rows:?}");
    goto(&mut t.app, &format!("C:{id}:old-a"));
    press(&mut t.app, KeyCode::Char('z'));
    assert!(!crew_rows(&t.app, &id).contains(&"old audit".to_string()));
    assert_eq!(t.app.current().unwrap().node.id, format!("CF:{id}"), "the cursor moves to the fold row");
    // z on the fold row opens it again
    press(&mut t.app, KeyCode::Char('z'));
    assert!(crew_rows(&t.app, &id).contains(&"old audit".to_string()));
}

/// Crew and task rows follow the member rows: NAME who it is (the crew's own
/// name, else its agent type without a plugin prefix; a task's number and
/// owner), DETAIL what it does, STATUS a member glyph and word.
#[test]
fn crew_and_task_rows_name_who_and_say_what_in_member_glyphs() {
    use admiralty::view::{crew_work, Work};
    let (mut b, id) = crew_world();
    for f in &mut b.snap.fleets {
        for c in f.members_mut().flat_map(|m| m.crew.iter_mut()) {
            if c.agent_id == "tm-scribe" {
                c.running = false;
            }
        }
    }
    let mut t = fixture_app(b, false);
    let icons = t.app.icons;
    let row = |t: &TestApp, rid: &str| t.app.rows.iter().find(|r| r.node.id == rid).unwrap_or_else(|| panic!("{rid}")).node.clone();
    goto(&mut t.app, &format!("M:{id}"));
    let cells = |n: &admiralty::view::Node| (n.name.clone(), n.status.0.clone(), n.detail.iter().map(|s| s.content.to_string()).collect::<String>());
    let g = |w: Work| format!("{} {}", w.glyph(icons), w.word());
    assert_eq!(cells(&row(&t, &format!("C:{id}:sa-1"))), ("general-purpose".into(), g(Work::Busy), "fix layout bug".into()));
    assert_eq!(cells(&row(&t, &format!("C:{id}:sa-4"))), ("code-reviewer".into(), g(Work::Failed), "review the importer diff".into()), "a plugin's type, short; failed");
    assert_eq!(cells(&row(&t, &format!("CF:{id}"))).1, g(Work::Done));
    assert_eq!(cells(&row(&t, &format!("T:{id}:7"))), ("#7".into(), g(Work::Pending), "importer: parser edge cases".into()));
    // the commodore is folded: its tasks are its row's children
    let commodore = row(&t, "M:MAIN/ARGOS");
    let task = |tid: &str| commodore.children.iter().find(|n| n.id == tid).unwrap().clone();
    assert_eq!(cells(&task("T:MAIN/ARGOS:1")), ("#1 BOLT".into(), g(Work::Busy), "data importer".into()));
    assert_eq!(cells(&task("T:MAIN/ARGOS:2")).1, g(Work::Done));
    // a teammate keeps its own name, and between turns it is idle
    let admiral = row(&t, "M:MAIN");
    assert_eq!(cells(admiral.children.iter().find(|n| n.id == "C:MAIN:tm-scribe").unwrap()), ("minutes-scribe".into(), g(Work::Idle), "Take the minutes of the fleet review".into()));
    let c = nimitz_core::Crew { failed: true, running: true, ..crew_of("x", None, "x", true, 1.0) };
    assert_eq!(crew_work(&c), Work::Failed, "an API error is the last word");
    let untyped = nimitz_core::Crew { agent_type: Some(String::new()), ..crew_of("y", None, "look around", false, 1.0) };
    assert_eq!(admiralty::view::crew_name(&untyped), "look around", "an empty type: the label");
}

/// The fold's state is kept per member in the saved UI state.
#[test]
fn an_open_crew_fold_is_saved_and_loads_again() {
    let (b, id) = crew_world();
    let mut t = fixture_app(b.clone(), false);
    goto(&mut t.app, &format!("M:{id}"));
    press(&mut t.app, KeyCode::Char('z'));
    t.app.persist();
    let ctx = admiralty::actions::Ctx { env: fixtures::demo_env(), mux: Box::new(TestMux::default()), live: false, exit_after_jump: false };
    let mut again = admiralty::app::App::new(ctx, Some(t.dir.path().join("ui.json")), true);
    again.fixed_now = Some(fixtures::NOW);
    again.apply(b);
    assert!(crew_rows(&again, &id).contains(&"old audit".to_string()), "{:?}", crew_rows(&again, &id));
}

/// A state file a newer Admiralty wrote (its `format`), or one that does not
/// read, is left alone: not read, and never written over.
#[test]
fn a_newer_or_unreadable_ui_state_is_never_written_over() {
    let (b, id) = crew_world();
    let newer = r#"{"format": 4, "expanded": {}, "filter": "x", "fleet_states": [], "flagged_only": false, "show_stowaways": true, "future": 1}"#;
    for raw in [newer, "{not json"] {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("ui.json");
        std::fs::write(&p, raw).unwrap();
        let ctx = admiralty::actions::Ctx { env: fixtures::demo_env(), mux: Box::new(TestMux::default()), live: false, exit_after_jump: false };
        let mut app = admiralty::app::App::new(ctx, Some(p.clone()), true);
        app.fixed_now = Some(fixtures::NOW);
        app.apply(b.clone());
        goto(&mut app, &format!("M:{id}"));
        press(&mut app, KeyCode::Char('z'));
        app.persist();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), raw);
    }
}

/// A member with no crew older than the window has no fold: `z` folds and
/// unfolds the member itself, as `space` did before the finder.
#[test]
fn z_on_a_member_with_no_old_crew_folds_the_member() {
    let mut t = demo();
    let b = t.app.bundle.clone().unwrap();
    let id = b.snap.fleets.iter().flat_map(admiralty::view::fleet_members).find(|m| !m.crew.is_empty() && admiralty::view::folded_crew(&m.crew, fixtures::NOW, "") == 0).map(|m| m.id.0.clone()).expect("a member with only recent crew");
    goto(&mut t.app, &format!("M:{id}"));
    let open = t.app.current().unwrap().expanded;
    press(&mut t.app, KeyCode::Char('z'));
    assert!(!toast(&t.app).contains("no crew"), "{}", toast(&t.app));
    assert_eq!(t.app.current().unwrap().expanded, !open, "the member folds or unfolds");
    press(&mut t.app, KeyCode::Char('z'));
    assert_eq!(t.app.current().unwrap().expanded, open, "and back");
}

/// `z` on a collapsed member whose fold was open opens both again (it never
/// says the member has no old crew); ctrl-z is not `z`.
#[test]
fn z_on_a_collapsed_member_opens_it_with_its_fold() {
    let (b, id) = crew_world();
    let mut t = fixture_app(b, false);
    goto(&mut t.app, &format!("M:{id}"));
    press(&mut t.app, KeyCode::Char('z'));
    assert!(crew_rows(&t.app, &id).contains(&"old audit".to_string()));
    goto(&mut t.app, &format!("M:{id}"));
    press(&mut t.app, KeyCode::Char('h'));
    assert!(crew_rows(&t.app, &id).is_empty(), "collapsed");
    press(&mut t.app, KeyCode::Char('z'));
    assert!(!toast(&t.app).contains("no crew"), "{}", toast(&t.app));
    assert!(crew_rows(&t.app, &id).contains(&"old audit".to_string()), "{:?}", crew_rows(&t.app, &id));
    ctrl(&mut t.app, 'z');
    assert!(crew_rows(&t.app, &id).contains(&"old audit".to_string()), "ctrl-z does not toggle the fold");
}

/// A name filter that matches an old crew shows that crew outside the fold;
/// a crew whose last write is unknown folds, and the fold's age says `?`.
#[test]
fn a_filter_shows_the_old_crew_it_matches_and_unknown_ages_fold() {
    let (mut b, id) = crew_world();
    for f in &mut b.snap.fleets {
        for sq in &mut f.squadrons {
            for m in &mut sq.ships {
                if m.id.0 == id {
                    for c in &mut m.crew {
                        if c.agent_id == "sa-3" || c.agent_id == "old-a" {
                            c.last_write = 0.0;
                        }
                    }
                }
            }
        }
    }
    let mut t = fixture_app(b, false);
    goto(&mut t.app, &format!("M:{id}"));
    let fold = t.app.rows.iter().find(|r| r.node.id == format!("CF:{id}")).expect("the fold");
    assert_eq!((fold.node.name.as_str(), fold.node.age.as_str()), ("+2 done", "?"));
    keys(&mut t.app, "/old audit");
    press(&mut t.app, KeyCode::Enter);
    goto(&mut t.app, &format!("M:{id}"));
    let rows = crew_rows(&t.app, &id);
    assert!(rows.contains(&"old audit".to_string()) && rows.contains(&"+1 done".to_string()), "{rows:?}");
}

/// esc closes what is open, one thing at a time (a dialog, the detail
/// panel, the filter), and quits only when nothing is.
#[test]
fn esc_closes_what_is_open_then_quits() {
    let mut t = demo();
    keys(&mut t.app, "?");
    assert!(t.app.modal.is_some());
    assert!(press(&mut t.app, KeyCode::Esc).is_none() && t.app.modal.is_none(), "esc closes help");
    keys(&mut t.app, "x");
    assert!(press(&mut t.app, KeyCode::Esc).is_none() && t.app.modal.is_none(), "esc closes the actions menu and its detail");
    keys(&mut t.app, "/kits");
    assert!(press(&mut t.app, KeyCode::Esc).is_none(), "esc while typing the filter ends it");
    keys(&mut t.app, "/kits");
    press(&mut t.app, KeyCode::Enter);
    assert!(!t.app.filter.is_empty());
    assert!(press(&mut t.app, KeyCode::Esc).is_none() && t.app.filter.is_empty(), "esc clears the filter");
    assert!(matches!(press(&mut t.app, KeyCode::Esc), Some(Effect::Quit)), "with nothing open, esc quits");
}

/// While an action runs, esc does not quit (q still does), and the running
/// line says so; in a dialog, menu, form or message, esc closes it and
/// never quits.
#[test]
fn esc_never_quits_mid_action_or_from_a_dialog() {
    let mut t = demo();
    t.app.busy = Some("sweep FORGE".into());
    assert!(press(&mut t.app, KeyCode::Esc).is_none(), "busy: no quit");
    let foot = lines(&draw(&mut t.app, 120, 30)).pop().unwrap();
    assert!(foot.contains("esc waits") && foot.contains("sweep FORGE"), "{foot}");
    t.app.busy = None;
    for (k, what) in [('x', "the actions menu"), ('c', "the create menu"), ('m', "a message"), ('!', "needs you"), ('i', "issues"), ('?', "help")] {
        goto(&mut t.app, "M:MAIN/ARGOS");
        press(&mut t.app, KeyCode::Char(k));
        assert!(t.app.modal.is_some(), "{k} opens {what}");
        assert!(press(&mut t.app, KeyCode::Esc).is_none(), "{k}: esc closes, never quits");
        assert!(t.app.modal.is_none(), "{k}: closed");
    }
    // a form (c, then s: a new ship) and a confirm (a: start, top-down)
    goto(&mut t.app, "M:MAIN/ARGOS");
    keys(&mut t.app, "cs");
    assert!(matches!(t.app.modal, Some(Modal::Form(_))), "a form: {:?}", t.app.modal.as_ref().map(std::mem::discriminant));
    assert!(press(&mut t.app, KeyCode::Esc).is_none() && t.app.modal.is_none(), "esc cancels the form");
    goto(&mut t.app, "M:MAIN/KITS/DOCS");
    keys(&mut t.app, "a");
    assert!(matches!(t.app.modal, Some(Modal::Confirm(_))), "a confirm");
    assert!(press(&mut t.app, KeyCode::Esc).is_none() && t.app.modal.is_none(), "esc cancels the confirm");
}

/// A fleet whose config does not load: its error, in full, at the top of
/// the admiral's box (under its title), every line of it together.
#[test]
fn a_broken_fleets_error_stays_together_under_its_band() {
    let mut b = fixtures::demo();
    let f = &mut b.snap.fleets[0];
    let id = f.id.clone();
    f.issues.push(nimitz_core::Issue { code: "config.invalid".into(), severity: nimitz_core::Severity::Error, message: format!("{}/fleet.toml:3: expected `=`\nline two of the parser", id.0.to_lowercase()), fix: Some(format!("nimitz check {}", id.0)), id: Some(id.clone()) });
    let mut t = fixture_app(b, false);
    tab(&mut t.app, &id.0);
    let ls = lines(&draw(&mut t.app, 120, 60));
    let top = ls.iter().position(|l| is_bar(l) && l.contains(" MAIN ")).unwrap();
    let first = ls.iter().position(|l| l.contains("fleet.toml:3")).unwrap_or_else(|| panic!("the error:\n{}", ls.join("\n")));
    let adm = ls.iter().position(|l| l.starts_with('\u{2503}') && l.contains("ADMIRAL   ")).unwrap();
    assert_eq!(first, top + 1, "right under the bar:\n{}", ls.join("\n"));
    assert!(ls[first..adm].iter().all(|l| l.starts_with('\u{2503}') && l.chars().skip(1).any(|c| !c.is_whitespace() && c != '\u{2503}')), "the error's lines together, in the box:\n{}", ls[top..=adm].join("\n"));
}

/// With every squadron hidden by the state filter the note sits below the
/// admiral's box, not in it; with the admiral filtered out its box says so.
#[test]
fn the_admirals_box_with_everything_or_the_admiral_filtered() {
    let mut t = demo();
    for i in 0..t.app.fleet_states.len() {
        t.app.fleet_states[i] = false;
    }
    t.app.rebuild();
    let ls = lines(&draw(&mut t.app, 200, 60));
    let n = ls.iter().position(|l| l.contains("hidden by the state filter")).unwrap_or_else(|| panic!("{}", ls.join("\n")));
    assert!(!ls[n].starts_with('\u{2503}'), "outside the box: {}", ls[n]);
    let above = ls[..n].iter().rev().find(|l| !l.trim().is_empty()).unwrap();
    assert!(above.starts_with('\u{2517}'), "the admiral's box closed above it:\n{}", ls.join("\n"));
    // F: flagged only; MAIN's admiral has no issue and does not need you
    let mut t = demo();
    keys(&mut t.app, "F");
    let ls = lines(&draw(&mut t.app, 200, 60));
    assert!(!ls.iter().any(|l| l.starts_with('\u{2503}') && l.contains("ADMIRAL   ")), "F hides MAIN's admiral:\n{}", ls.join("\n"));
    let top = ls.iter().position(|l| is_bar(l) && l.contains(" MAIN ")).unwrap();
    assert!(ls[top + 1].contains("the admiral is hidden by the filters"), "{}", ls[top + 1]);
}

/// Inside its fleet's tab and its squadron's box a row names only its own
/// part; a search across fleets, the detail panel and a session running
/// under another name keep the full name.
#[test]
fn rows_name_only_their_own_part_inside_their_fleet_and_squadron() {
    let mut t = demo();
    let ls = lines(&draw(&mut t.app, 200, 60));
    for full in ["[MAIN]-ADMIRAL", "[MAIN.ARGOS]-COMMODORE", "[MAIN.ARGOS]-BOOM", "[MAIN.KITS]-PIPELINE"] {
        assert!(!ls.iter().any(|l| l.contains(full)), "no {full} in the rows:\n{}", ls.join("\n"));
    }
    for short in ["ADMIRAL   ", "COMMODORE ", "BOOM ", "PIPELINE "] {
        assert!(ls.iter().any(|l| l.contains(short)), "{short}");
    }
    // at 80 columns the names fit (no ellipsis on a member name)
    let ls = lines(&draw(&mut t.app, 80, 40));
    for name in ["COMMODORE", "BOLT", "BOOM", "INGEST", "DOCS", "PIPELINE"] {
        let l = ls.iter().find(|l| l.contains(name)).unwrap_or_else(|| panic!("{name}:\n{}", ls.join("\n")));
        assert!(!l.contains(&format!("{name}\u{2026}")), "{l}");
    }
    // a search across fleets: full names
    keys(&mut t.app, "/boom");
    press(&mut t.app, KeyCode::Enter);
    let ls = lines(&draw(&mut t.app, 200, 60));
    assert!(ls.iter().any(|l| l.contains("[MAIN.ARGOS]-BOOM")), "{}", ls.join("\n"));
    // at 80 columns a search cuts the full name from the left: the own part stays
    let ls = lines(&draw(&mut t.app, 80, 40));
    assert!(ls.iter().any(|l| l.contains("\u{2026}") && l.contains("]-BOOM")), "cut from the left:\n{}", ls.join("\n"));
    // a squadron-only match: full names, and n steps through them
    press(&mut t.app, KeyCode::Esc);
    keys(&mut t.app, "/argos");
    press(&mut t.app, KeyCode::Enter);
    let ls = lines(&draw(&mut t.app, 200, 60));
    assert!(ls.iter().any(|l| l.contains("[MAIN.ARGOS]-BOLT")), "{}", ls.join("\n"));
    keys(&mut t.app, "n");
    let first = t.app.current().unwrap().node.name.clone();
    keys(&mut t.app, "n");
    let second = t.app.current().unwrap().node.name.clone();
    assert!(first.starts_with("[MAIN.ARGOS]-") && second.starts_with("[MAIN.ARGOS]-") && first != second, "{first} {second}");
    // a drift under the member's own prefix shows its own part, drift and all
    press(&mut t.app, KeyCode::Esc);
    tab(&mut t.app, "FORGE");
    let ls = lines(&draw(&mut t.app, 80, 60));
    assert!(ls.iter().any(|l| l.contains("ANVIL-2") && !l.contains("[FORGE.IRON]")), "{}", ls.join("\n"));
}

/// A session named after a sibling (ANVIL's session called `[F.SQ]-HAMMER`)
/// keeps its full name: never a second HAMMER row that acts on ANVIL.
#[test]
fn a_session_named_after_a_sibling_keeps_its_full_name() {
    let mut b = fixtures::demo();
    for f in &mut b.snap.fleets {
        for sq in &mut f.squadrons {
            for m in sq.ships.iter_mut().filter(|m| m.id.0 == "MAIN/ARGOS/BOOM") {
                if let Some(s) = m.session.as_mut() {
                    s.name = "[MAIN.ARGOS]-BOLT".into();
                }
            }
        }
    }
    let mut t = fixture_app(b, false);
    let ls = lines(&draw(&mut t.app, 200, 60));
    assert_eq!(ls.iter().filter(|l| l.contains("[MAIN.ARGOS]-BOLT")).count(), 1, "{}", ls.join("\n"));
    let boom = t.app.rows.iter().find(|r| r.node.id == "M:MAIN/ARGOS/BOOM").unwrap();
    assert_eq!(boom.node.name, "[MAIN.ARGOS]-BOLT");
    // a name that only begins with the member's own (a sibling BOOMX could have it)
    let mut b = fixtures::demo();
    for f in &mut b.snap.fleets {
        for sq in &mut f.squadrons {
            for m in sq.ships.iter_mut().filter(|m| m.id.0 == "MAIN/ARGOS/BOOM") {
                if let Some(s) = m.session.as_mut() {
                    s.name = "[MAIN.ARGOS]-BOOMX".into();
                }
            }
        }
    }
    let t = fixture_app(b, false);
    let boom = t.app.rows.iter().find(|r| r.node.id == "M:MAIN/ARGOS/BOOM").unwrap();
    assert_eq!(boom.node.name, "[MAIN.ARGOS]-BOOMX", "no dash after its own name: full");
}

// ------------------------------------------------------------------ status motion

/// In the live loop the busy glyph spins, a crew's spinner is dimmer, the
/// needs-you chip breathes; nothing else on the screen moves, and no column
/// shifts. With the motion off (or outside the live loop) every frame is the same.
#[test]
fn status_motion_changes_only_the_status_cell() {
    let mut t = demo();
    let still = lines(&draw(&mut t.app, 200, 60));
    t.app.anim_live = true;
    let mut seen_spin = std::collections::HashSet::new();
    let mut fills = std::collections::HashSet::new();
    for f in 0..12u64 {
        t.app.anim_frame = f;
        let buf = draw(&mut t.app, 200, 60);
        let ls = lines(&buf);
        assert_eq!(ls.len(), still.len());
        for (a, b) in ls.iter().zip(still.iter()) {
            assert_eq!(a.chars().count(), b.chars().count(), "no column moves:\n{a}\n{b}");
        }
        let bolt = ls.iter().position(|l| l.contains("BOLT")).unwrap();
        let x = still[bolt].chars().position(|c| c == '*').unwrap();
        let glyph = ls[bolt].chars().nth(x).unwrap();
        assert!("|/=\\".contains(glyph), "busy spins (the icon set's frames): {}", ls[bolt]);
        seen_spin.insert(glyph);
        let kits = ls.iter().position(|l| l.contains("PIPELINE")).unwrap();
        let cx = ls[kits].find("needs you").unwrap();
        let cx = ls[kits][..cx].chars().count() as u16;
        fills.insert(format!("{:?}", buf[(cx, kits as u16)].bg));
        // everything but the status cells is the still picture
        for (y, (a, b)) in ls.iter().zip(still.iter()).enumerate() {
            if y != bolt && !a.contains("needs you") && !a.contains("busy") && !a.contains("running") {
                assert_eq!(a, b, "line {y} moved");
            }
        }
    }
    assert_eq!(seen_spin.len(), 4, "a spinner: {seen_spin:?}");
    assert!(fills.len() >= 3, "the needs-you chip breathes: {fills:?}");
    // off: `v`, saved; every frame the still picture
    keys(&mut t.app, "v");
    assert!(!t.app.anim && t.app.frame().is_none());
    t.app.anim_frame = 7;
    let off = lines(&draw(&mut t.app, 200, 60));
    assert_eq!(off[..off.len() - 1], still[..still.len() - 1], "(the footer has the toast)");
    t.app.persist();
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(t.dir.path().join("ui.json")).unwrap()).unwrap();
    assert_eq!(saved["anim"], false);
    // outside the live loop (tests, dump) nothing moves even when on
    keys(&mut t.app, "v");
    t.app.anim_live = false;
    t.app.anim_frame = 3;
    let off = lines(&draw(&mut t.app, 200, 60));
    assert_eq!(off[..off.len() - 1], still[..still.len() - 1]);
}

/// A squadron whose status gets worse pulses its bar once, then holds its colour.
#[test]
fn a_squadron_that_gets_worse_pulses_its_bar_once() {
    let mut b = fixtures::demo();
    let mut t = fixture_app(b.clone(), false);
    t.app.anim_live = true;
    t.app.anim_frame = 100;
    // ARGOS: a member now needs you
    for f in &mut b.snap.fleets {
        for sq in &mut f.squadrons {
            if sq.id.0 == "MAIN/ARGOS" {
                sq.ships[0].status = Status::NeedsYou;
            }
        }
    }
    t.app.apply(b);
    let row = t.app.rows.iter().find(|r| r.node.id == "SQ:MAIN/ARGOS").unwrap();
    assert_eq!(row.node.anim, admiralty::view::Anim::Flash(100));
    let fill = |t: &mut TestApp, f: u64| {
        t.app.anim_frame = f;
        let buf = draw(&mut t.app, 200, 60);
        let ls = lines(&buf);
        let y = ls.iter().position(|l| l.contains("ARGOS") && is_sq_bar(l)).unwrap();
        buf[(2, y as u16)].bg
    };
    assert_ne!(fill(&mut t, 105), mono::NEEDS, "mid-pulse: lighter");
    assert_eq!(fill(&mut t, 111), mono::NEEDS, "then it holds");
    // KITS did not change: no pulse
    assert!(t.app.rows.iter().find(|r| r.node.id == "SQ:MAIN/KITS").is_some_and(|r| r.node.anim == admiralty::view::Anim::None));
}

/// The pulse only for a squadron that gets a warning, an error or needs you
/// (idle to busy is just work), and never from the quick first look to the
/// first full one.
#[test]
fn a_bar_pulses_only_for_a_real_worsening() {
    let full = fixtures::demo();
    let mut quick = full.clone();
    quick.partial = true;
    for f in &mut quick.snap.fleets {
        for sq in &mut f.squadrons {
            for m in std::iter::once(&mut sq.commodore).chain(sq.ships.iter_mut()) {
                m.issues.clear();
            }
        }
    }
    let mut t = fixture_app(quick, false);
    t.app.anim_live = true;
    t.app.apply(full.clone());
    tab(&mut t.app, "FORGE");
    assert!(t.app.rows.iter().all(|r| !matches!(r.node.anim, admiralty::view::Anim::Flash(_))), "no pulse at start-up");
    // idle to busy on a quiet squadron (LAB/OPTICS, rank 0): no pulse
    let mut busy = full.clone();
    for f in &mut busy.snap.fleets {
        for sq in f.squadrons.iter_mut().filter(|q| q.id.0 == "LAB/OPTICS") {
            assert_eq!(admiralty::view::squadron_rank_of(sq), 0, "a quiet squadron");
            sq.ships[0].status = Status::Busy;
            sq.ships[0].issues.clear();
            assert_eq!(admiralty::view::squadron_rank_of(sq), 1, "now busy");
        }
    }
    t.app.apply(busy);
    tab(&mut t.app, "LAB");
    keys(&mut t.app, "l");
    assert!(t.app.rows.iter().all(|r| !matches!(r.node.anim, admiralty::view::Anim::Flash(_))), "work is no pulse");
}

/// Motion pauses under a dialog; with only a shell wait on screen the loop
/// redraws every fourth frame; `v` says so when the environment keeps it off.
#[test]
fn motion_steps_pause_and_the_env_switch() {
    let mut t = demo();
    t.app.anim_live = true;
    assert_eq!(t.app.motion_step(), Some(1));
    keys(&mut t.app, "?");
    assert_eq!(t.app.motion_step(), None, "a dialog: still");
    press(&mut t.app, KeyCode::Esc);
    for r in t.app.rows.iter_mut() {
        r.node.anim = if r.node.anim == admiralty::view::Anim::None { admiralty::view::Anim::None } else { admiralty::view::Anim::Dots };
    }
    assert_eq!(t.app.motion_step(), Some(4), "only a shell wait: every fourth frame");
    t.app.anim_env_off = true;
    t.app.anim = false;
    keys(&mut t.app, "v");
    assert!(toast(&t.app).contains("keeps it still"), "{}", toast(&t.app));
}

/// The dim glyph colour passes 3:1 (a non-text glyph) on the background and on
/// the cursor row; the word next to it keeps its own colour.
#[test]
fn the_dim_glyph_passes_contrast_and_the_word_keeps_its_colour() {
    use admiralty::theme::anim::BUSY_DIM;
    let lum = |c: ratatui::style::Color| {
        let ratatui::style::Color::Rgb(r, g, b) = c else { panic!() };
        let f = |v: u8| {
            let v = v as f64 / 255.0;
            if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b)
    };
    let ratio = |a, b| {
        let (x, y): (f64, f64) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    };
    assert!(ratio(BUSY_DIM, mono::BG) >= 3.0 && ratio(BUSY_DIM, mono::SEL) >= 3.0);
    let mut t = demo();
    t.app.anim_live = true;
    t.app.anim_frame = 2;
    let buf = draw(&mut t.app, 200, 60);
    let ls = lines(&buf);
    let y = ls.iter().position(|l| l.contains("fix layout bug")).unwrap();
    let x = ls[y].find("busy").unwrap();
    let x = ls[y][..x].chars().count() as u16;
    assert_eq!(buf[(x, y as u16)].fg, mono::BUSY, "the word keeps its colour");
    assert_eq!(buf[(x - 2, y as u16)].fg, BUSY_DIM, "the glyph is the dim one");
}

// ------------------------------------------------------------------ Herdr overlay (inset)

/// Herdr's plugin overlay sizes the terminal to the whole tab, then draws a
/// border inside it: the last 2 rows and 2 columns are never shown. With the
/// inset `watch.sh` sets, the status bar and the key bar sit above that edge,
/// and no row or box reaches into it.
#[test]
fn in_herdrs_overlay_the_status_and_key_bars_stay_in_view() {
    for (w, h) in [(160u16, 44u16), (120, 30), (80, 24), (80, 12)] {
        let mut t = demo();
        t.app.inset = (2, 2);
        let ls = lines(&draw(&mut t.app, w, h));
        let (rows, cols) = (h as usize - 2, w as usize - 2);
        assert!(ls[rows - 2].contains("ADMIRALTY"), "{w}x{h}: the status bar in view:\n{}", ls.join("\n"));
        assert!(ls[rows - 1].contains("15:42"), "{w}x{h}: the second status row in view: {}", ls[rows - 1]);
        assert!(ls[rows..].iter().all(|l| l.trim().is_empty()), "{w}x{h}: nothing under the border:\n{}", ls[rows..].join("\n"));
        assert!(ls.iter().all(|l| l.chars().skip(cols).all(|c| c == ' ')), "{w}x{h}: nothing under the right border");
    }
}

// ------------------------------------------------------------------ m, message

/// With no key row, `? keys` stays on screen at 80 columns and the panel
/// lists `m`, the way to message a lead.
#[test]
fn the_keys_hint_stays_at_80_columns_and_the_panel_has_m() {
    let mut t = demo();
    for w in [80u16, 100, 200] {
        let ls = lines(&draw(&mut t.app, w, 24));
        assert!(ls[22].contains("? keys"), "{w}: {}", ls[22]);
    }
    assert!(admiralty::app::help_keys().iter().any(|(k, d)| *k == "m" && d.contains("message")));
}

/// `m` on a lead row opens the message dialog and types into the lead's pane;
/// a ship gets it in its own pane.
#[test]
fn m_on_a_lead_row_sends_into_its_pane() {
    let mut t = fixture_app(fixtures::demo(), true);
    goto(&mut t.app, "M:MAIN/ARGOS");
    press(&mut t.app, KeyCode::Char('m'));
    assert!(matches!(t.app.modal, Some(Modal::Message { .. })), "the dialog: {}", toast(&t.app));
    keys(&mut t.app, "hello lead");
    press(&mut t.app, KeyCode::Enter);
    let calls = t.mux.calls.lock().unwrap().clone();
    assert!(calls.iter().any(|c| c.starts_with("type ") && c.contains("hello lead")), "{calls:?}");
    assert!(toast(&t.app).starts_with("Sent to"), "{}", toast(&t.app));
}

/// Where `m` cannot send, it says why and what to do.
#[test]
fn m_refusals_name_the_fix() {
    let mut t = fixture_app(fixtures::demo(), true);
    // a stopped ship: refused, with how to start it
    goto(&mut t.app, "M:MAIN/KITS/DOCS");
    press(&mut t.app, KeyCode::Char('m'));
    let why = toast(&t.app);
    assert!(why.contains("not running") && why.contains("a starts it"), "{why}");
    // a stowaway
    t.app.show_stowaways = true;
    t.app.rebuild();
    let i = t.app.rows.iter().position(|r| r.node.kind == Kind::Stowaway).expect("a stowaway row");
    t.app.cursor = i;
    press(&mut t.app, KeyCode::Char('m'));
    let why = toast(&t.app);
    assert!(why.contains("adopt") && why.contains("x then d"), "{why}");
}

/// The message box shows exactly what was typed, trailing and repeated spaces
/// included, the moment each key lands; the text sent is the same, minus
/// control characters and escape sequences.
#[test]
fn the_message_box_shows_and_sends_exactly_what_was_typed() {
    let mut t = fixture_app(fixtures::demo(), true);
    goto(&mut t.app, "M:MAIN/ARGOS");
    press(&mut t.app, KeyCode::Char('m'));
    // one key, one frame: the space is on screen before anything follows it
    keys(&mut t.app, "a ");
    let s = screen(&mut t.app, 120, 30);
    let line = s.lines().find(|l| l.contains("> a")).unwrap_or_else(|| panic!("{s}"));
    assert!(line.contains("> a \u{2588}"), "the trailing space shows at once: {line}");
    keys(&mut t.app, " b ");
    let s = screen(&mut t.app, 120, 30);
    assert!(s.contains("> a  b \u{2588}"), "repeated spaces stay:\n{s}");
    press(&mut t.app, KeyCode::Enter);
    let calls = t.mux.calls.lock().unwrap().clone();
    assert!(calls.iter().any(|c| c.ends_with(" a  b ")), "sent as typed: {calls:?}");
}

// ------------------------------------------------------------------ review follow-ups

/// A paste lands whole in the `m` box: its newlines become spaces (a newline
/// would submit the prompt early), nothing is sent, and nothing leaks into
/// the list as keys.
#[test]
fn a_multi_line_paste_stays_in_the_message_box() {
    let mut t = fixture_app(fixtures::demo(), true);
    goto(&mut t.app, "M:MAIN/ARGOS");
    press(&mut t.app, KeyCode::Char('m'));
    let cursor = t.app.cursor;
    assert!(t.app.on_paste("first line\nsecond line\r\nthird axd").is_none());
    let Some(Modal::Message { text, .. }) = &t.app.modal else { panic!("the box is still open: {:?}", t.app.modal.is_some()) };
    assert_eq!(text, "first line second line third axd");
    assert_eq!(t.app.cursor, cursor, "no key reached the list");
    assert!(t.mux.calls.lock().unwrap().iter().all(|c| !c.starts_with("type ")), "nothing sent");
    // in the list, with nothing open: a paste is no keystrokes either
    press(&mut t.app, KeyCode::Esc);
    let rows = t.app.rows.len();
    assert!(t.app.on_paste("ax\nd").is_none());
    assert!(t.app.modal.is_none() && t.app.rows.len() == rows && t.app.cursor == cursor);
    // in the filter: one line of text
    keys(&mut t.app, "/");
    t.app.on_paste("bs\nim");
    assert_eq!(t.app.filter, "bs im");
    // a lone CR (some terminals send a pasted line break as one) is a break too
    press(&mut t.app, KeyCode::Esc);
    press(&mut t.app, KeyCode::Esc);
    goto(&mut t.app, "M:MAIN/ARGOS");
    press(&mut t.app, KeyCode::Char('m'));
    t.app.on_paste("one\rtwo");
    let Some(Modal::Message { text, .. }) = &t.app.modal else { panic!("the box is open") };
    assert_eq!(text, "one two");
}

/// A paste into a form: a one-line field takes it as one line, a long field
/// keeps its lines (CRLF and a lone CR become \n), a fixed or choice field
/// takes nothing, and the form is checked as after a key.
#[test]
fn a_paste_into_a_form_keeps_long_lines_and_is_validated() {
    use admiralty::forms::Form;
    let mut f = Form::new_squadron("MAIN");
    f.focus = 1;
    f.paste("OPS\nTWO");
    assert_eq!(f.fields[1].value, "OPS TWO");
    f.focus = 2;
    f.paste("line one\r\nline two\rline three\nend");
    assert_eq!(f.fields[2].value, "line one\nline two\nline three\nend");
    f.focus = 0;
    f.paste("X");
    assert_eq!(f.fields[0].value, "MAIN", "a fixed field takes nothing");

    let mut t = demo();
    keys(&mut t.app, "c");
    keys(&mut t.app, "f");
    t.app.on_paste("lab2");
    let Some(Modal::Form(f)) = &t.app.modal else { panic!() };
    assert_eq!(f.fields[0].value, "lab2");
    assert!(f.fields[0].error.as_deref().is_some_and(|e| e.contains("UPPERCASE")), "checked without a key");
}

/// A dialog that is not for text ignores a paste: a pasted "y" never confirms.
#[test]
fn a_paste_into_a_confirm_dialog_does_nothing() {
    let mut t = demo();
    goto(&mut t.app, "M:MAIN/KITS/DOCS");
    keys(&mut t.app, "a");
    assert!(matches!(t.app.modal, Some(Modal::Confirm(_))));
    assert!(t.app.on_paste("y\n").is_none());
    assert!(matches!(t.app.modal, Some(Modal::Confirm(_))), "still asking");
    assert!(t.mux.calls.lock().unwrap().iter().all(|c| !c.starts_with("type ")));
}

/// $EDITOR inside Herdr's overlay sees the terminal minus the inset, so its
/// last lines (vim's command line, nano's help) are in view.
#[test]
fn the_editor_sees_the_terminal_minus_the_inset() {
    use admiralty::run::editor_size;
    assert_eq!(editor_size((44, 134), (2, 2)), (42, 132));
    assert_eq!(editor_size((44, 134), (0, 0)), (44, 134));
    assert_eq!(editor_size((2, 3), (2, 2)), (1, 1), "never below one cell");
}

/// The animation tick runs only while an animated cell is on screen: rows
/// scrolled off, or a screen with no moving row in view, keep it idle.
#[test]
fn the_tick_runs_only_for_animated_cells_in_view() {
    let mut t = demo();
    t.app.anim_live = true;
    draw(&mut t.app, 200, 60);
    assert_eq!(t.app.motion_step(), Some(1), "spinners in view");
    // a screen so short that only the admiral's box shows: its crew spins
    // (in view); scroll to a quiet stretch with nothing moving
    tab(&mut t.app, "MAIN");
    keys(&mut t.app, "G");
    draw(&mut t.app, 200, 7);
    let shown: Vec<String> = lines(&draw(&mut t.app, 200, 7));
    // the list's lines only (not the tab bar, the header, the status and key bars)
    let list = &shown[2..shown.len() - 2];
    let moving_in_view = list.iter().any(|l| l.contains("busy") || l.contains("running") || l.contains("needs you"));
    assert_eq!(t.app.motion_step().is_some(), moving_in_view, "tick iff a moving cell shows:\n{}", shown.join("\n"));
    assert!(!moving_in_view, "this view shows nothing moving (the stowaways):\n{}", shown.join("\n"));
    assert_eq!(t.app.motion_step(), None, "spinners scrolled off: no tick");
}

/// `admiralty dump`: the list, or (`--height`, `--detail`) the whole screen
/// with a row selected and its detail panel open; `--ansi` with its colours.
#[test]
fn dump_renders_the_list_or_the_screen_plain_or_in_colour() {
    let run = |args: &[&str]| {
        let o = std::process::Command::new(env!("CARGO_BIN_EXE_admiralty")).args(args).env("ADMIRALTY_ICONS", "ascii").output().unwrap();
        assert!(o.status.success(), "{args:?}: {}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8_lossy(&o.stdout).into_owned()
    };
    let list = run(&["dump", "--demo", "--width", "80"]);
    assert!(list.contains("BOLT") && !list.contains('\u{1b}'), "{list}");
    let colour = run(&["dump", "--demo", "--width", "80", "--ansi"]);
    assert!(colour.contains("\u{1b}[0;38;2;") && colour.contains("BOLT"), "{colour}");
    for w in ["80", "120"] {
        let d = run(&["dump", "--demo", "--width", w, "--height", "70", "--select", "MAIN/ARGOS/BOLT", "--detail"]);
        assert_eq!(d.lines().count(), 70);
        assert!(d.contains("detail") && d.contains("SESSION"), "{w}:\n{d}");
        let a = run(&["dump", "--demo", "--width", w, "--height", "70", "--select", "MAIN/ARGOS/BOLT", "--detail", "--ansi"]);
        assert!(a.contains("\u{1b}[") && a.contains("SESSION"));
    }
}

/// The second status row names the nimitz Admiralty runs: its version alone
/// when it is Admiralty's own, both and flagged (a warning) when they differ;
/// `…` (muted, nothing claimed) until it is read; the demo shows its own.
#[test]
fn the_status_row_shows_the_nimitz_version_and_flags_a_mismatch() {
    let mut t = fixture_app(fixtures::demo(), true);
    let ours = env!("CARGO_PKG_VERSION");
    // the last row, under the ADMIRALTY one
    let top = |t: &mut common::TestApp| screen(&mut t.app, 240, 40).lines().last().unwrap_or("").to_string();
    let l = top(&mut t);
    assert!(l.starts_with(" Nimitz: \u{2026}  ") && !l.contains("mismatch"), "not read yet: nothing claimed: {l}");
    let mut d = demo();
    let l = screen(&mut d.app, 240, 40).lines().last().unwrap_or("").to_string();
    assert!(l.starts_with(&format!(" Nimitz: v{ours}  ")), "the demo shows its own release: {l}");
    *t.app.nimitz_version.lock().unwrap() = Some("?".to_string());
    let l = top(&mut t);
    assert!(l.starts_with(" Nimitz: ?  ") && !l.contains("mismatch"), "the read failed: {l}");
    let buf = draw(&mut t.app, 240, 40);
    assert_eq!(buf[(1, 39)].fg, admiralty::theme::mono::WARN, "an unknown nimitz is a warning");
    *t.app.nimitz_version.lock().unwrap() = Some(ours.to_string());
    let l = top(&mut t);
    assert!(l.starts_with(&format!(" Nimitz: v{ours}  ")) && !l.contains("mismatch"), "{l}");
    *t.app.nimitz_version.lock().unwrap() = Some("0.0.1".to_string());
    let l = top(&mut t);
    assert!(l.starts_with(&format!(" Nimitz: v0.0.1 (admiralty v{ours}, mismatch)  ")), "{l}");
    let buf = draw(&mut t.app, 240, 40);
    let y = 39u16;
    let x = l.find("Nimitz").map(|i| l[..i].chars().count()).unwrap() as u16;
    assert_eq!(buf[(x, y)].fg, admiralty::theme::mono::WARN, "styled as a warning");
}

/// A member's DETAIL cell, with no issue, question or running crew: its
/// topic (what the job is doing), never the first reason (that stays in `w`).
#[test]
fn the_detail_cell_shows_the_topic_and_never_a_reason() {
    let mut t = demo();
    let ls = lines(&draw(&mut t.app, 200, 60));
    let ingest = ls.iter().find(|l| l.contains("INGEST")).unwrap_or_else(|| panic!("{}", ls.join("\n")));
    assert!(ingest.contains("Indexing the October log batch") && !ingest.contains("session file"), "{ingest}");
    let boom = ls.iter().find(|l| l.contains("BOOM")).unwrap();
    assert!(boom.contains("Committed 3f9a2c1") && !boom.contains("status idle"), "{boom}");
    // no topic: the cell stays empty
    let docs = ls.iter().find(|l| l.contains("DOCS")).unwrap();
    assert!(!docs.contains("job row completed"), "{docs}");
    // a status nobody knows keeps its reason: never an empty cell
    let mut b = fixtures::demo();
    for f in b.snap.fleets.iter_mut() {
        for m in f.members_mut().filter(|m| m.status == Status::Unknown) {
            m.issues.clear();
        }
    }
    let mut u = fixture_app(b, false);
    tab(&mut u.app, "FORGE");
    let ls = lines(&draw(&mut u.app, 200, 60));
    let hammer = ls.iter().find(|l| l.contains("HAMMER")).unwrap();
    assert!(hammer.contains("registry's current session id has no job row"), "{hammer}");
}

/// 0.7.8: in each picker (`space`, `!`, `i`), ctrl-o jumps to the selected
/// member's pane by the path enter on its row takes (focus its pane; a member
/// with none: `nimitz open`, confirmed), live and demo alike; enter still only
/// puts the cursor on the row, and esc still closes.
#[test]
fn ctrl_o_in_each_picker_does_what_enter_on_the_row_does() {
    // what a key left: the mux calls, the toast, the dialog open
    fn outcome(t: &TestApp) -> (Vec<String>, String, String) {
        let modal = match &t.app.modal {
            Some(Modal::Confirm(p)) => format!("confirm {}", p.command),
            Some(_) => "other".into(),
            None => String::new(),
        };
        (t.mux.calls.lock().unwrap().clone(), toast(&t.app), modal)
    }
    // the reference: enter on the member's own row
    let row_enter = |row: &str, live: bool| {
        let mut t = fixture_app(fixtures::demo(), live);
        let id = row.strip_prefix("M:").map(|i| Id(i.to_string()));
        assert!(t.app.land(row, id.as_ref()), "{row}");
        press(&mut t.app, KeyCode::Enter);
        outcome(&t)
    };
    // open a picker, select the entry for `row`, press `key`
    let pick = |picker: &str, row: &str, live: bool, key: Option<char>| {
        let mut t = fixture_app(fixtures::demo(), live);
        // every row, panes or not (the finder's toggles off)
        t.app.finder = admiralty::finder::Toggles::all();
        match picker {
            "space" => {
                press(&mut t.app, KeyCode::Char(' '));
                let Some(Modal::Finder(f)) = t.app.modal.as_mut() else { panic!() };
                f.push(row.strip_prefix("M:").unwrap());
                assert_eq!(f.selected().map(|c| c.row_id.as_str()), Some(row));
            }
            "!" => {
                let items = t.app.needs();
                let sel = items.iter().position(|i| i.row_id == row).unwrap_or_else(|| panic!("{row} needs you"));
                t.app.modal = Some(Modal::Needs { items, sel });
            }
            _ => {
                let id = row.strip_prefix("M:").unwrap();
                let sel = t.app.issues().iter().position(|i| i.id.as_ref().is_some_and(|x| x.0 == id)).unwrap_or_else(|| panic!("{row} has an issue"));
                t.app.modal = Some(Modal::Issues { sel });
            }
        }
        let before = outcome(&t);
        match key {
            Some(c) => ctrl(&mut t.app, c),
            None => press(&mut t.app, KeyCode::Enter),
        };
        let cursor = t.app.current().map(|r| r.node.id.clone()).unwrap_or_default();
        (before, outcome(&t), cursor)
    };
    for live in [false, true] {
        for (picker, row) in [("space", "M:MAIN/KITS/PIPELINE"), ("space", "M:FORGE/IRON/QUENCH"), ("!", "M:MAIN/KITS/PIPELINE"), ("i", "M:FORGE"), ("i", "M:FORGE/IRON/QUENCH")] {
            let want = row_enter(row, live);
            assert!(want != (vec![], String::new(), String::new()), "{picker} {row}: enter on the row does something");
            let (_, got, cursor) = pick(picker, row, live, Some('o'));
            assert_eq!(got, want, "{picker} {row} live={live}: ctrl-o is the row's enter");
            assert_eq!(cursor, row);
            // enter: only the row, nothing jumps
            let (before, after, cursor) = pick(picker, row, live, None);
            assert_eq!(cursor, row, "{picker}: enter goes to the row");
            assert_eq!((after.0, after.2.as_str()), (before.0, ""), "{picker} {row}: enter jumps nowhere");
        }
    }
    // a member whose row folds on enter (it has crew, no pane): ctrl-o still
    // goes for its pane, never folds
    let (_, got, cursor) = pick("space", "M:FORGE/IRON/ANVIL", false, Some('o'));
    assert_eq!(cursor, "M:FORGE/IRON/ANVIL");
    assert!(got.1.contains("No pane to jump to"), "{got:?}");
    // esc closes each picker as before
    let mut t = demo();
    for k in [' ', '!', 'i'] {
        press(&mut t.app, KeyCode::Char(k));
        assert!(t.app.modal.is_some());
        press(&mut t.app, KeyCode::Esc);
        assert!(t.app.modal.is_none(), "{k}: esc closes it");
    }
    // the footers and the help say so
    for k in [' ', '!', 'i'] {
        press(&mut t.app, KeyCode::Char(k));
        assert!(screen(&mut t.app, 200, 50).contains("ctrl-o pane"), "{k}: its footer names ctrl-o");
        press(&mut t.app, KeyCode::Esc);
    }
    for k in ["space", "!", "i"] {
        assert!(admiralty::app::help_keys().iter().any(|(h, d)| *h == k && d.contains("ctrl-o")), "help: {k}");
    }
}

/// #12: `A` never wakes a STOPPED stowaway by its attach (it would run
/// unchecked): refused, with the way through (adopt, then start); a LIVE
/// stowaway is only attached, as before.
#[test]
fn a_stopped_stowaway_is_not_woken_by_attach() {
    let t = demo();
    let b = fixtures::demo();
    let open = |sid: &str| admiralty::actions::prepare(&t.app.ctx, b.mux_caps, &b.snap, &admiralty::actions::Target::Stowaway(sid.into()), admiralty::actions::Act::Open, None);
    let sid_of = |short: &str| b.snap.stowaways.iter().find(|s| s.short_id.as_deref() == Some(short)).unwrap().session_id.clone();
    let e = open(&sid_of("ef22ef22")).unwrap_err();
    assert!(e.contains("not running") && e.contains("nimitz adopt ef22ef22 <id>") && e.contains("nimitz start <id>"), "{e}");
    assert!(open(&sid_of("ee11ee11")).is_ok(), "a live stowaway is only attached");
}

/// `m` shows what the member last wrote, read from its transcript, above the
/// box. It opens at the end of a long output with a scrollbar beside it;
/// arrows and PgUp/PgDn scroll, letters still go to the box, at 80 and 120.
#[test]
fn the_message_panel_shows_the_last_output_and_scrolls() {
    let mut t = fixture_app(fixtures::demo(), true);
    goto(&mut t.app, "M:MAIN/ARGOS");
    let (sid, cwd) = {
        let b = fixtures::demo();
        let m = actions::find_member(&b.snap, &Id("MAIN/ARGOS".into())).unwrap().session.clone().unwrap();
        (m.session_id, m.cwd)
    };
    let dir = t.dir.path().join("claude/projects/p");
    std::fs::create_dir_all(&dir).unwrap();
    t.app.ctx.env.claude_home = t.dir.path().join("claude");
    let said: String = (1..=200).map(|i| format!("output line {i}\n")).collect::<String>() + "\u{1b}[31mthe end\u{1b}[0m";
    let line = serde_json::json!({"type": "assistant", "uuid": "u1", "cwd": cwd, "message": {"content": [{"type": "text", "text": said}]}});
    std::fs::write(dir.join(format!("{sid}.jsonl")), format!("{line}\n")).unwrap();
    press(&mut t.app, KeyCode::Char('m'));
    assert!(matches!(&t.app.modal, Some(Modal::Message { output: Some(_), .. })), "{}", toast(&t.app));
    for (w, h) in [(80u16, 24u16), (120, 40)] {
        let s = screen(&mut t.app, w, h);
        assert!(s.contains("the end") && !s.contains("[31m") && !s.contains("output line 1 "), "it opens at the end:\n{s}");
        assert!(s.contains('\u{2588}') && s.contains("PgUp/PgDn"), "{s}");
    }
    // the scrollbar: the panel's last column inside its border
    let ls = lines(&draw(&mut t.app, 80, 24));
    let thumb = ls.iter().filter(|l| l.chars().nth(76) == Some('\u{2588}')).count();
    assert!(thumb >= 1, "a scrollbar thumb:\n{}", ls.join("\n"));
    press(&mut t.app, KeyCode::Home);
    let top = screen(&mut t.app, 80, 24);
    assert!(top.contains("output line 1 ") && !top.contains("the end"), "{top}");
    press(&mut t.app, KeyCode::Up);
    assert_eq!(screen(&mut t.app, 80, 24), top, "the top stops");
    press(&mut t.app, KeyCode::Down);
    assert!(!screen(&mut t.app, 80, 24).contains("output line 1 "), "a row down");
    press(&mut t.app, KeyCode::End);
    assert!(screen(&mut t.app, 80, 24).contains("the end"));
    keys(&mut t.app, "go on");
    assert!(matches!(&t.app.modal, Some(Modal::Message { text, .. }) if text == "go on"), "letters go to the box");
    press(&mut t.app, KeyCode::Enter);
    assert!(t.app.modal.is_none(), "sent");
}

/// The `m` and `x` panels are as tall as what they show, in the middle of the
/// view; only when that does not fit do they stop at the margin and scroll.
#[test]
fn the_panels_fit_their_content_and_grow_from_the_middle() {
    // a panel's rows: from its title to the first bottom corner in that column
    let box_rows = |ls: &[String], title: &str| {
        let top = ls.iter().position(|l| l.contains(title)).unwrap_or_else(|| panic!("{title}:\n{}", ls.join("\n")));
        let x = ls[top][..ls[top].find(title).unwrap()].chars().count();
        (top, (top..ls.len()).find(|y| ls[*y].chars().nth(x) == Some('\u{2517}')).unwrap())
    };
    let open = |output: String| {
        let mut t = fixture_app(fixtures::demo(), true);
        goto(&mut t.app, "M:MAIN/ARGOS");
        press(&mut t.app, KeyCode::Char('m'));
        if let Some(Modal::Message { output: o, .. }) = &mut t.app.modal {
            *o = Some(output);
        }
        t
    };
    let (tall, cols) = (40usize, 120u16);
    let long: String = (1..=300).map(|i| format!("row {i}\n")).collect();
    let (short_top, short_end) = box_rows(&lines(&draw(&mut open("one line".into()).app, cols, tall as u16)), "\u{250f} message ");
    let (mid_top, mid_end) = box_rows(&lines(&draw(&mut open("a\nb\nc\nd\ne\nf".into()).app, cols, tall as u16)), "\u{250f} message ");
    let mut t = open(long);
    let ls = lines(&draw(&mut t.app, cols, tall as u16));
    assert!(short_end - short_top < 12, "as tall as its content: {short_top}..{short_end}");
    assert_eq!(mid_end - mid_top, short_end - short_top + 5, "five more rows");
    assert!(mid_top < short_top && mid_end > short_end, "it grows both ways");
    // the middle of the body: the tabs above it, two status rows under it
    assert!((short_top + short_end).abs_diff(tall - 2) <= 2, "in the middle: {short_top}..{short_end}");
    let inside: Vec<&String> = ls.iter().filter(|l| l.contains("row ")).collect();
    assert!(inside.len() > 20 && ls.iter().any(|l| l.chars().nth(109) == Some('\u{2588}')), "long, it stops at the margin and scrolls:\n{}", ls.join("\n"));
    // `x`: the menu and the detail together, in the middle, in the view
    let mut t = demo();
    goto(&mut t.app, "M:MAIN/ARGOS");
    press(&mut t.app, KeyCode::Char('x'));
    let ls = lines(&draw(&mut t.app, 120, 60));
    let (top, _) = box_rows(&ls, "\u{250f} actions: ");
    let (_, end) = box_rows(&ls, "\u{250f} detail ");
    assert!(end - top < 45 && (top + end).abs_diff(60) <= 4, "as tall as its content, in the middle: {top}..{end}\n{}", ls.join("\n"));
}

/// Every popup has one of the three widths, inside the margin, at any window;
/// its keys are its last line.
#[test]
fn the_popups_share_their_widths() {
    let width = |t: &mut TestApp, w: u16, title: &str| {
        let ls = lines(&draw(&mut t.app, w, 50));
        let l = ls.iter().find(|l| l.contains(title)).unwrap_or_else(|| panic!("{title} at {w}:\n{}", ls.join("\n")));
        let c: Vec<char> = l.chars().collect();
        let from = l[..l.find(title).unwrap()].chars().count();
        (from..c.len()).find(|x| c[*x] == '\u{2513}').map(|x| x + 1 - from).unwrap()
    };
    for (key, title, wide) in [("?", "\u{250f} keys ", 100), ("i", "\u{250f} issues", 160), ("c", "\u{250f} create", 100)] {
        let mut t = demo();
        keys(&mut t.app, key);
        assert_eq!(width(&mut t, 200, title), wide, "{title}");
        assert_eq!(width(&mut t, 80, title), 74, "{title} at 80 keeps the margin");
    }
    let mut t = demo();
    keys(&mut t.app, "?");
    let ls = lines(&draw(&mut t.app, 120, 30));
    let at = ls.iter().rposition(|l| l.contains("? or esc close")).unwrap();
    assert!(ls[at + 1].contains('\u{2517}'), "the keys are the last line:\n{}", ls.join("\n"));
}

/// Review of 0.7.19: in the confirm panel a control key never runs or closes:
/// `ctrl-y` scrolls in every panel, it must not run a stop or an rm.
#[test]
fn a_control_key_never_runs_a_plan() {
    let mut t = fixture_app(fixtures::demo(), true);
    goto(&mut t.app, "M:MAIN/ARGOS/BOOM");
    keys(&mut t.app, "x");
    press(&mut t.app, KeyCode::Char('s'));
    assert!(matches!(t.app.modal, Some(Modal::Confirm(_))), "{}", toast(&t.app));
    assert!(ctrl(&mut t.app, 'y').is_none(), "ctrl-y scrolls, it does not run");
    assert!(matches!(t.app.modal, Some(Modal::Confirm(_))), "still asking");
    ctrl(&mut t.app, 'n');
    assert!(matches!(t.app.modal, Some(Modal::Confirm(_))), "ctrl-n does not close it");
    assert!(matches!(press(&mut t.app, KeyCode::Char('y')), Some(Effect::Run(_))), "y runs");
}

/// A popup too long for the window keeps its keys and shows the selection.
#[test]
fn long_popups_keep_their_keys_and_their_selection() {
    let mut t = demo();
    let items: Vec<admiralty::app::NeedItem> =
        (0..30).map(|i| admiralty::app::NeedItem { row_id: format!("M:X{i}"), name: format!("member-{i}"), age: "1m".into(), text: "a question".into() }).collect();
    t.app.modal = Some(Modal::Needs { items, sel: 25 });
    let s = screen(&mut t.app, 80, 24);
    assert!(s.contains("member-25") && s.contains("esc back") && !s.contains("member-0 "), "{s}");
}

/// The end of a long detail can be reached, whatever the wrapping.
#[test]
fn the_end_of_the_detail_is_reachable() {
    for (w, h) in [(120u16, 20u16), (120, 24), (128, 24), (80, 24)] {
        let mut t = demo();
        goto(&mut t.app, "M:MAIN");
        keys(&mut t.app, "x");
        lines(&draw(&mut t.app, w, h));
        for _ in 0..60 {
            ctrl(&mut t.app, 'e');
            draw(&mut t.app, w, h);
        }
        let s = screen(&mut t.app, w, h);
        assert!(s.contains("on the row"), "{w}x{h}:\n{s}");
    }
}

/// One word as long as a whole output is cut in one pass, and the panel wraps
/// it once, not on every draw.
#[test]
fn a_huge_word_does_not_hold_the_panel_up() {
    let mut t = fixture_app(fixtures::demo(), true);
    goto(&mut t.app, "M:MAIN/ARGOS");
    press(&mut t.app, KeyCode::Char('m'));
    if let Some(Modal::Message { output, .. }) = &mut t.app.modal {
        *output = Some("x".repeat(256 * 1024));
    }
    let from = std::time::Instant::now();
    for _ in 0..50 {
        draw(&mut t.app, 80, 24);
    }
    // generous: a parallel test run shares the machine (the quadratic wrap took minutes)
    assert!(from.elapsed() < std::time::Duration::from_secs(10), "{:?}", from.elapsed());
}

/// Review of 0.7.19: another member's output is never shown from the wrapped
/// rows of the last one, even at the same length and address.
#[test]
fn the_output_rows_belong_to_their_text() {
    let mut t = fixture_app(fixtures::demo(), true);
    goto(&mut t.app, "M:MAIN/ARGOS");
    press(&mut t.app, KeyCode::Char('m'));
    for text in ["first output", "other output"] {
        if let Some(Modal::Message { output, .. }) = &mut t.app.modal {
            *output = Some(text.to_string());
        }
        assert!(screen(&mut t.app, 120, 40).contains(text), "{text}");
    }
}

/// Emoji sequences are wider than their chars: they wrap, in the width, and end.
#[test]
fn emoji_sequences_wrap_and_end() {
    use admiralty::frames::wrap;
    use ratatui::text::Span;
    for text in ["\u{26a0}\u{fe0f}".repeat(40) + " tail", "\u{26a0}\u{fe0f}".repeat(40), "\u{1f468}\u{200d}\u{1f4bb}".repeat(50)] {
        for w in [76usize, 20, 8] {
            let ls = wrap(vec![Span::raw(text.clone())], w, 0);
            let widths: Vec<usize> = ls.iter().map(|l| unicode_width::UnicodeWidthStr::width(admiralty::render::plain(l).trim_end())).collect();
            assert!(widths.iter().all(|x| *x <= w), "{w}: {widths:?}");
        }
    }
}

/// A long form's end shows: what core says, past the fields, by PgDn.
#[test]
fn a_long_forms_end_is_reachable() {
    let mut t = demo();
    goto(&mut t.app, "M:MAIN/ARGOS");
    keys(&mut t.app, "c");
    press(&mut t.app, KeyCode::Char('s'));
    assert!(matches!(t.app.modal, Some(Modal::Form(_))), "{}", toast(&t.app));
    let top = screen(&mut t.app, 80, 16);
    assert!(top.contains("PgUp/PgDn more"), "{top}");
    for _ in 0..20 {
        press(&mut t.app, KeyCode::PageDown);
        draw(&mut t.app, 80, 16);
    }
    let end = screen(&mut t.app, 80, 16);
    assert_ne!(top, end, "it moved");
    assert!(end.contains("command") || end.contains("CORE SAYS NO"), "{end}");
}

fn alt(a: &mut admiralty::app::App, c: char) {
    a.on_key(ratatui::crossterm::event::KeyEvent::new(KeyCode::Char(c), ratatui::crossterm::event::KeyModifiers::ALT));
}

#[test]
fn hash_then_a_digit_marks_moves_and_clears_a_quick_slot() {
    let mut t = demo();
    let slot = |a: &admiralty::app::App, i: usize| a.quick[i].as_ref().map(|id| id.0.clone());
    assert!(t.app.goto_id("M:MAIN/ARGOS/BOLT"));
    keys(&mut t.app, "#3");
    assert_eq!(slot(&t.app, 2).as_deref(), Some("MAIN/ARGOS/BOLT"));
    // the same member again: it moves; a taken slot is replaced
    keys(&mut t.app, "#0");
    assert!(t.app.quick[2].is_none());
    assert_eq!(slot(&t.app, 9).as_deref(), Some("MAIN/ARGOS/BOLT"));
    assert!(t.app.goto_id("M:MAIN/ARGOS/BOOM"));
    keys(&mut t.app, "#0");
    assert_eq!(slot(&t.app, 9).as_deref(), Some("MAIN/ARGOS/BOOM"));
    // backspace takes it out; any other key cancels and does nothing else
    keys(&mut t.app, "#");
    press(&mut t.app, KeyCode::Backspace);
    assert!(t.app.quick.iter().all(Option::is_none));
    keys(&mut t.app, "#");
    press(&mut t.app, KeyCode::Esc);
    assert!(t.app.marking.is_none() && t.app.modal.is_none());
    // while marking, alt-2 is a tab switch, not slot 2
    keys(&mut t.app, "#");
    alt(&mut t.app, '2');
    assert!(t.app.quick.iter().all(Option::is_none));
}

#[test]
fn the_quick_list_shows_once_a_slot_is_filled_and_the_screen_is_wide() {
    let mut t = demo();
    assert!(!screen(&mut t.app, 200, 40).contains(" quick "), "no slot filled: no list");
    assert!(t.app.goto_id("M:MAIN/ARGOS/BOLT"));
    keys(&mut t.app, "#4");
    let wide = screen(&mut t.app, 200, 40);
    assert!(wide.contains(" quick ") && wide.contains("MAIN/ARGOS/BOLT"), "{wide}");
    assert!(!screen(&mut t.app, 90, 40).contains(" quick "), "too narrow: the list keeps its 80 columns");
    // a digit on a member with no pane (this demo runs in no multiplexer), or an empty slot: ignored
    let tab = t.app.tab.clone();
    keys(&mut t.app, "45");
    assert_eq!(t.app.tab, tab);
    assert!(t.app.modal.is_none());
}
