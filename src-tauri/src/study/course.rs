//! Building an opening course.
//!
//! From the opening's starting position the builder walks forward:
//!
//! - **The learner's moves** are the moves strong players choose today (the
//!   masters database, games since [`MODERN_SINCE`]), or the opening's own
//!   plan for system openings, provided the coach's engine agrees they are
//!   sound (no more than [`ACCEPT_LOSS`] winning chances worse than its best).
//! - **The opponent's replies** are those that players at the learner's level
//!   actually play (the Lichess database in their rating band): the most
//!   common ones, until [`COVER`] of the games are covered, plus the masters'
//!   main reply when strong players prefer something else (modern theory).
//!
//! The lines most likely to be met become the lessons, most common first.

use std::collections::{HashSet, VecDeque};
use std::future::Future;

use serde::{Deserialize, Serialize};
use shakmaty::{Chess, Color, Position};
use specta::Type;

use crate::coach::engine::CoachAnalysis;
use crate::db::explorer::ExplorerResult;
use crate::error::{Error, Result};
use crate::game::openings::OpeningBook;
use crate::game::position::{fen_of, parse_fen, parse_san, parse_uci, san_of, uci_of, Side};
use crate::game::tree::GameTree;

/// Bump when courses are built differently; older ones can be rebuilt.
pub const COURSE_VERSION: u32 = 1;
/// Master games from this year on count as today's theory.
pub const MODERN_SINCE: u32 = 2015;
/// How far past its starting position a course goes, in half-moves.
const MAX_PLIES: u32 = 14;
/// The share of games at the learner's level the opponent's replies cover.
const COVER: f64 = 0.80;
const MAX_REPLIES: usize = 3;
/// A reply rarer than this isn't taught (it is mentioned).
const MIN_REPLY_SHARE: f64 = 0.08;
/// A line met in fewer games than this, of all the learner's games in the
/// opening, ends.
const MIN_REACH: f64 = 0.03;
/// Fewer games than this at the learner's level: the line ends.
const MIN_GAMES: u64 = 40;
/// How much winning chance (in %) the learner's move may give up against
/// the engine's best.
const ACCEPT_LOSS: f64 = 3.0;
/// Positions looked up at most, so building stays around a minute or two.
const MAX_POSITIONS: usize = 110;
pub const MAX_LESSONS: usize = 12;

/// What to build.
#[derive(Debug, Clone)]
pub struct CourseSpec {
    pub name: String,
    pub opening_id: Option<String>,
    pub side: Side,
    /// UCI moves from the initial position to the course's start.
    pub root: Vec<String>,
    /// SAN moves the learner prefers when legal and sound.
    pub plan: Vec<String>,
    /// Lichess rating buckets of the learner's level.
    pub ratings: Vec<u32>,
}

/// Where the course's data comes from: the explorer (masters and the
/// learner's level) and the coach's engine.
pub trait Source: Sync {
    fn masters(&self, fen: &str) -> impl Future<Output = Result<ExplorerResult>> + Send;
    fn club(&self, fen: &str) -> impl Future<Output = Result<ExplorerResult>> + Send;
    fn engine(&self, fen: &str) -> impl Future<Output = Result<CoachAnalysis>> + Send;
    /// `done` positions looked up so far.
    fn progress(&self, done: usize, note: &str);
}

/// Why the learner's move is the course's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Choice {
    /// The opening's own plan (system openings).
    Plan,
    /// The move strong players choose most today.
    Masters,
    /// The most common good move at the learner's level (deep positions with
    /// few master games).
    Club,
    /// The engine's move (when the popular moves aren't sound).
    Engine,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct OtherMove {
    pub uci: String,
    pub san: String,
    /// Share of the games (0..1).
    pub share: f64,
    /// What a study's author says about it (why it's wrong, usually).
    #[serde(default)]
    pub comment: Option<String>,
}

