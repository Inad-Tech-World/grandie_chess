//! The Patterns track: tactical motifs, named mates, attacking sacrifices,
//! pawn structures and endgame patterns (`resources/study/patterns.json`).
//!
//! A pattern's id is also the tag its puzzles carry: a Lichess theme, or a
//! tag our own detectors ([`crate::coach::motifs`]) add to the puzzles'
//! themes. Mastery comes from the latest first-sight attempts: accuracy and
//! how fast the solved ones were found, because a pattern is only learned
//! once it is seen at a glance.

use std::sync::OnceLock;

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::error::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Family {
    Tactics,
    Mates,
    Attacking,
    Structures,
    Endgame,
}

/// Where a pattern's examples come from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum PatternSource {
    /// A Lichess puzzle theme.
    Theme(String),
    /// One of our detectors, whose tag is added to the puzzles' themes.
    Detector(String),
    /// A pawn structure, found in master games.
    Structure(String),
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FamilyInfo {
    pub id: Family,
    pub title: String,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Pattern {
    pub id: String,
    pub family: Family,
    pub source: PatternSource,
    pub title: String,
    pub description: String,
    /// What to look for on the board.
    #[serde(default)]
    pub signals: Vec<String>,
}

impl Pattern {
    /// Puzzles carry this pattern's id as a tag (everything but structures).
    pub fn has_puzzles(&self) -> bool {
        !matches!(self.source, PatternSource::Structure(_))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StructurePlans {
    /// For the side the structure belongs to (the one with the IQP, the
    /// stonewall, the advanced chain...).
    pub owner: String,
    pub opponent: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PositionalLink {
    /// A unit of the positional style.
    pub unit: Option<String>,
    /// A structure of the positional style to play a game from.
    pub structure: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StructureDef {
    pub id: String,
    /// Who the structure belongs to, in words.
    pub owner: String,
    /// The colour its description is written for (the usual owner): the
    /// description's squares are mirrored when the other colour owns it.
    #[serde(default = "white")]
    pub canonical: crate::game::position::Side,
    pub plans: StructurePlans,
    #[serde(default)]
    pub positional: PositionalLink,
}

fn white() -> crate::game::position::Side {
    crate::game::position::Side::White
}

#[derive(Deserialize)]
struct Catalogue {
    families: Vec<FamilyInfo>,
    patterns: Vec<Pattern>,
    structures: Vec<StructureDef>,
}

fn catalogue() -> &'static Catalogue {
    static CATALOGUE: OnceLock<Catalogue> = OnceLock::new();
    CATALOGUE.get_or_init(|| serde_json::from_str(include_str!("../../resources/study/patterns.json")).expect("valid patterns.json"))
}

pub fn families() -> &'static [FamilyInfo] {
    &catalogue().families
}

pub fn patterns() -> &'static [Pattern] {
    &catalogue().patterns
}

pub fn pattern(id: &str) -> Option<&'static Pattern> {
    patterns().iter().find(|p| p.id == id)
}

/// The patterns with puzzles: every one but the structures.
pub fn puzzle_patterns() -> impl Iterator<Item = &'static Pattern> {
    patterns().iter().filter(|p| p.has_puzzles())
}

pub fn structures() -> &'static [StructureDef] {
    &catalogue().structures
}

pub fn structure(id: &str) -> Option<&'static StructureDef> {
    structures().iter().find(|s| s.id == id)
}

/// Text written from White's side ("bishop aimed at h7, king on g8") told
/// from Black's ("h2", "g1"): every square name has its rank mirrored.
pub fn mirror_squares(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let boundary = |c: Option<&char>| c.is_none_or(|c| !c.is_alphanumeric());
    let mut out = chars.clone();
    for i in 0..chars.len().saturating_sub(1) {
        let (file, rank) = (chars[i], chars[i + 1]);
        let square = ('a'..='h').contains(&file)
            && ('1'..='8').contains(&rank)
            && boundary(i.checked_sub(1).and_then(|k| chars.get(k)))
            && boundary(chars.get(i + 2));
        if let (true, Some(r)) = (square, rank.to_digit(10)) {
            out[i + 1] = char::from_digit(9 - r, 10).unwrap_or(rank);
        }
    }
    out.into_iter().collect()
}

/// A pattern's title, or the tag itself for one outside the catalogue.
pub fn title(id: &str) -> String {
    pattern(id).map(|p| p.title.clone()).unwrap_or_else(|| id.to_string())
}

