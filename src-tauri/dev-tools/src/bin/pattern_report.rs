//! Measure the Patterns track's detectors on real data, read-only:
//!
//!     pattern-report sacrifices <puzzles.db>   the attacking sacrifices we tag
//!     pattern-report structures <grandie.db>   pawn structures in master games
//!     pattern-report motifs <puzzles.db> [every]   the review's motif names
//!         against Lichess's own themes, on every n-th puzzle (default 50)
//!
//! Work on a copy of the data folder (`cp -c`), never the app's own files.

use std::collections::BTreeMap;
use std::time::Instant;

use grandie_chess_lib::coach::motifs;
use grandie_chess_lib::study::structure_drill;
use rusqlite::{Connection, OpenFlags};

fn open(path: &str) -> Connection {
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn sacrifices(path: &str) {
    let conn = open(path);
    let started = Instant::now();
    let mut stmt = conn.prepare("SELECT id, fen, moves, themes FROM puzzles WHERE themes LIKE '% sacrifice %'").unwrap();
    let mut rows = stmt.query([]).unwrap();
    let mut seen = 0u64;
    // Per tag: puzzles, samples, and how often each Lichess theme comes with it.
    type Found = (u32, Vec<String>, BTreeMap<String, u32>);
    let mut counts: BTreeMap<&str, Found> = BTreeMap::new();
    while let Some(r) = rows.next().unwrap() {
        let (id, fen, moves, themes): (String, String, String, String) =
            (r.get(0).unwrap(), r.get(1).unwrap(), r.get(2).unwrap(), r.get(3).unwrap());
        seen += 1;
        let moves: Vec<String> = moves.split_whitespace().map(String::from).collect();
        for tag in motifs::puzzle_tags(&fen, &moves) {
            let entry = counts.entry(tag).or_default();
            entry.0 += 1;
            if entry.1.len() < 12 && seen.is_multiple_of(7) {
                entry.1.push(format!("https://lichess.org/training/{id}  {}", moves.join(" ")));
            }
            for t in themes.split_whitespace() {
                if matches!(
                    t,
                    "kingsideAttack" | "queensideAttack" | "mate" | "crushing" | "advantage" | "middlegame" | "endgame" | "opening"
                ) {
                    *entry.2.entry(t.to_string()).or_default() += 1;
                }
            }
        }
    }
    println!("{seen} puzzles with the sacrifice theme, {:.1} s", started.elapsed().as_secs_f64());
    for (tag, (n, samples, themes)) in &counts {
        println!("\n{tag}: {n} puzzles");
        let share: Vec<String> = themes.iter().map(|(t, c)| format!("{t} {:.0}%", f64::from(*c) * 100.0 / f64::from(*n))).collect();
        println!("  with Lichess themes: {}", share.join(", "));
        for s in samples {
            println!("  {s}");
        }
    }
}

fn structures(path: &str) {
    let conn = open(path);
    let started = Instant::now();
    let mut stmt = conn
        .prepare(
            "SELECT id, COALESCE(start_fen, ''), moves, COALESCE(white, '?'), COALESCE(black, '?') FROM games WHERE collection = 'masters'",
        )
        .unwrap();
    let mut rows = stmt.query([]).unwrap();
    let (mut games, mut with_any) = (0u32, 0u32);
    let mut counts: BTreeMap<&str, (u32, Vec<String>)> = BTreeMap::new();
    while let Some(r) = rows.next().unwrap() {
        let (id, start, moves, white, black): (i64, String, String, String, String) =
            (r.get(0).unwrap(), r.get(1).unwrap(), r.get(2).unwrap(), r.get(3).unwrap(), r.get(4).unwrap());
        games += 1;
        let moves: Vec<String> = moves.split_whitespace().map(String::from).collect();
        let found = structure_drill::moments(&start, &moves);
        let mut ids: Vec<&str> = found.iter().map(|m| m.3).collect();
        ids.dedup();
        if !ids.is_empty() {
            with_any += 1;
        }
        for sid in &ids {
            let entry = counts.entry(sid).or_default();
            entry.0 += 1;
            if entry.1.len() < 6 && games.is_multiple_of(5) {
                if let Some(m) = found.iter().find(|m| m.3 == *sid) {
                    entry.1.push(format!("game {id} ply {} ({white} – {black}): {}", m.0, grandie_chess_lib::game::position::fen_of(&m.1)));
                }
            }
        }
    }
    println!("{games} master games, {with_any} with a named structure, {:.1} s", started.elapsed().as_secs_f64());
    for (id, (n, samples)) in &counts {
        println!("\n{id}: {n} games");
        for s in samples {
            println!("  {s}");
        }
    }
}

/// Precision (how often a name we give is one of Lichess's themes for the
/// puzzle) and recall (how many of Lichess's puzzles with that theme we name).
fn motifs(path: &str, every: u32) {
    use grandie_chess_lib::game::position::{parse_fen, parse_uci};
    use shakmaty::Position;
    let conn = open(path);
    let started = Instant::now();
    let mut stmt = conn.prepare(&format!("SELECT id, fen, moves, themes FROM puzzles WHERE rowid % {every} = 0")).unwrap();
    let mut rows = stmt.query([]).unwrap();
    let ids = [
        "fork",
        "pin",
        "skewer",
        "discoveredAttack",
        "discoveredCheck",
        "doubleCheck",
        "hangingPiece",
        "backRankMate",
        "smotheredMate",
        "greekGift",
        "mateIn1",
        "mateIn2",
        "mateIn3",
        "mateIn4",
    ];
    // named, right, lichess has it, of those named by us
    let mut tally: BTreeMap<&str, (u32, u32, u32, u32)> = ids.iter().map(|i| (*i, (0, 0, 0, 0))).collect();
    let mut wrong: BTreeMap<&str, BTreeMap<String, u32>> = BTreeMap::new();
    let mut samples: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let mut seen = 0u32;
    while let Some(r) = rows.next().unwrap() {
        let (id, fen, moves, themes): (String, String, String, String) =
            (r.get(0).unwrap(), r.get(1).unwrap(), r.get(2).unwrap(), r.get(3).unwrap());
        let themes: Vec<&str> = themes.split_whitespace().collect();
        let moves: Vec<&str> = moves.split_whitespace().collect();
        let Ok(mut pos) = parse_fen(&fen) else { continue };
        let Some(first) = moves.first().and_then(|u| parse_uci(&pos, u).ok()) else { continue };
        pos.play_unchecked(first);
        let mut p = pos.clone();
        let mut line = Vec::new();
        for u in &moves[1..] {
            let Ok(m) = parse_uci(&p, u) else { break };
            p.play_unchecked(m);
            line.push(m);
        }
        seen += 1;
        let found = motifs::detect(&pos, &line);
        for i in ids {
            let has = themes.contains(&i);
            let entry = tally.get_mut(i).unwrap();
            if has {
                entry.2 += 1;
            }
            if found == Some(i) {
                entry.0 += 1;
                let right = has
                    || (i == "discoveredCheck" && themes.contains(&"discoveredAttack"))
                    || (i == "greekGift" && themes.contains(&"sacrifice"));
                if right {
                    entry.1 += 1;
                } else {
                    let w = wrong.entry(i).or_default();
                    for t in &themes {
                        if !matches!(
                            *t,
                            "short"
                                | "long"
                                | "veryLong"
                                | "oneMove"
                                | "middlegame"
                                | "endgame"
                                | "opening"
                                | "crushing"
                                | "advantage"
                                | "master"
                                | "masterVsMaster"
                        ) {
                            *w.entry(t.to_string()).or_default() += 1;
                        }
                    }
                    let list = samples.entry(i).or_default();
                    if list.len() < 6 {
                        list.push(format!("https://lichess.org/training/{id} [{}]", themes.join(" ")));
                    }
                }
                if has {
                    entry.3 += 1;
                }
            }
        }
    }
    println!("{seen} puzzles, {:.1} s\n", started.elapsed().as_secs_f64());
    println!("{:<18} {:>7} {:>10} {:>8}", "motif", "named", "precision", "recall");
    for (i, (named, right, has, hit)) in &tally {
        let precision = if *named > 0 { f64::from(*right) * 100.0 / f64::from(*named) } else { 0.0 };
        let recall = if *has > 0 { f64::from(*hit) * 100.0 / f64::from(*has) } else { 0.0 };
        println!("{i:<18} {named:>7} {precision:>9.1}% {recall:>7.1}%");
    }
    for (i, w) in &wrong {
        let mut top: Vec<_> = w.iter().collect();
        top.sort_by(|a, b| b.1.cmp(a.1));
        let top: Vec<String> = top.iter().take(6).map(|(t, n)| format!("{t} {n}")).collect();
        println!("\n{i} named, Lichess disagrees; their themes: {}", top.join(", "));
        for s in samples.get(i).into_iter().flatten() {
            println!("  {s}");
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match (args.first().map(String::as_str), args.get(1)) {
        (Some("sacrifices"), Some(path)) => sacrifices(path),
        (Some("structures"), Some(path)) => structures(path),
        (Some("motifs"), Some(path)) => motifs(path, args.get(2).and_then(|n| n.parse().ok()).unwrap_or(50)),
        _ => eprintln!("usage: pattern-report sacrifices <puzzles.db> | structures <grandie.db> | motifs <puzzles.db> [every]"),
    }
}