/// A move of the course with what is known about it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CourseMove {
    /// Its node in the course's tree.
    pub node: u32,
    pub uci: String,
    pub san: String,
    pub by_learner: bool,
    /// Share of the games at the learner's level with this move (0..1).
    pub club_share: Option<f64>,
    /// Games at the learner's level in the position before the move.
    #[specta(type = specta_typescript::Number)]
    pub club_games: u64,
    /// Share of today's master games with this move (0..1).
    pub masters_share: Option<f64>,
    #[specta(type = specta_typescript::Number)]
    pub masters_games: u64,
    /// The engine's view of the position after the move: White's win %.
    pub white_win: Option<f64>,
    /// Why the learner plays it (learner's moves only).
    pub choice: Option<Choice>,
    /// Other moves played here that the course doesn't follow: the
    /// opponent's rarer replies, or masters' other choices for the learner.
    pub others: Vec<OtherMove>,
    /// What a study's author says after the move (imported studies).
    #[serde(default)]
    pub comment: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Lesson {
    pub title: String,
    /// The course's nodes from its start (not included) to the line's end.
    pub path: Vec<u32>,
    /// Share of the learner's games in the opening that follow this line.
    pub reach: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Course {
    pub version: u32,
    pub name: String,
    pub opening_id: Option<String>,
    pub side: Side,
    /// From the initial position: the opening's moves, then the course.
    pub tree: GameTree,
    /// The node where the course starts (after the opening's moves).
    pub start: u32,
    pub moves: Vec<CourseMove>,
    pub lessons: Vec<Lesson>,
    pub ratings: Vec<u32>,
    pub since: u32,
    #[specta(type = specta_typescript::Number)]
    pub built_at: i64,
    /// Positions to play out towards a goal (imported studies' practice
    /// chapters).
    #[serde(default)]
    pub practice: Vec<PracticePosition>,
    /// Where an imported course came from.
    #[serde(default)]
    pub source_url: Option<String>,
}

/// A position to play out towards a goal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PracticePosition {
    pub title: String,
    pub fen: String,
    /// As written ("mate in 2", "draw in 20", "equalize in 10").
    pub goal: String,
    pub side: Side,
    pub intro: Option<String>,
}

impl Course {
    pub fn move_at(&self, node: u32) -> Option<&CourseMove> {
        self.moves.iter().find(|m| m.node == node)
    }

    pub fn learner_color(&self) -> Color {
        match self.side {
            Side::White => Color::White,
            Side::Black => Color::Black,
        }
    }

    /// The course as an opening book for a game that follows it: every
    /// position from the initial one, with its moves weighted by how often
    /// they are played (the opening's own moves and the learner's count 1).
    pub fn book(&self) -> Vec<crate::game::session::BookEntry> {
        use crate::game::session::{book_key, BookEntry, BookMove};
        let mut entries = Vec::new();
        for node in &self.tree.nodes {
            let moves: Vec<BookMove> = node
                .children
                .iter()
                .filter_map(|c| {
                    let child = &self.tree.nodes[*c as usize];
                    let weight = self.move_at(*c).and_then(|m| m.club_share.or(m.masters_share)).unwrap_or(1.0);
                    Some(BookMove { uci: child.uci.clone()?, san: child.san.clone()?, weight })
                })
                .collect();
            if !moves.is_empty() {
                entries.push(BookEntry { key: book_key(&node.fen), moves });
            }
        }
        entries
    }

    /// The course's moves from a position (by its node), the learner's or
    /// the opponent's.
    pub fn moves_after(&self, node: u32) -> Vec<&CourseMove> {
        self.tree.nodes.get(node as usize).map(|n| n.children.iter().filter_map(|c| self.move_at(*c)).collect()).unwrap_or_default()
    }
}

/// A position found while walking, before the course is cut to its lessons.
struct Draft {
    parent: Option<usize>,
    fen: String,
    plies: u32,
    reach: f64,
    mv: Option<CourseMove>,
    children: Vec<usize>,
}

fn share(games: u64, total: u64) -> f64 {
    if total == 0 {
        0.0
    } else {
        games as f64 / total as f64
    }
}

/// Lichess rating buckets around a strength (the bucket it falls in and
/// the next one up).
pub fn rating_band(strength: Option<f64>) -> Vec<u32> {
    const BUCKETS: [u32; 9] = [0, 1000, 1200, 1400, 1600, 1800, 2000, 2200, 2500];
    let s = strength.unwrap_or(1650.0);
    let i = BUCKETS.iter().rposition(|b| f64::from(*b) <= s).unwrap_or(0);
    BUCKETS[i..(i + 2).min(BUCKETS.len())].to_vec()
}