/// The first catalogue pattern among a puzzle's tags, in catalogue order
/// within the most specific family first (a named mate or a sacrifice
/// before "mate in 2" or "kingside attack").
pub fn main_pattern(tags: &[String]) -> Option<&'static Pattern> {
    let has = |p: &&Pattern| tags.contains(&p.id);
    let specific = |p: &&Pattern| !matches!(p.id.as_str(), "mateIn1" | "mateIn2" | "mateIn3" | "mateIn4" | "sacrifice" | "kingsideAttack");
    puzzle_patterns().filter(has).find(specific).or_else(|| puzzle_patterns().find(has))
}

// ---- mastery ----

/// Attempts looked at for mastery.
pub const WINDOW: usize = 20;
/// Attempts before a pattern has a level at all.
const MIN_ATTEMPTS: usize = 5;
/// Automatic: nearly always solved, and found quickly.
const AUTOMATIC_ACCURACY: f64 = 0.85;
const AUTOMATIC_MS: u32 = 20_000;
const SOLID_ACCURACY: f64 = 0.7;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Mastery {
    New,
    Learning,
    Solid,
    Automatic,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PatternStats {
    /// All first-sight attempts.
    pub attempts: u32,
    pub solved: u32,
    /// Of the latest [`WINDOW`] attempts.
    pub recent_attempts: u32,
    pub recent_solved: u32,
    /// The median time of the recent solved ones, when timed.
    pub median_ms: Option<u32>,
    pub mastery: Mastery,
}

/// The level from the latest attempts, newest first: (solved, ms).
pub fn mastery(recent: &[(bool, Option<u32>)]) -> (Mastery, Option<u32>) {
    let mut times: Vec<u32> = recent.iter().filter(|(ok, _)| *ok).filter_map(|(_, ms)| *ms).collect();
    times.sort_unstable();
    let median = (!times.is_empty()).then(|| times[times.len() / 2]);
    if recent.len() < MIN_ATTEMPTS {
        return (Mastery::New, median);
    }
    let accuracy = recent.iter().filter(|(ok, _)| *ok).count() as f64 / recent.len() as f64;
    let level = if accuracy >= AUTOMATIC_ACCURACY && median.is_some_and(|m| m <= AUTOMATIC_MS) {
        Mastery::Automatic
    } else if accuracy >= SOLID_ACCURACY {
        Mastery::Solid
    } else {
        Mastery::Learning
    };
    (level, median)
}

/// First-sight attempts of puzzles with `tag`: rated puzzles everywhere, and
/// the first cycle of Woodpecker sets (later cycles are repeats).
const ATTEMPTS: &str = "SELECT solved, ms, at FROM (
        SELECT solved, ms, attempted_at AS at FROM puzzle_attempts WHERE (' ' || themes || ' ') LIKE ?1
        UNION ALL
        SELECT solved, ms, at FROM woodpecker_attempts WHERE cycle = 1 AND (' ' || themes || ' ') LIKE ?1
    )";

