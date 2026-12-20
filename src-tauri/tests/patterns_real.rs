//! The Patterns track on a copy of a real data folder: the migration, the
//! one-time tagging of attacking sacrifices, lessons, Woodpecker, flash
//! memory and structure spotting. It writes to the databases, so give it a
//! copy (`cp -Rc`), never the app's own folder:
//!
//!     GRANDIE_REAL_DATA=<copy> cargo test --release --test patterns_real -- --ignored --nocapture

use std::time::Instant;

use grandie_chess_lib::coach::motifs;
use grandie_chess_lib::study::{flash, patterns, structure_drill, tactics};
use grandie_chess_lib::training::{pattern_review, puzzles, woodpecker};

#[test]
#[ignore]
fn the_patterns_track_on_real_data() {
    let dir = std::path::PathBuf::from(std::env::var("GRANDIE_REAL_DATA").expect("set GRANDIE_REAL_DATA to a copy of the data folder"));
    let started = Instant::now();
    let db = grandie_chess_lib::db::open(&dir.join("grandie.db")).unwrap();
    let conn = db.get().unwrap();
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
    println!("database at version {version}, opened in {:.1} s", started.elapsed().as_secs_f64());
    assert_eq!(version, 9);

    let pool = puzzles::open(&dir.join("puzzles.db")).unwrap();
    println!("{} puzzles; needs tagging: {}", puzzles::count(&pool).unwrap(), puzzles::needs_pattern_tags(&pool).unwrap());
    let started = Instant::now();
    let tagged = puzzles::tag_patterns(&pool, motifs::DETECTOR_TAGS, motifs::puzzle_tags, |_, _| {}).unwrap();
    println!("tagged {tagged} puzzles in {:.1} s", started.elapsed().as_secs_f64());
    assert!(!puzzles::needs_pattern_tags(&pool).unwrap());
    let counts = puzzles::themes(&pool).unwrap();
    for tag in motifs::DETECTOR_TAGS {
        let n = counts.iter().find(|c| c.theme == *tag).map_or(0, |c| c.count);
        println!("  {tag}: {n}");
        assert!(n >= 200, "{tag} has enough puzzles for lessons");
    }

    // Every puzzle pattern finds puzzles near the user's rating, and its demo builds.
    let rating = puzzles::rating(&conn).unwrap().rating;
    let started = Instant::now();
    for p in patterns::puzzle_patterns() {
        let puzzle = puzzles::next(&pool, rating, Some(&p.id), &[]).unwrap().unwrap_or_else(|| panic!("no puzzle for {}", p.id));
        let demo = tactics::demo_script(&puzzle, &p.id, "stockfish").unwrap();
        assert!(demo.says().count() >= 3, "{}", p.id);
        let _ = patterns::stats(&conn, &p.id).unwrap();
    }
    println!("{} patterns: a puzzle and a demo each in {:.1} s", patterns::puzzle_patterns().count(), started.elapsed().as_secs_f64());
    let greek = puzzles::next(&pool, rating, Some("greekGift"), &[]).unwrap().unwrap();
    println!("a Greek gift: https://lichess.org/training/{}", greek.id);
    println!(
        "  {}",
        tactics::demo_script(&greek, "greekGift", "stockfish").unwrap().says().map(|(_, _, t)| t).collect::<Vec<_>>().join(" / ")
    );

    // A Woodpecker set of 100, built from every tactic.
    let tactics_ids: Vec<String> =
        patterns::patterns().iter().filter(|p| p.family == patterns::Family::Tactics).map(|p| p.id.clone()).collect();
    let started = Instant::now();
    let set = woodpecker::create(&conn, &pool, "Real data check", &tactics_ids, 100, 0).unwrap();
    println!("Woodpecker set of {} built in {:.1} s", set.size, started.elapsed().as_secs_f64());
    assert_eq!(set.size, 100);
    woodpecker::delete(&conn, set.id).unwrap();
    println!("review: {:?}", pattern_review::stats(&conn, 2_000_000_000).unwrap());

    // Flash memory at every level, and structure spotting for every structure.
    for level in 1..=4 {
        let started = Instant::now();
        let p = flash::pick(&conn, &pool, level, &[]).unwrap().expect("a position");
        println!("flash level {level}: {} pieces, {} ({:.2} s)", p.pieces, p.source, started.elapsed().as_secs_f64());
        assert_eq!(flash::level_of(p.pieces), level);
    }
    for id in grandie_chess_lib::coach::structures::IDS {
        let started = Instant::now();
        let q = structure_drill::question(&conn, Some(id), &[]).unwrap();
        match q {
            Some(q) => {
                let s = structure_drill::explain(&q, "stockfish").unwrap();
                println!(
                    "{id}: {} at {} ({:.2} s): {}",
                    q.game,
                    q.id,
                    started.elapsed().as_secs_f64(),
                    s.says().next().map(|x| x.2).unwrap_or_default()
                );
            }
            None => println!("{id}: none found in this pick ({:.2} s)", started.elapsed().as_secs_f64()),
        }
    }
}