pub async fn build<S: Source>(src: &S, spec: &CourseSpec, now: i64) -> Result<Course> {
    let learner = match spec.side {
        Side::White => Color::White,
        Side::Black => Color::Black,
    };
    let mover_win = |white: f64, mover: Color| if mover == Color::White { white } else { 100.0 - white };
    let mut start_pos = Chess::default();
    for uci in &spec.root {
        let m = parse_uci(&start_pos, uci)?;
        start_pos.play_unchecked(m);
    }
    let mut drafts = vec![Draft { parent: None, fen: fen_of(&start_pos), plies: 0, reach: 1.0, mv: None, children: vec![] }];
    let mut queue: VecDeque<usize> = VecDeque::from([0]);
    let mut looked_up = 0;

    while let Some(i) = queue.pop_front() {
        if looked_up >= MAX_POSITIONS {
            break;
        }
        let pos = parse_fen(&drafts[i].fen)?;
        let learners_turn = pos.turn() == learner;
        // The learner always gets to answer the opponent's last move.
        if pos.is_game_over() || (drafts[i].plies >= MAX_PLIES && !learners_turn) || drafts[i].plies > MAX_PLIES {
            continue;
        }
        looked_up += 1;
        let fen = drafts[i].fen.clone();
        src.progress(looked_up, &format!("Looking at move {}", pos.fullmoves()));

        if learners_turn {
            let analysis = src.engine(&fen).await?;
            // The opponent's move that led here: now its evaluation is known.
            if let Some(mv) = drafts[i].mv.as_mut() {
                mv.white_win.get_or_insert(analysis.white_win(0));
            }
            let best = mover_win(analysis.white_win(0), learner);
            let masters = src.masters(&fen).await?;
            let club = if masters.total < 20 { Some(src.club(&fen).await?) } else { None };

            let mut candidates: Vec<(String, Choice)> = Vec::new();
            for san in &spec.plan {
                if let Ok(m) = parse_san(&pos, san) {
                    candidates.push((uci_of(m), Choice::Plan));
                }
            }
            let mut by_games = masters.moves.clone();
            by_games.sort_by_key(|m| std::cmp::Reverse(m.games));
            candidates.extend(by_games.iter().filter(|m| m.games >= 5).map(|m| (m.uci.clone(), Choice::Masters)));
            if let Some(club) = &club {
                let mut moves = club.moves.clone();
                moves.sort_by_key(|m| std::cmp::Reverse(m.games));
                candidates.extend(moves.iter().filter(|m| m.games >= 30).map(|m| (m.uci.clone(), Choice::Club)));
            }
            let mut chosen: Option<(String, Choice, f64)> = None;
            for (uci, choice) in candidates.iter().take(4) {
                let Ok(m) = parse_uci(&pos, uci) else { continue };
                let win = match analysis.lines.iter().find(|l| l.pv.first() == Some(uci)) {
                    Some(line) => mover_win(line.white_win.unwrap_or(50.0), learner),
                    None => {
                        let mut after = pos.clone();
                        after.play_unchecked(m);
                        mover_win(src.engine(&fen_of(&after)).await?.white_win(0), learner)
                    }
                };
                if best - win <= ACCEPT_LOSS {
                    chosen = Some((uci.clone(), *choice, win));
                    break;
                }
            }
            let (uci, choice, win) = match chosen {
                Some(c) => c,
                None => {
                    let uci = analysis.best_uci().ok_or_else(|| Error::other("the engine found no move"))?.to_string();
                    (uci, Choice::Engine, best)
                }
            };
            let m = parse_uci(&pos, &uci)?;
            let mut after = pos.clone();
            after.play_unchecked(m);
            let masters_games = masters.moves.iter().find(|x| x.uci == uci).map_or(0, |x| x.games);
            let others = by_games
                .iter()
                .filter(|x| x.uci != uci && share(x.games, masters.total) >= 0.10)
                .take(3)
                .map(|x| OtherMove { uci: x.uci.clone(), san: x.san.clone(), share: share(x.games, masters.total), comment: None })
                .collect();
            let white_win = if learner == Color::White { win } else { 100.0 - win };
            let mv = CourseMove {
                node: 0,
                uci,
                san: san_of(&pos, m),
                by_learner: true,
                club_share: club.as_ref().map(|c| share(c.moves.iter().find(|x| x.uci == uci_of(m)).map_or(0, |x| x.games), c.total)),
                club_games: club.as_ref().map_or(0, |c| c.total),
                masters_share: (masters.total > 0).then(|| share(masters_games, masters.total)),
                masters_games: masters.total,
                white_win: Some(white_win),
                choice: Some(choice),
                others,
                comment: None,
            };
            let child = Draft {
                parent: Some(i),
                fen: fen_of(&after),
                plies: drafts[i].plies + 1,
                reach: drafts[i].reach,
                mv: Some(mv),
                children: vec![],
            };
            drafts.push(child);
            let c = drafts.len() - 1;
            drafts[i].children.push(c);
            queue.push_back(c);
        } else {
            let club = src.club(&fen).await?;
            if club.total < MIN_GAMES {
                continue;
            }
            let masters = src.masters(&fen).await.ok();
            let mut by_games = club.moves.clone();
            by_games.sort_by_key(|m| std::cmp::Reverse(m.games));
            let mut replies: Vec<(String, String, f64)> = Vec::new();
            let mut covered = 0.0;
            for m in &by_games {
                let s = share(m.games, club.total);
                if replies.len() >= MAX_REPLIES || covered >= COVER || (s < MIN_REPLY_SHARE && !replies.is_empty()) {
                    break;
                }
                replies.push((m.uci.clone(), m.san.clone(), s));
                covered += s;
            }
            // Today's main reply among strong players, when the learner's
            // level rarely plays it.
            let masters_share_of = |uci: &str| {
                masters
                    .as_ref()
                    .filter(|m| m.total > 0)
                    .map(|m| share(m.moves.iter().find(|x| x.uci == uci).map_or(0, |x| x.games), m.total))
            };
            if let Some(top) = masters.as_ref().filter(|m| m.total >= 50).and_then(|m| m.moves.iter().max_by_key(|x| x.games)) {
                if share(top.games, masters.as_ref().map_or(1, |m| m.total)) >= 0.30 && !replies.iter().any(|r| r.0 == top.uci) {
                    let s = by_games.iter().find(|x| x.uci == top.uci).map_or(0.0, |x| share(x.games, club.total));
                    replies.push((top.uci.clone(), top.san.clone(), s));
                }
            }
            let taken: HashSet<&str> = replies.iter().map(|r| r.0.as_str()).collect();
            let others: Vec<OtherMove> = by_games
                .iter()
                .filter(|m| !taken.contains(m.uci.as_str()) && share(m.games, club.total) >= 0.03)
                .take(4)
                .map(|m| OtherMove { uci: m.uci.clone(), san: m.san.clone(), share: share(m.games, club.total), comment: None })
                .collect();
            for (k, (uci, san, s)) in replies.iter().enumerate() {
                let reach = drafts[i].reach * s.max(masters_share_of(uci).unwrap_or(0.0) * 0.5);
                if reach < MIN_REACH && k > 0 {
                    continue;
                }
                let Ok(m) = parse_uci(&pos, uci) else { continue };
                let mut after = pos.clone();
                after.play_unchecked(m);
                let mv = CourseMove {
                    node: 0,
                    uci: uci.clone(),
                    san: san.clone(),
                    by_learner: false,
                    club_share: Some(*s),
                    club_games: club.total,
                    masters_share: masters_share_of(uci),
                    masters_games: masters.as_ref().map_or(0, |m| m.total),
                    white_win: None,
                    choice: None,
                    others: others.clone(),
                    comment: None,
                };
                drafts.push(Draft {
                    parent: Some(i),
                    fen: fen_of(&after),
                    plies: drafts[i].plies + 1,
                    reach,
                    mv: Some(mv),
                    children: vec![],
                });
                let c = drafts.len() - 1;
                drafts[i].children.push(c);
                queue.push_back(c);
            }
        }
    }
    finish(spec, drafts, now)
}