pub fn stats(conn: &Connection, tag: &str) -> Result<PatternStats> {
    let like = format!("% {tag} %");
    let (attempts, solved): (u32, u32) =
        conn.query_row(&format!("SELECT COUNT(*), COALESCE(SUM(solved), 0) FROM ({ATTEMPTS})"), params![like], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    let mut stmt = conn.prepare_cached(&format!("{ATTEMPTS} ORDER BY at DESC LIMIT {WINDOW}"))?;
    let recent: Vec<(bool, Option<u32>)> =
        stmt.query_map(params![like], |r| Ok((r.get::<_, bool>(0)?, r.get::<_, Option<u32>>(1)?)))?.collect::<rusqlite::Result<_>>()?;
    let (level, median_ms) = mastery(&recent);
    Ok(PatternStats {
        attempts,
        solved,
        recent_attempts: recent.len() as u32,
        recent_solved: recent.iter().filter(|(ok, _)| *ok).count() as u32,
        median_ms,
        mastery: level,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalogue_is_consistent() {
        let ids: std::collections::HashSet<&str> = patterns().iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids.len(), patterns().len(), "pattern ids are unique");
        for p in patterns() {
            assert!(families().iter().any(|f| f.id == p.family), "{} has a known family", p.id);
            match &p.source {
                PatternSource::Theme(t) | PatternSource::Detector(t) => {
                    assert_eq!(t, &p.id, "a puzzle pattern's id is its tag");
                    assert!(!p.signals.is_empty(), "{} says what to look for", p.id);
                }
                PatternSource::Structure(s) => assert!(structure(s).is_some(), "{} has a structure definition", p.id),
            }
        }
        for s in structures() {
            assert!(crate::coach::structures::IDS.contains(&s.id.as_str()), "{} is detected", s.id);
        }
        // Every family has something to train.
        for f in families() {
            assert!(patterns().iter().filter(|p| p.family == f.id).count() >= 5, "{:?}", f.id);
        }
    }

    #[test]
    fn the_main_pattern_is_the_most_specific() {
        let tags = |t: &[&str]| t.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(main_pattern(&tags(&["mate", "mateIn2", "backRankMate", "short"])).unwrap().id, "backRankMate");
        assert_eq!(main_pattern(&tags(&["sacrifice", "kingsideAttack", "greekGift"])).unwrap().id, "greekGift");
        assert_eq!(main_pattern(&tags(&["mateIn2", "short"])).unwrap().id, "mateIn2");
        assert!(main_pattern(&tags(&["crushing", "long"])).is_none());
    }

    #[test]
    fn squares_are_told_from_blacks_side() {
        assert_eq!(mirror_squares("Bishop aimed at h7, king castled on g8"), "Bishop aimed at h2, king castled on g1");
        assert_eq!(mirror_squares("The d4–e5 chain against d5–e6."), "The d5–e4 chain against d4–e3.");
        assert_eq!(mirror_squares("A knight on e7 (or e2)"), "A knight on e2 (or e7)");
        // Words that only look like squares stay.
        assert_eq!(mirror_squares("Mate in 2, the a-file, Nd5, b6x, ah7"), "Mate in 2, the a-file, Nd5, b6x, ah7");
    }

    #[test]
    fn mastery_needs_accuracy_and_speed() {
        let run = |n: usize, solved: usize, ms: u32| -> Vec<(bool, Option<u32>)> { (0..n).map(|i| (i < solved, Some(ms))).collect() };
        assert_eq!(mastery(&run(4, 4, 5_000)).0, Mastery::New);
        assert_eq!(mastery(&run(10, 5, 5_000)).0, Mastery::Learning);
        assert_eq!(mastery(&run(10, 8, 45_000)).0, Mastery::Solid, "accurate but slow");
        assert_eq!(mastery(&run(10, 9, 12_000)), (Mastery::Automatic, Some(12_000)));
        // Untimed attempts (before solve times were kept) can't be automatic.
        let untimed: Vec<_> = (0..10).map(|_| (true, None)).collect();
        assert_eq!(mastery(&untimed), (Mastery::Solid, None));
    }

    #[test]
    fn stats_count_first_sight_attempts_only() {
        let pool = crate::db::open_memory().unwrap();
        let conn = pool.get().unwrap();
        for (themes, solved, ms) in [("fork short", 1, 4_000), ("fork", 0, 9_000), ("pin", 1, 3_000)] {
            conn.execute(
                "INSERT INTO puzzle_attempts (puzzle_id, solved, puzzle_rating, themes, rating_before, rating_after, attempted_at, ms)
                 VALUES ('p', ?1, 1500, ?2, 1500, 1500, 0, ?3)",
                params![solved, themes, ms],
            )
            .unwrap();
        }
        conn.execute("INSERT INTO woodpecker_sets (id, name, patterns, puzzle_ids, created_at) VALUES (1, 'w', 'fork', 'a', 0)", [])
            .unwrap();
        for cycle in [1, 2] {
            conn.execute(
                "INSERT INTO woodpecker_attempts (set_id, cycle, idx, puzzle_id, themes, solved, ms, at) VALUES (1, ?1, 0, 'a', 'fork', 1, 2000, 5)",
                params![cycle],
            )
            .unwrap();
        }
        let fork = stats(&conn, "fork").unwrap();
        assert_eq!((fork.attempts, fork.solved), (3, 2), "the repeat in cycle 2 isn't counted");
        assert_eq!(fork.median_ms, Some(4_000));
        assert_eq!(fork.mastery, Mastery::New);
        assert_eq!(stats(&conn, "pin").unwrap().attempts, 1);
        assert_eq!(stats(&conn, "skewer").unwrap().attempts, 0);
    }
}