/// Keep the lines most likely to be met, build the tree and the lessons.
fn finish(spec: &CourseSpec, drafts: Vec<Draft>, now: i64) -> Result<Course> {
    // A line ends on the learner's move: a last opponent move that got no
    // answer (the walk stopped there) is left out.
    let mut leaves: Vec<usize> = (1..drafts.len())
        .filter(|i| drafts[*i].children.is_empty())
        .map(|i| if drafts[i].mv.as_ref().is_some_and(|m| !m.by_learner) { drafts[i].parent.unwrap_or(0) } else { i })
        .filter(|i| *i != 0 && drafts[*i].children.iter().all(|c| drafts[*c].children.is_empty()))
        .collect();
    leaves.sort_unstable();
    leaves.dedup();
    if leaves.is_empty() {
        return Err(Error::other("Not enough games were found to build a course from this position."));
    }
    leaves.sort_by(|a, b| drafts[*b].reach.total_cmp(&drafts[*a].reach).then(drafts[*b].plies.cmp(&drafts[*a].plies)));
    leaves.truncate(MAX_LESSONS);

    let path_of = |leaf: usize| {
        let mut path = vec![leaf];
        let mut at = leaf;
        while let Some(p) = drafts[at].parent {
            if p == 0 {
                break;
            }
            path.push(p);
            at = p;
        }
        path.reverse();
        path
    };
    let mut tree = GameTree::new(None)?;
    let mut node = 0;
    for uci in &spec.root {
        node = tree.add_move(node, uci)?;
    }
    let start = node;
    let mut node_of: std::collections::HashMap<usize, u32> = std::collections::HashMap::from([(0, start)]);
    let mut moves: Vec<CourseMove> = Vec::new();
    let mut lessons: Vec<Lesson> = Vec::new();
    let book = OpeningBook::get();
    let mut seen_titles: HashSet<String> = HashSet::new();
    let mut seen_nodes: HashSet<u32> = HashSet::new();
    for leaf in leaves {
        let path = path_of(leaf);
        let mut ids = Vec::new();
        for d in &path {
            let id = match node_of.get(d) {
                Some(id) => *id,
                None => {
                    let parent = node_of[&drafts[*d].parent.unwrap_or(0)];
                    let mv = drafts[*d].mv.clone().ok_or_else(|| Error::other("a course move without a move"))?;
                    let id = tree.add_move(parent, &mv.uci)?;
                    node_of.insert(*d, id);
                    moves.push(CourseMove { node: id, ..mv });
                    id
                }
            };
            ids.push(id);
        }
        let leaf_node = *ids.last().unwrap_or(&start);
        let ucis = tree.uci_moves_to(leaf_node);
        let name = book.classify(None, &ucis).map(|o| o.name).unwrap_or_else(|| spec.name.clone());
        // Tell lessons with the same opening name apart by the move where
        // they leave the lines before them.
        let title = if seen_titles.contains(&name) {
            let branch = ids.iter().find(|id| !seen_nodes.contains(id)).copied().unwrap_or(leaf_node);
            let pos = tree.position(tree.nodes[branch as usize].parent.unwrap_or(0))?;
            let san = tree.nodes[branch as usize].san.clone().unwrap_or_default();
            format!("{name}: {}", crate::coach::numbered(&pos, &san))
        } else {
            name.clone()
        };
        seen_titles.insert(name);
        seen_nodes.extend(ids.iter().copied());
        lessons.push(Lesson { title, path: ids, reach: drafts[leaf].reach });
    }
    Ok(Course {
        version: COURSE_VERSION,
        name: spec.name.clone(),
        opening_id: spec.opening_id.clone(),
        side: spec.side,
        tree,
        start,
        moves,
        lessons,
        ratings: spec.ratings.clone(),
        since: MODERN_SINCE,
        built_at: now,
        practice: vec![],
        source_url: None,
    })
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::analysis::live::AnalysisLine;
    use crate::db::explorer::ExplorerMove;
    use std::collections::HashMap;
    use std::sync::Mutex;

    /// Explorer and engine answers from tables: positions by their FEN's
    /// board and turn, moves as (san, games).
    #[derive(Default)]
    pub struct Fake {
        pub masters: HashMap<String, Vec<(&'static str, u64)>>,
        pub club: HashMap<String, Vec<(&'static str, u64)>>,
        /// Moves the engine thinks are bad, by SAN: the mover's win% after them.
        pub bad: HashMap<&'static str, f64>,
        pub looked_up: Mutex<usize>,
    }

    fn key(fen: &str) -> String {
        fen.split(' ').take(2).collect::<Vec<_>>().join(" ")
    }

    pub fn fen_after(sans: &str) -> String {
        let mut pos = Chess::default();
        for san in sans.split_whitespace() {
            let m = parse_san(&pos, san).unwrap();
            pos.play_unchecked(m);
        }
        key(&fen_of(&pos))
    }

    fn answer(fen: &str, table: &[(&'static str, u64)]) -> ExplorerResult {
        let pos = parse_fen(fen).unwrap();
        let moves: Vec<ExplorerMove> = table
            .iter()
            .map(|(san, games)| {
                let m = parse_san(&pos, san).unwrap();
                ExplorerMove {
                    uci: uci_of(m),
                    san: san.to_string(),
                    games: *games,
                    white: games / 3,
                    draws: games / 3,
                    black: games / 3,
                    avg_rating: None,
                }
            })
            .collect();
        ExplorerResult {
            source: "fake".into(),
            fen: fen.into(),
            total: moves.iter().map(|m| m.games).sum(),
            white: 0,
            draws: 0,
            black: 0,
            moves,
            opening: None,
        }
    }

    impl Source for Fake {
        fn masters(&self, fen: &str) -> impl Future<Output = Result<ExplorerResult>> + Send {
            let r = answer(fen, self.masters.get(&key(fen)).map(Vec::as_slice).unwrap_or(&[]));
            async move { Ok(r) }
        }
        fn club(&self, fen: &str) -> impl Future<Output = Result<ExplorerResult>> + Send {
            let r = answer(fen, self.club.get(&key(fen)).map(Vec::as_slice).unwrap_or(&[]));
            async move { Ok(r) }
        }
        fn engine(&self, fen: &str) -> impl Future<Output = Result<CoachAnalysis>> + Send {
            // Every move is equal (50%) except the bad ones; the "best" line
            // is the first legal move in the masters table, else any move.
            let pos = parse_fen(fen).unwrap();
            let mover = pos.turn();
            let moves = pos.legal_moves();
            let lines: Vec<AnalysisLine> = moves
                .iter()
                .map(|m| {
                    let san = san_of(&pos, *m);
                    let mover_win = self.bad.get(san.as_str()).copied().unwrap_or(50.0);
                    let white = if mover == Color::White { mover_win } else { 100.0 - mover_win };
                    AnalysisLine {
                        multipv: 1,
                        depth: 18,
                        seldepth: None,
                        nodes: 0.0,
                        nps: None,
                        score: None,
                        wdl: None,
                        white_win: Some(white),
                        pv: vec![uci_of(*m)],
                        san: vec![san],
                    }
                })
                .collect();
            let mut lines = lines;
            lines.sort_by(|a, b| {
                let w = |l: &AnalysisLine| if mover == Color::White { l.white_win.unwrap() } else { 100.0 - l.white_win.unwrap() };
                w(b).total_cmp(&w(a))
            });
            let r = CoachAnalysis { fen: fen.into(), lines };
            async move { Ok(r) }
        }
        fn progress(&self, done: usize, _: &str) {
            *self.looked_up.lock().unwrap() = done;
        }
    }

    fn spec(side: Side, root: &str) -> CourseSpec {
        CourseSpec {
            name: "Test".into(),
            opening_id: None,
            side,
            root: crate::study::catalog::uci_moves(root).unwrap(),
            plan: vec![],
            ratings: vec![1600, 1800],
        }
    }

    fn line(course: &Course, lesson: &Lesson) -> String {
        lesson.path.iter().map(|n| course.tree.nodes[*n as usize].san.clone().unwrap_or_default()).collect::<Vec<_>>().join(" ")
    }

    /// The Caro-Kann as Black: White's common replies at club level are
    /// covered; Black answers with today's master moves.
    pub fn caro_fake() -> Fake {
        let mut f = Fake::default();
        f.club.insert(fen_after("e4 c6"), vec![("d4", 700), ("Nc3", 150), ("Nf3", 100), ("c4", 50)]);
        f.masters.insert(fen_after("e4 c6 d4"), vec![("d5", 900), ("g6", 50)]);
        f.masters.insert(fen_after("e4 c6 Nc3"), vec![("d5", 300)]);
        f.masters.insert(fen_after("e4 c6 Nf3"), vec![("d5", 200)]);
        f.club.insert(fen_after("e4 c6 d4 d5"), vec![("e5", 400), ("Nc3", 300), ("exd5", 200), ("f3", 100)]);
        f.masters.insert(fen_after("e4 c6 d4 d5 e5"), vec![("Bf5", 800), ("c5", 200)]);
        f.masters.insert(fen_after("e4 c6 d4 d5 Nc3"), vec![("dxe4", 700)]);
        f.masters.insert(fen_after("e4 c6 d4 d5 exd5"), vec![("cxd5", 500)]);
        f
    }

    #[tokio::test]
    async fn a_course_covers_the_common_replies_with_todays_answers() {
        let f = caro_fake();
        let course = build(&f, &spec(Side::Black, "e4 c6"), 0).await.unwrap();
        let lines: Vec<String> = course.lessons.iter().map(|l| line(&course, l)).collect();
        // The most common line first: 3.e5 (40% of the 70% after 2.d4).
        assert_eq!(lines[0], "d4 d5 e5 Bf5", "{lines:?}");
        assert!(lines.contains(&"d4 d5 Nc3 dxe4".to_string()), "{lines:?}");
        assert!(lines.contains(&"d4 d5 exd5 cxd5".to_string()), "{lines:?}");
        // 2.Nc3 (15%) gets its own lesson; 2.c4 (5%) is only mentioned.
        assert!(lines.iter().any(|l| l.starts_with("Nc3 d5")), "{lines:?}");
        assert!(!lines.iter().any(|l| l.starts_with("c4")), "{lines:?}");
        let nc3 = course.moves_after(course.start).into_iter().find(|m| m.san == "Nc3").unwrap();
        assert!(nc3.others.iter().any(|o| o.san == "c4"));
        // Reach: 3.e5 is met in 0.7 × 0.4 of the games.
        assert!((course.lessons[0].reach - 0.28).abs() < 1e-9);
        // The learner's moves are today's master moves.
        let bf5 = course.moves.iter().find(|m| m.san == "Bf5").unwrap();
        assert_eq!(bf5.choice, Some(Choice::Masters));
        assert!((bf5.masters_share.unwrap() - 0.8).abs() < 1e-9);
        assert!(course.lessons.len() <= MAX_LESSONS);
        // Every lesson ends on the learner's move.
        for l in &course.lessons {
            assert!(course.move_at(*l.path.last().unwrap()).unwrap().by_learner, "{}", line(&course, l));
        }
    }

    #[tokio::test]
    async fn an_unsound_popular_move_gives_way_to_a_sound_one() {
        let mut f = caro_fake();
        // Masters' favourite 3...Bf5 is (in this test) a mistake.
        f.bad.insert("Bf5", 30.0);
        let course = build(&f, &spec(Side::Black, "e4 c6"), 0).await.unwrap();
        let after_e5 = course.moves.iter().find(|m| m.san == "e5" && !m.by_learner).unwrap();
        let answer = course.moves_after(after_e5.node);
        assert_eq!(answer[0].san, "c5");
        assert_eq!(answer[0].choice, Some(Choice::Masters));
    }

    #[tokio::test]
    async fn a_system_opening_follows_its_plan() {
        let mut f = Fake::default();
        f.club.insert(fen_after("d4"), vec![("d5", 600), ("Nf6", 400)]);
        // Masters prefer 2.c4, but the London plays 2.Bf4.
        f.masters.insert(fen_after("d4 d5"), vec![("c4", 900), ("Bf4", 100)]);
        f.masters.insert(fen_after("d4 Nf6"), vec![("c4", 900), ("Bf4", 100)]);
        let mut s = spec(Side::White, "d4");
        s.plan = vec!["Bf4".into(), "e3".into()];
        let course = build(&f, &s, 0).await.unwrap();
        for m in course.moves.iter().filter(|m| m.by_learner) {
            assert_eq!(m.san, "Bf4");
            assert_eq!(m.choice, Some(Choice::Plan));
        }
    }

    #[tokio::test]
    async fn the_course_becomes_a_book_for_playing_it_out() {
        let course = build(&caro_fake(), &spec(Side::Black, "e4 c6"), 0).await.unwrap();
        let book = course.book();
        // From the initial position: the opening's moves first.
        let start = book.iter().find(|e| e.key.starts_with("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w")).unwrap();
        assert_eq!(start.moves.iter().map(|m| m.san.as_str()).collect::<Vec<_>>(), vec!["e4"]);
        // White's replies after 1.e4 c6, weighted by how often they're played.
        let after_c6 = book.iter().find(|e| e.moves.iter().any(|m| m.san == "d4") && e.moves.len() > 1).unwrap();
        let d4 = after_c6.moves.iter().find(|m| m.san == "d4").unwrap();
        assert!((d4.weight - 0.7).abs() < 1e-9);
    }

    #[test]
    fn the_rating_band_is_the_learners_bucket_and_the_next() {
        assert_eq!(rating_band(Some(1650.0)), vec![1600, 1800]);
        assert_eq!(rating_band(Some(900.0)), vec![0, 1000]);
        assert_eq!(rating_band(Some(2700.0)), vec![2500]);
        assert_eq!(rating_band(None), vec![1600, 1800]);
    }
}
