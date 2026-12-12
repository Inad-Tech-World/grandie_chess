//! Placing the moves written in a chapter on boards.
//!
//! A book's text walks through games: the game's own moves, side lines in
//! brackets or in passing, positions from diagrams, and moves that are only
//! talked about. Nothing in the text says which is which, so every run of
//! moves is tried against the positions it could belong to, and it is placed
//! only where the moves are legal:
//!
//! - A numbered run ("12...Qxd5 13.Nf3") is anchored by its number: it can
//!   continue the game, continue or replace part of the line being
//!   discussed, start a new game from the first move, or start from a
//!   diagram. Where several of these are legal, the kind of run decides: the
//!   game's own moves are usually bold, or stand at the start of a paragraph.
//! - A run without a number continues from where the text is.
//! - A single move without a number is something talked about ("...b5 is
//!   coming"): it is drawn as an arrow and changes nothing.
//! - What fits nowhere stays as text, and the next numbered run anchors
//!   itself afresh, so one failure doesn't spread.

use std::collections::HashMap;

use shakmaty::{Chess, Color, Move, Position};

use super::notation::{find_move, MovePattern, PieceMap};
use super::text::sentences;
use super::tokens::{is_transparent, tokenize, tokenize_from, Tok, TokKind};
use super::{Block, BookGame, ChapterContent, NodeRef, RawBlock, Run, Span};
use crate::game::position::{fen_of, parse_fen, san_of, uci_of, START_FEN};
use crate::game::tree::GameTree;

/// A diagram that matched no position of the game waits this many blocks
/// for the text to reach it.
const DIAGRAM_REACH: usize = 3;

/// How many of the lines just followed can be taken up again by a move
/// number.
const RECENT_LINES: usize = 6;

/// A bracket may go on over this many paragraphs (a side line broken by a
/// page or a diagram) before it is taken to have been left open by mistake.
const BRACKET_PARAGRAPHS: usize = 3;

struct Game {
    tree: GameTree,
    /// The position after each node, by node id.
    positions: Vec<Chess>,
    /// Half-moves played before the first position: 0 for a game from the
    /// start, 45 for a fragment whose first move is "23...".
    base_ply: u32,
    /// The end of the game's own line so far.
    main_head: u32,
    from_start: bool,
    /// Its moves have their real numbers: it didn't start from a diagram
    /// with a line that had none.
    numbered: bool,
    title: Option<String>,
}

impl Game {
    fn new(fen: &str, base_ply: u32, title: Option<String>) -> Option<Game> {
        let pos = parse_fen(fen).ok()?;
        let tree = GameTree::new(Some(&fen_of(&pos))).ok()?;
        Some(Game { tree, positions: vec![pos], base_ply, main_head: 0, from_start: fen == START_FEN, numbered: true, title })
    }

    fn ply(&self, node: u32) -> u32 {
        self.base_ply + self.tree.nodes[node as usize].ply
    }

    fn parent(&self, node: u32) -> Option<u32> {
        self.tree.nodes[node as usize].parent
    }

    /// The node on the way back from `node` to the start after which
    /// `ply` half-moves have been played.
    fn ancestor_at(&self, mut node: u32, ply: u32) -> Option<u32> {
        loop {
            match self.ply(node).cmp(&ply) {
                std::cmp::Ordering::Equal => return Some(node),
                std::cmp::Ordering::Less => return None,
                std::cmp::Ordering::Greater => node = self.parent(node)?,
            }
        }
    }

    fn descends_from(&self, mut node: u32, ancestor: u32) -> bool {
        loop {
            if node == ancestor {
                return true;
            }
            match self.parent(node) {
                Some(p) => node = p,
                None => return false,
            }
        }
    }

    /// The moves of `patterns` that can be played one after another from
    /// `from` (it stops at the first that isn't legal).
    fn legal_prefix(&self, from: u32, patterns: &[&MovePattern]) -> Vec<Move> {
        let mut pos = self.positions[from as usize].clone();
        let mut moves = Vec::new();
        for pattern in patterns {
            let Some(m) = find_move(&pos, pattern) else { break };
            pos.play_unchecked(m);
            moves.push(m);
        }
        moves
    }

    /// Play `m` after `parent`: the child that already has this move, or a
    /// new one.
    fn play(&mut self, parent: u32, m: Move) -> u32 {
        let pos = &self.positions[parent as usize];
        let (uci, san) = (uci_of(m), san_of(pos, m));
        let mut next = pos.clone();
        next.play_unchecked(m);
        let id = self.tree.add_applied(parent, &uci, &san, fen_of(&next));
        if id as usize == self.positions.len() {
            self.positions.push(next);
        }
        id
    }

    /// Make `node` (and the way to it) the game's own line: each move on the
    /// way becomes its parent's first continuation.
    fn make_main(&mut self, node: u32) {
        let mut at = node;
        while let Some(parent) = self.parent(at) {
            let children = &mut self.tree.nodes[parent as usize].children;
            if let Some(i) = children.iter().position(|c| *c == at) {
                children[..=i].rotate_right(1);
            }
            at = parent;
        }
        self.main_head = node;
    }

    fn board(&self, node: u32) -> &str {
        self.tree.nodes[node as usize].fen.split(' ').next().unwrap_or("")
    }
}

/// Castling rights a diagram can't show: assumed when king and rook stand
/// on their first squares.
fn assumed_castling(board: &str) -> String {
    let rows: Vec<Vec<char>> =
        board.split('/').map(|row| row.chars().flat_map(|c| c.to_digit(10).map_or(vec![c], |n| vec![' '; n as usize])).collect()).collect();
    let at = |rank: usize, file: usize| rows.get(rank).and_then(|r| r.get(file)).copied().unwrap_or(' ');
    let mut rights = String::new();
    if at(7, 4) == 'K' {
        if at(7, 7) == 'R' {
            rights.push('K');
        }
        if at(7, 0) == 'R' {
            rights.push('Q');
        }
    }
    if at(0, 4) == 'k' {
        if at(0, 7) == 'r' {
            rights.push('k');
        }
        if at(0, 0) == 'r' {
            rights.push('q');
        }
    }
    if rights.is_empty() {
        "-".into()
    } else {
        rights
    }
}

/// A full position from a diagram's board, with what the moves after it say
/// about whose turn it is and which move it is.
pub fn fen_from_board(board: &str, black_to_move: bool, fullmove: u32) -> String {
    let turn = if black_to_move { 'b' } else { 'w' };
    let with_rights = format!("{board} {turn} {} - 0 {fullmove}", assumed_castling(board));
    if parse_fen(&with_rights).is_ok() {
        with_rights
    } else {
        format!("{board} {turn} - - 0 {fullmove}")
    }
}

/// Where a move of the text ended up.
#[derive(Debug, Clone, PartialEq)]
enum Placement {
    Move(NodeRef),
    Mention { fen: String, uci: String },
    Unplaced,
}

/// One move of a run, by its token.
struct RunMove {
    tok: usize,
}

/// Moves that follow each other in the text with nothing but spaces, move
/// numbers and marks between them.
struct MoveRun {
    moves: Vec<RunMove>,
    /// Half-moves played before the first move, when a number says so.
    start: Option<u32>,
    /// Written as Black's ("...Nf6"), when there is no number.
    black: bool,
    /// It reads as the game itself rather than a remark: bold, or standing
    /// at the start of a paragraph outside brackets.
    main_class: bool,
    /// The start is where the last paragraph's line stopped: the paragraph
    /// opens with a move without a number ("Bd7 18.0-0 Qd4+" after a page
    /// break in "…17.h3").
    carried_over: bool,
    /// In a caption naming the position a diagram shows: a move that was
    /// played, never a threat.
    in_caption: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Anchor {
    MainNext,
    CursorNext,
    CursorAncestor,
    Scope,
    MainAncestor,
    /// A line the text was following a little earlier, taken up again.
    Tip,
    NewGame,
    Diagram,
}

#[derive(Clone)]
struct PendingDiagram {
    /// Index of its block in the output.
    block: usize,
    board: String,
    /// The caption says Black is to move.
    black_hint: Option<bool>,
    age: usize,
}

struct Resolver<'a> {
    map: &'a PieceMap,
    /// Bold marks the games' own moves in this chapter.
    bold_is_main: bool,
    games: Vec<Game>,
    current: Option<usize>,
    /// Where the text is in the current game.
    cursor: u32,
    /// The cursor when each open bracket began.
    scopes: Vec<u32>,
    /// Paragraphs that ended with a bracket still open.
    open_paragraphs: usize,
    /// Where the last few numbered lines of the current game ended, the
    /// latest first. An author who leaves a line for a remark ("by neglecting
    /// 4...d6 he allows...") takes it up again by its move number.
    tips: Vec<u32>,
    /// A heading or a result came since the last move: a new game may start.
    boundary: bool,
    heading: Option<String>,
    pending: Option<PendingDiagram>,
    /// The last diagram with a known board: the position "the diagram"
    /// means, for as long as the text keeps starting lines from it. A line
    /// can start from it again, with either side to move.
    reference: Option<PendingDiagram>,
    /// The reference diagram already has a game tied to it.
    reference_used: bool,
    /// The half-moves played before the reference diagram's position, once
    /// a line from it (or the game) says so. Lines are started from it again
    /// only at that move: "2 Kf6 Kb6" in a remark is not a line from a
    /// diagram whose solution began "1 Kf5".
    reference_ply: Option<u32>,
    /// Diagrams by the label printed at them ("ex3-10").
    labelled: HashMap<String, PendingDiagram>,
    /// A label just read, waiting for its diagram: (label, blocks ago).
    label_waiting: Option<(String, usize)>,
    /// A diagram just shown, waiting for its label: (diagram, blocks ago).
    diagram_waiting: Option<(PendingDiagram, usize)>,
    /// A picture whose position isn't known, waiting for a caption that
    /// names it ("Position after: 8.g4!"): (its block, blocks ago).
    picture_waiting: Option<(usize, usize)>,
    /// The last paragraph ended with a line of moves on the board.
    line_open: bool,
    out: Vec<Block>,
}

/// A caption naming the move a diagram shows: "Position after: 8.g4!",
/// "After 13...Qc7", "Stellung nach 12.e5".
fn position_caption(text: &str) -> bool {
    let lower = text.trim().to_lowercase();
    if lower.chars().count() > 48 {
        return false;
    }
    [
        "position after",
        "the position after",
        "diagram after",
        "after",
        "stellung nach",
        "nach",
        "position après",
        "après",
        "posición tras",
        "posición después de",
        "tras",
        "positie na",
        "posizione dopo",
        "dopo",
    ]
    .iter()
    .any(|prefix| {
        lower.strip_prefix(prefix).is_some_and(|rest| rest.starts_with([' ', ':']) && rest.contains(|c: char| c.is_ascii_digit()))
    })
}

/// A line that only names a diagram or an exercise ("Ex. 3-10", "Diagram
/// 12", "Position 4.2"), as a key: "ex3-10". Books print the same label at
/// the diagram and where its moves are given (a solution, often pages
/// later).
pub(crate) fn diagram_label(text: &str) -> Option<String> {
    let t = text.trim().trim_end_matches([':', '.', ')']);
    if t.is_empty() || t.chars().count() > 18 {
        return None;
    }
    let lower = t.to_lowercase();
    let digits_at = lower.find(|c: char| c.is_ascii_digit())?;
    let word = lower[..digits_at].trim().trim_end_matches('.').trim();
    let number = &lower[digits_at..];
    let known_word = matches!(
        word,
        "ex" | "exercise" | "diagram" | "diag" | "position" | "pos" | "puzzle" | "problem" | "test" | "study" | "no" | "nr" | "#"
    );
    // A bare number is a label only with a second part ("3-10"): "17" alone
    // is too often just a number.
    let parts: Vec<&str> = number.split(['-', '.', '/', '–']).collect();
    let numeric = parts.iter().all(|p| !p.is_empty() && p.len() <= 3 && p.chars().all(|c| c.is_ascii_digit()));
    if !numeric
        || parts.len() > 3
        || !(known_word || (word.is_empty() && parts.len() == 2 && number.contains('-') && parts.iter().any(|p| *p != "0" && *p != "1")))
    {
        return None;
    }
    let word = match word {
        "exercise" => "ex",
        "diag" => "diagram",
        w => w,
    };
    Some(format!("{word}{}", parts.join("-")))
}

fn side_hint(caption: Option<&str>) -> Option<bool> {
    let c = caption?.to_lowercase();
    if c.contains("black to") || c.contains("black's move") {
        Some(true)
    } else if c.contains("white to") || c.contains("white's move") {
        Some(false)
    } else {
        None
    }
}

impl Resolver<'_> {
    fn game(&self) -> Option<&Game> {
        self.current.map(|g| &self.games[g])
    }

    fn set_diagram(&mut self, block: usize, fen: String, node: NodeRef) {
        if let Some(Block::Diagram { fen: f, node: n, .. }) = self.out.get_mut(block) {
            *f = Some(fen);
            *n = Some(node);
        }
    }

    /// A diagram that waits may show the position just reached.
    fn match_pending(&mut self, game: usize, node: u32) {
        let Some(pending) = &self.pending else { return };
        if self.games[game].board(node) == pending.board {
            let fen = self.games[game].tree.nodes[node as usize].fen.clone();
            let block = pending.block;
            self.pending = None;
            self.set_diagram(block, fen, NodeRef { game: game as u32, node });
        }
    }

    fn start_game(&mut self, game: Game, diagram: Option<usize>) -> usize {
        let index = self.games.len();
        if let Some(block) = diagram {
            // The diagram shows the first line that starts from it; a later
            // line from the same diagram leaves it as it is.
            if !self.reference_used || self.pending.as_ref().is_some_and(|p| p.block == block) {
                let fen = game.tree.nodes[0].fen.clone();
                self.set_diagram(block, fen, NodeRef { game: index as u32, node: 0 });
            }
            self.reference_used = true;
            if game.numbered {
                self.reference_ply.get_or_insert(game.base_ply);
            }
            self.pending = None;
        }
        self.games.push(game);
        self.current = Some(index);
        self.cursor = 0;
        self.scopes.clear();
        self.tips.clear();
        index
    }

    /// Play `moves` from `from` in game `g`, recording where each landed.
    fn play_line(&mut self, g: usize, from: u32, moves: &[Move], run: &MoveRun, placed: &mut [Option<Placement>]) -> u32 {
        let mut at = from;
        for (m, rm) in moves.iter().zip(&run.moves) {
            at = self.games[g].play(at, *m);
            placed[rm.tok] = Some(Placement::Move(NodeRef { game: g as u32, node: at }));
            self.match_pending(g, at);
        }
        at
    }

    fn fit(&self, anchor: Anchor, main_class: bool) -> u8 {
        let new_game = if self.boundary { 2 } else { u8::from(main_class) };
        match (anchor, main_class) {
            (Anchor::NewGame | Anchor::Diagram, _) => new_game,
            (Anchor::MainNext, true) => 2,
            (Anchor::MainAncestor | Anchor::CursorNext, true) => 1,
            (_, true) => 0,
            (Anchor::CursorNext | Anchor::CursorAncestor, false) => 2,
            (_, false) => 1,
        }
    }

    /// The diagram lines can start from: one still waiting for its moves,
    /// or else the last one shown.
    fn diagram(&self) -> Option<&PendingDiagram> {
        self.pending.as_ref().or(self.reference.as_ref())
    }

    /// A game starting from that diagram, with `black` to move.
    fn diagram_game(&self, black: bool, start: u32) -> Option<Game> {
        let fen = fen_from_board(&self.diagram()?.board, black, start / 2 + 1);
        Game::new(&fen, start, self.heading.clone())
    }

    fn numbered(&mut self, run: &MoveRun, patterns: &[&MovePattern], start: u32, placed: &mut [Option<Placement>]) {
        // (anchor, node) pairs in the order they are preferred on a tie.
        let mut anchors: Vec<(Anchor, u32)> = Vec::new();
        if let Some(game) = self.game() {
            let mut add = |anchor: Anchor, node: Option<u32>| {
                if let Some(node) = node.filter(|n| !anchors.iter().any(|(_, other)| other == n)) {
                    anchors.push((anchor, node));
                }
            };
            add(Anchor::MainNext, Some(game.main_head).filter(|n| game.ply(*n) == start));
            add(Anchor::CursorNext, Some(self.cursor).filter(|n| game.ply(*n) == start));
            add(Anchor::CursorAncestor, game.ancestor_at(self.cursor, start));
            for scope in self.scopes.iter().rev() {
                add(Anchor::Scope, game.ancestor_at(*scope, start));
            }
            add(Anchor::MainAncestor, game.ancestor_at(game.main_head, start));
            for tip in &self.tips {
                add(Anchor::Tip, game.ancestor_at(*tip, start));
            }
        }

        // "Black is threatened by 5.Nxe5", said right after White's fourth
        // move: the side that just moved, named with the next number. That is
        // a threat (an arrow on the board), not a move of some other line —
        // unless the game itself goes on with it, or the reply in between is
        // already there.
        if let ([pattern], false, false, Some(game)) = (patterns, run.main_class, run.in_caption, self.game()) {
            let cursor = self.cursor;
            let goes_on = anchors.iter().any(|(anchor, node)| {
                (*anchor == Anchor::MainNext || game.parent(*node) == Some(cursor)) && !game.legal_prefix(*node, patterns).is_empty()
            });
            if game.ply(cursor) + 1 == start && !goes_on {
                let again = game.positions[cursor as usize].clone().swap_turn().ok();
                if let Some((pos, m)) = again.and_then(|pos| find_move(&pos, pattern).map(|m| (pos, m))) {
                    placed[run.moves[0].tok] = Some(Placement::Mention { fen: fen_of(&pos), uci: uci_of(m) });
                    return;
                }
            }
        }

        // (whole run legal, legal moves up to four, fit, earlier is better)
        type Score = (bool, usize, u8, std::cmp::Reverse<usize>);
        /// A place the run could go: the moves legal there, and the game to
        /// start when it isn't the current one.
        struct Choice {
            score: Score,
            anchor: Anchor,
            node: u32,
            moves: Vec<Move>,
            new_game: Option<Game>,
        }
        let mut best: Option<Choice> = None;
        let mut consider = |score: Score, anchor: Anchor, node: u32, moves: Vec<Move>, new_game: Option<Game>| {
            if !moves.is_empty() && best.as_ref().is_none_or(|b| score > b.score) {
                best = Some(Choice { score, anchor, node, moves, new_game });
            }
        };
        let score =
            |moves: &[Move], fit: u8, order: usize| (moves.len() == patterns.len(), moves.len().min(4), fit, std::cmp::Reverse(order));
        for (order, (anchor, node)) in anchors.iter().enumerate() {
            let moves = self.game().map(|g| g.legal_prefix(*node, patterns)).unwrap_or_default();
            consider(score(&moves, self.fit(*anchor, run.main_class), order), *anchor, *node, moves, None);
        }
        // A new game from the first move: when there is no game yet, after a
        // heading or a result, or when the current one didn't start there.
        // (Otherwise "1.e4" restates the current game from its start, which
        // the anchors above cover.)
        if start == 0 && (self.boundary || self.game().is_none_or(|g| !g.from_start)) {
            if let Some(game) = Game::new(START_FEN, 0, self.heading.clone()) {
                let moves = game.legal_prefix(0, patterns);
                consider(score(&moves, self.fit(Anchor::NewGame, run.main_class), anchors.len()), Anchor::NewGame, 0, moves, Some(game));
            }
        }
        // From the diagram: one waiting for its moves, or the last one shown
        // ("in the position of the diagram, with Black to move, ...").
        let at_its_move = self.pending.is_some() || self.reference_ply.is_none_or(|ply| start.abs_diff(ply) <= 1);
        if let Some(game) = self.diagram_game(start % 2 == 1, start).filter(|_| at_its_move) {
            let moves = game.legal_prefix(0, patterns);
            let fit = if self.pending.is_some() { self.fit(Anchor::Diagram, run.main_class) } else { 0 };
            consider(score(&moves, fit, anchors.len() + 1), Anchor::Diagram, 0, moves, Some(game));
        }

        let Some(Choice { anchor, node, moves, new_game, .. }) = best else { return };
        let (g, from) = match new_game {
            Some(game) => {
                let block = self.diagram().map(|p| p.block).filter(|_| anchor == Anchor::Diagram);
                (self.start_game(game, block), 0)
            }
            None => (self.current.expect("an anchor in the current game"), node),
        };
        let last = self.play_line(g, from, &moves, run, placed);
        self.cursor = last;
        self.boundary = false;
        self.tips.retain(|t| *t != last);
        self.tips.insert(0, last);
        self.tips.truncate(RECENT_LINES);
        let game = &mut self.games[g];
        // The game's own line moves on when a run that reads as the game
        // continues it — also from a move that was first met in passing. A
        // new game's first run is its line whatever it looks like.
        let continues_game = anchor == Anchor::MainNext || (anchor != Anchor::MainAncestor && game.descends_from(from, game.main_head));
        // Where bold marks the game's own moves, a bold run is the game's line
        // wherever it goes: "a) 3...c6, 3...e5, 3...Nh5" in bold names the
        // lines to come, and the bold "3...Nh5" further on takes the game
        // there. (A bold run that only repeats the line so far leaves it.)
        let bold_line = self.bold_is_main && !game.descends_from(game.main_head, last);
        if matches!(anchor, Anchor::NewGame | Anchor::Diagram) || (run.main_class && (continues_game || bold_line)) {
            game.make_main(last);
        }
    }

    fn unnumbered(&mut self, run: &MoveRun, patterns: &[&MovePattern], placed: &mut [Option<Placement>]) {
        let Some(g) = self.current else {
            return self.start_from_diagram(run, patterns, placed);
        };
        let cursor = self.cursor;
        if patterns.len() == 1 {
            // One move on its own is talked about, not played.
            match self.mention(g, patterns[0], run.black) {
                Some(p) => placed[run.moves[0].tok] = Some(p),
                None => self.start_from_diagram(run, patterns, placed),
            }
            return;
        }
        // Several moves: a line from where the text is, or instead of the
        // move just played. It is shown, and the text stays where it was.
        let game = &self.games[g];
        let from_here = game.legal_prefix(cursor, patterns);
        let from_parent = game.parent(cursor).map(|p| (p, game.legal_prefix(p, patterns)));
        let (from, moves) = match from_parent {
            Some((p, moves)) if moves.len() > from_here.len() => (p, moves),
            _ => (cursor, from_here),
        };
        if moves.len() == patterns.len() || moves.len() >= 2 {
            self.play_line(g, from, &moves, run, placed);
            return;
        }
        self.start_from_diagram(run, patterns, placed);
        if placed[run.moves[0].tok].is_none() {
            // Not a line: a list of moves ("Nf3, Bg5 or Qd2 are all good"),
            // each talked about on its own.
            for (rm, pattern) in run.moves.iter().zip(patterns) {
                placed[rm.tok] = self.mention(g, pattern, run.black);
            }
        }
    }

    /// A move that is talked about, as an arrow on the position it belongs
    /// to: where the text is, the position before the last move (an
    /// alternative to it), or the same position with the other side to move
    /// (an idea, a threat).
    fn mention(&self, g: usize, pattern: &MovePattern, black: bool) -> Option<Placement> {
        let game = &self.games[g];
        let here = &game.positions[self.cursor as usize];
        let mention = |pos: &Chess| find_move(pos, pattern).map(|m| Placement::Mention { fen: fen_of(pos), uci: uci_of(m) });
        // Written as Black's ("...b5") with White to move: not a move here.
        let wrong_side = black && here.turn() == Color::White;
        (!wrong_side)
            .then(|| mention(here))
            .flatten()
            .or_else(|| game.parent(self.cursor).and_then(|p| mention(&game.positions[p as usize])))
            .or_else(|| here.clone().swap_turn().ok().and_then(|flipped| mention(&flipped)))
    }

    /// Moves without a number right after a diagram start from it, if the
    /// whole run is legal there.
    fn start_from_diagram(&mut self, run: &MoveRun, patterns: &[&MovePattern], placed: &mut [Option<Placement>]) {
        // Only a diagram still waiting for its moves: a line without a
        // number says too little to restart from an old one.
        let Some(pending) = &self.pending else { return };
        let block = pending.block;
        let sides = match (run.black, pending.black_hint) {
            (true, _) => vec![true],
            (false, Some(black)) => vec![black, !black],
            (false, None) => vec![false, true],
        };
        for black in sides {
            let Some(mut game) = self.diagram_game(black, u32::from(black)) else { continue };
            game.numbered = false;
            let moves = game.legal_prefix(0, patterns);
            if moves.len() == patterns.len() {
                let g = self.start_game(game, Some(block));
                let last = self.play_line(g, 0, &moves, run, placed);
                self.cursor = last;
                self.games[g].make_main(last);
                self.boundary = false;
                return;
            }
        }
    }

    fn run(&mut self, run: MoveRun, toks: &[Tok], placed: &mut [Option<Placement>]) {
        let patterns: Vec<&MovePattern> = run
            .moves
            .iter()
            .filter_map(|m| match &toks[m.tok].kind {
                TokKind::Move { pattern, .. } => Some(pattern),
                _ => None,
            })
            .collect();
        // A single move carried over is still just a move talked about.
        let start = run.start.filter(|_| !run.carried_over || run.moves.len() > 1);
        match start {
            Some(start) => self.numbered(&run, &patterns, start, placed),
            None => self.unnumbered(&run, &patterns, placed),
        }
        for m in &run.moves {
            placed[m.tok].get_or_insert(Placement::Unplaced);
        }
    }

    fn paragraph(&mut self, runs: &[Run], page: Option<u32>) {
        let text: String = runs.iter().map(|r| r.text.as_str()).collect();
        let in_caption = position_caption(&text);
        // Where a line left open by the last paragraph goes on from.
        let open_at = (self.line_open && self.scopes.is_empty()).then(|| self.game().map(|g| g.ply(self.cursor))).flatten();
        let mut toks = tokenize(&text, self.map);
        if let Some(open) = open_at {
            // A pawn's move opening the paragraph ("f6 6.d4") goes on with
            // the line when more of it follows; on its own a square is prose.
            let again = tokenize_from(&text, self.map, true);
            let words: Vec<&TokKind> = again
                .iter()
                .filter(|t| !(matches!(t.kind, TokKind::Text) && is_transparent(&text[t.start..t.end])))
                .map(|t| &t.kind)
                .take(2)
                .collect();
            let goes_on = match words.as_slice() {
                [TokKind::Move { .. }, TokKind::Move { .. }] => true,
                [TokKind::Move { .. }, TokKind::Number { number, black }] => (number - 1) * 2 + u32::from(*black) == open + 1,
                _ => false,
            };
            if goes_on {
                toks = again;
            }
        }
        let bold_at = |offset: usize| {
            let mut end = 0;
            runs.iter()
                .find(|r| {
                    end += r.text.len();
                    offset < end
                })
                .is_some_and(|r| r.bold)
        };
        let mut placed: Vec<Option<Placement>> = vec![None; toks.len()];
        let mut current: Option<MoveRun> = None;
        // The half-moves played before the move a number stands in front of.
        let mut number: Option<u32> = None;
        let mut prose_before = false;

        for (i, tok) in toks.iter().enumerate() {
            match &tok.kind {
                TokKind::Number { number: n, black } => {
                    let ply = (n - 1) * 2 + u32::from(*black);
                    // A number that doesn't follow on from the run so far
                    // starts a new one.
                    let continues = current.as_ref().is_some_and(|r| r.start.is_some_and(|s| s + r.moves.len() as u32 == ply));
                    if !continues {
                        if let Some(run) = current.take() {
                            self.run(run, &toks, &mut placed);
                        }
                    }
                    number = Some(ply);
                }
                TokKind::Move { black, .. } => {
                    let carried_over =
                        number.is_none() && !prose_before && i == toks.iter().position(|t| !matches!(t.kind, TokKind::Text)).unwrap_or(i);
                    let carried_over = carried_over && open_at.is_some();
                    let run = current.get_or_insert_with(|| MoveRun {
                        moves: Vec::new(),
                        start: if carried_over { open_at } else { number },
                        black: *black,
                        main_class: if self.bold_is_main { bold_at(tok.start) } else { !prose_before && self.scopes.is_empty() },
                        carried_over,
                        in_caption,
                    });
                    run.moves.push(RunMove { tok: i });
                    number = None;
                }
                TokKind::Text if is_transparent(&text[tok.start..tok.end]) => {}
                // "(3) R-e5; K-d6": a semicolon between a move and the
                // reply to it doesn't end the line.
                TokKind::Semicolon
                    if current.as_ref().is_some_and(|r| r.start.is_some())
                        && toks[i + 1..]
                            .iter()
                            .find(|t| !matches!(t.kind, TokKind::Text) || !text[t.start..t.end].trim().is_empty())
                            .is_some_and(|t| matches!(t.kind, TokKind::Move { black: false, .. })) => {}
                other => {
                    number = None;
                    if let Some(run) = current.take() {
                        self.run(run, &toks, &mut placed);
                    }
                    match other {
                        TokKind::Open => self.scopes.push(self.cursor),
                        TokKind::Close => {
                            if let Some(cursor) = self.scopes.pop() {
                                self.cursor = cursor;
                            }
                        }
                        TokKind::Result => self.boundary = true,
                        _ => {}
                    }
                    prose_before = true;
                }
            }
        }
        if let Some(run) = current.take() {
            self.run(run, &toks, &mut placed);
        }
        // The paragraph stops in the middle of a line when its last words are
        // moves that were played.
        self.line_open = toks
            .iter()
            .enumerate()
            .rev()
            .find(|(_, t)| !(matches!(t.kind, TokKind::Text) && is_transparent(&text[t.start..t.end])))
            .is_some_and(|(i, t)| matches!(t.kind, TokKind::Move { .. }) && matches!(placed[i], Some(Placement::Move(_))));
        // A bracket goes on into the next paragraphs for a while (a side
        // line broken by a page or a diagram), then is taken as closed.
        if self.scopes.is_empty() {
            self.open_paragraphs = 0;
        } else {
            self.open_paragraphs += 1;
            if self.open_paragraphs > BRACKET_PARAGRAPHS {
                self.cursor = self.scopes[0];
                self.scopes.clear();
                self.open_paragraphs = 0;
            }
        }

        // Put the paragraph back together, with its moves marked. A number
        // belongs to the move it stands before.
        let mut spans: Vec<Span> = Vec::new();
        let mut text_from: Option<usize> = None;
        let flush = |spans: &mut Vec<Span>, from: &mut Option<usize>, to: usize| {
            if let Some(start) = from.take() {
                if to > start {
                    spans.push(Span::text(&text[start..to]));
                }
            }
        };
        let numbered_from: Vec<Option<usize>> = {
            let mut starts = vec![None; toks.len()];
            let mut pending: Option<usize> = None;
            for (i, tok) in toks.iter().enumerate() {
                match &tok.kind {
                    TokKind::Number { .. } => pending = Some(tok.start),
                    TokKind::Move { .. } => starts[i] = pending.take(),
                    TokKind::Text if text[tok.start..tok.end].trim().is_empty() => {}
                    _ => pending = None,
                }
            }
            starts
        };
        for (i, tok) in toks.iter().enumerate() {
            match (&tok.kind, &placed[i]) {
                (TokKind::Move { .. }, Some(placement)) => {
                    let start = match placement {
                        Placement::Unplaced => tok.start,
                        _ => numbered_from[i].unwrap_or(tok.start),
                    };
                    flush(&mut spans, &mut text_from, start);
                    let written = text[start..tok.end].to_string();
                    spans.push(match placement {
                        // Where bold marks the game's moves, the text shows them as
                        // the book does.
                        Placement::Move(node) => Span::Move { text: written, node: *node, main: self.bold_is_main && bold_at(tok.start) },
                        Placement::Mention { fen, uci } => Span::Mention { text: written, fen: fen.clone(), uci: uci.clone() },
                        Placement::Unplaced => Span::Unplaced { text: written },
                    });
                }
                _ => {
                    text_from.get_or_insert(tok.start);
                }
            }
        }
        flush(&mut spans, &mut text_from, text.len());
        self.out.push(Block::Para { sentences: sentences(spans), page });
    }

    fn figure(&mut self, image: &Option<String>, board: &Option<String>, caption: &Option<String>, page: Option<u32>) {
        let mut fen = None;
        let mut node = None;
        if let Some(board) = board {
            // The position the text has just reached, or one near it.
            if let (Some(g), Some(game)) = (self.current, self.game()) {
                let mut near = vec![self.cursor, game.main_head];
                near.extend(game.tree.nodes[self.cursor as usize].children.iter().copied());
                let mut at = self.cursor;
                for _ in 0..12 {
                    match game.parent(at) {
                        Some(p) => {
                            near.push(p);
                            at = p;
                        }
                        None => break,
                    }
                }
                if let Some(found) = near.into_iter().find(|n| game.board(*n) == board) {
                    fen = Some(game.tree.nodes[found as usize].fen.clone());
                    node = Some(NodeRef { game: g as u32, node: found });
                }
            }
            if node.is_none() {
                let black_hint = side_hint(caption.as_deref());
                fen = Some(fen_from_board(board, black_hint.unwrap_or(false), 1));
                self.pending = Some(PendingDiagram { block: self.out.len(), board: board.clone(), black_hint, age: 0 });
            }
            let shown = PendingDiagram { block: self.out.len(), board: board.clone(), black_hint: side_hint(caption.as_deref()), age: 0 };
            // The label printed just before the diagram names it; one
            // printed just after it will.
            match (caption.as_deref().and_then(diagram_label), self.label_waiting.take()) {
                // Its own caption names it.
                (Some(label), _) | (None, Some((label, _))) => {
                    self.labelled.insert(label, shown.clone());
                }
                (None, None) => self.diagram_waiting = Some((shown.clone(), 0)),
            }
            self.reference = Some(shown);
            self.reference_used = node.is_some();
            self.reference_ply = node.map(|n| &self.games[n.game as usize]).filter(|g| g.numbered).zip(node).map(|(g, n)| g.ply(n.node));
        }
        // Its own caption may name the move it shows.
        if let Some(named) = caption.as_deref().filter(|c| fen.is_none() && position_caption(c)).and_then(|c| self.named_node(c)) {
            fen = Some(self.games[named.game as usize].tree.nodes[named.node as usize].fen.clone());
            node = Some(named);
        }
        self.picture_waiting = fen.is_none().then_some((self.out.len(), 0));
        self.out.push(Block::Diagram { fen, node, image: image.clone(), caption: caption.clone(), page });
    }

    /// The position a caption names by its last numbered move ("Position
    /// after: 13...exf3"), on the way to where the text is or to the end of
    /// the game's line.
    fn named_node(&self, caption: &str) -> Option<NodeRef> {
        let g = self.current?;
        let game = &self.games[g];
        let mut next_ply = None;
        let mut named = None;
        for tok in tokenize(caption, self.map) {
            match tok.kind {
                TokKind::Number { number, black } => next_ply = Some((number - 1) * 2 + u32::from(black)),
                TokKind::Move { pattern, .. } => {
                    named = next_ply.map(|ply| (ply, pattern));
                    next_ply = next_ply.map(|ply| ply + 1);
                }
                _ => {}
            }
        }
        let (ply, pattern) = named?;
        [self.cursor, game.main_head].into_iter().find_map(|from| {
            let node = game.ancestor_at(from, ply + 1)?;
            let before = &game.positions[game.parent(node)? as usize];
            let m = find_move(before, &pattern)?;
            (game.tree.nodes[node as usize].uci.as_deref() == Some(uci_of(m).as_str())).then_some(NodeRef { game: g as u32, node })
        })
    }

    /// A caption that names a move ("Position after: 8.g4!") under a picture
    /// whose position isn't known: the picture shows the position after it.
    fn caption_names_position(&mut self) {
        let Some((block, _)) = self.picture_waiting.take() else { return };
        let Some(Block::Para { sentences, .. }) = self.out.last() else { return };
        let last_move = sentences.iter().flat_map(|s| &s.spans).rev().find_map(|span| match span {
            Span::Move { node, .. } => Some(Some(*node)),
            Span::Mention { .. } | Span::Unplaced { .. } => Some(None),
            Span::Text { .. } => None,
        });
        if let Some(Some(node)) = last_move {
            let fen = self.games[node.game as usize].tree.nodes[node.node as usize].fen.clone();
            self.set_diagram(block, fen, node);
        }
    }

    fn block(&mut self, block: &RawBlock) {
        if let Some(pending) = &mut self.pending {
            pending.age += 1;
            if pending.age > DIAGRAM_REACH {
                self.pending = None;
            }
        }
        // A label and its diagram stand next to each other.
        if let Some((_, age)) = &mut self.label_waiting {
            *age += 1;
            if *age > 2 {
                self.label_waiting = None;
            }
        }
        if let Some((_, age)) = &mut self.diagram_waiting {
            *age += 1;
            if *age > 2 {
                self.diagram_waiting = None;
            }
        }
        if let Some((_, age)) = &mut self.picture_waiting {
            *age += 1;
            if *age > 2 {
                self.picture_waiting = None;
            }
        }
        match block {
            RawBlock::Heading { level, text, page } => {
                self.line_open = false;
                self.boundary = true;
                self.heading = Some(text.clone());
                self.scopes.clear();
                self.reference = None;
                self.reference_ply = None;
                self.out.push(Block::Heading { level: *level, text: text.clone(), page: *page });
            }
            RawBlock::Para { runs, page } => {
                let text: String = runs.iter().map(|r| r.text.as_str()).collect();
                if let Some(label) = diagram_label(&text) {
                    if let Some(diagram) = self.labelled.get(&label).cloned() {
                        // The moves that follow are this diagram's.
                        self.pending = Some(PendingDiagram { age: 0, ..diagram.clone() });
                        self.reference = Some(diagram);
                        self.reference_used = true;
                        self.reference_ply = None;
                        self.boundary = true;
                        self.scopes.clear();
                    } else if let Some((diagram, _)) = self.diagram_waiting.take() {
                        self.labelled.insert(label, diagram);
                    } else {
                        self.label_waiting = Some((label, 0));
                    }
                }
                self.paragraph(runs, *page);
                if position_caption(&text) {
                    self.caption_names_position();
                }
            }
            RawBlock::Figure { image, board, caption, page } => {
                self.line_open = false;
                self.figure(image, board, caption, *page)
            }
        }
    }
}

/// The piece letters this text is written with: the language whose letters
/// make the most of its words into piece moves.
pub fn choose_map(blocks: &[RawBlock]) -> PieceMap {
    let text: String = blocks
        .iter()
        .filter_map(|b| match b {
            RawBlock::Para { runs, .. } => Some(runs.iter().map(|r| r.text.as_str()).collect::<String>()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n");
    let piece_moves = |map: &PieceMap| {
        tokenize(&text, map)
            .iter()
            .filter(|t| matches!(&t.kind, TokKind::Move { pattern, .. } if pattern.role.is_some_and(|r| r != shakmaty::Role::Pawn)))
            .count()
    };
    let mut best = (0, PieceMap::english());
    for map in PieceMap::all() {
        let n = piece_moves(&map);
        if n > best.0 {
            best = (n, map);
        }
    }
    best.1
}

/// Bold marks the games' own moves when some moves are bold and some
/// aren't. (All bold or none bold says nothing.)
fn bold_is_main(blocks: &[RawBlock], map: &PieceMap) -> bool {
    let (mut bold, mut plain) = (0, 0);
    for block in blocks {
        let RawBlock::Para { runs, .. } = block else { continue };
        for run in runs {
            let moves = tokenize(&run.text, map).iter().filter(|t| matches!(t.kind, TokKind::Move { .. })).count();
            if run.bold {
                bold += moves;
            } else {
                plain += moves;
            }
        }
    }
    bold >= 6 && plain >= 3
}

/// A chapter's text with its moves placed.
pub fn content(blocks: &[RawBlock]) -> ChapterContent {
    // Boards drawn in the text are diagrams with a known position.
    let blocks = &super::diagram::lift_text_diagrams(blocks);
    let map = choose_map(blocks);
    let mut resolver = Resolver {
        bold_is_main: bold_is_main(blocks, &map),
        map: &map,
        games: Vec::new(),
        current: None,
        cursor: 0,
        scopes: Vec::new(),
        open_paragraphs: 0,
        tips: Vec::new(),
        boundary: true,
        heading: None,
        pending: None,
        reference: None,
        reference_used: false,
        reference_ply: None,
        labelled: HashMap::new(),
        label_waiting: None,
        diagram_waiting: None,
        picture_waiting: None,
        line_open: false,
        out: Vec::new(),
    };
    for block in blocks {
        resolver.block(block);
    }
    let Resolver { mut games, mut out, bold_is_main, .. } = resolver;
    // The game's own line is each node's first continuation, and its moves
    // are marked in the text (where the book didn't mark them in bold).
    for game in &mut games {
        game.make_main(game.main_head);
    }
    let on_main = |r: &NodeRef| games[r.game as usize].descends_from(games[r.game as usize].main_head, r.node);
    for block in &mut out {
        if let Block::Para { sentences, .. } = block {
            for span in sentences.iter_mut().flat_map(|s| &mut s.spans) {
                if let Span::Move { node, main, .. } = span {
                    if !bold_is_main {
                        *main = on_main(node);
                    }
                }
            }
        }
    }
    let games = games.into_iter().map(|g| BookGame { title: g.title, tree: g.tree }).collect();
    ChapterContent::new(out, games)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::books::Sentence;
    use crate::game::pgn::write_pgn;

    /// A chapter from simple mark-up: paragraphs separated by blank lines,
    /// `**bold**`, `# Heading`, and `[D board]` or `[D]` for a diagram
    /// (with the board when it is known), optionally `[D board | caption]`.
    fn chapter(markup: &str) -> Vec<RawBlock> {
        markup
            .trim()
            .split("\n\n")
            .map(|para| {
                let para = para.trim();
                if let Some(text) = para.strip_prefix("# ") {
                    return RawBlock::Heading { level: 0, text: text.into(), page: None };
                }
                if let Some(d) = para.strip_prefix("[D").and_then(|d| d.strip_suffix(']')) {
                    let (board, caption) = d.split_once('|').map_or((d, None), |(b, c)| (b, Some(c.trim().to_string())));
                    let board = Some(board.trim()).filter(|b| !b.is_empty()).map(str::to_string);
                    return RawBlock::Figure { image: None, board, caption, page: None };
                }
                let runs = para
                    .split("**")
                    .enumerate()
                    .filter(|(_, t)| !t.is_empty())
                    .map(|(i, t)| Run { text: t.replace('\n', " "), bold: i % 2 == 1, italic: false, font: 0 })
                    .collect();
                RawBlock::Para { runs, page: None }
            })
            .collect()
    }

    /// The games as PGN movetext (no headers), for comparing.
    fn games(content: &ChapterContent) -> Vec<String> {
        content
            .games
            .iter()
            .map(|g| write_pgn(&g.tree).lines().filter(|l| !l.starts_with('[') && !l.is_empty()).collect::<Vec<_>>().join(" "))
            .collect()
    }

    fn spans(content: &ChapterContent) -> Vec<&Span> {
        content
            .blocks
            .iter()
            .flat_map(|b| match b {
                Block::Para { sentences, .. } => sentences.iter().flat_map(|s| &s.spans).collect::<Vec<_>>(),
                _ => vec![],
            })
            .collect()
    }

    fn unplaced(content: &ChapterContent) -> Vec<&str> {
        spans(content).into_iter().filter_map(|s| if let Span::Unplaced { text } = s { Some(text.as_str()) } else { None }).collect()
    }

    fn mentions(content: &ChapterContent) -> Vec<(&str, &str)> {
        spans(content)
            .into_iter()
            .filter_map(|s| if let Span::Mention { text, uci, .. } = s { Some((text.as_str(), uci.as_str())) } else { None })
            .collect()
    }

    fn main_moves(content: &ChapterContent) -> String {
        spans(content)
            .into_iter()
            .filter_map(|s| if let Span::Move { text, main: true, .. } = s { Some(text.as_str()) } else { None })
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn bold_marks_the_game_and_prose_holds_the_side_lines() {
        let c = content(&chapter(
            "# Fischer – Spassky\n\n\
             **1.e4 e5 2.Nf3 Nc6 3.Bb5**\n\n\
             The Ruy Lopez. Black could also play 3...Nf6 4.O-O Nxe4 with the Berlin, but the game went\n\n\
             **3...a6 4.Ba4 Nf6**\n\n\
             Here 5.d3 is quiet; Fischer preferred\n\n\
             **5.O-O Be7**",
        ));
        assert_eq!(games(&c), vec!["1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 (3... Nf6 4. O-O Nxe4) 4. Ba4 Nf6 5. O-O (5. d3) 5... Be7 *"]);
        assert_eq!(main_moves(&c), "1.e4 e5 2.Nf3 Nc6 3.Bb5 3...a6 4.Ba4 Nf6 5.O-O Be7");
        assert!(unplaced(&c).is_empty());
        assert_eq!(c.games[0].title.as_deref(), Some("Fischer – Spassky"));
        assert_eq!(c.stats.moves, 14);
        assert_eq!(c.stats.placed, 14);
    }

    #[test]
    fn without_bold_the_start_of_a_paragraph_is_the_game() {
        let c = content(&chapter(
            "1.d4 d5 2.c4 e6\n\n\
             The Queen's Gambit Declined. After 2...dxc4 3.e4 White has the centre.\n\n\
             3.Nc3 Nf6 4.Bg5\n\n\
             A natural pin (4.Nf3 is also good).\n\n\
             4...Be7",
        ));
        assert_eq!(games(&c), vec!["1. d4 d5 2. c4 e6 (2... dxc4 3. e4) 3. Nc3 Nf6 4. Bg5 (4. Nf3) 4... Be7 *"]);
        assert_eq!(main_moves(&c), "1.d4 d5 2.c4 e6 3.Nc3 Nf6 4.Bg5 4...Be7");
    }

    #[test]
    fn a_move_met_in_passing_becomes_the_game_when_the_game_goes_on_from_it() {
        // "12...Be7 is forced" is prose, but the game then continues from it.
        let c = content(&chapter(
            "**1.e4 e5 2.Nf3**\n\n\
             Now 2...Nc6 is the main move, and after it\n\n\
             **3.Bc4 Bc5**",
        ));
        assert_eq!(games(&c), vec!["1. e4 e5 2. Nf3 Nc6 3. Bc4 Bc5 *"]);
        assert_eq!(main_moves(&c), "1.e4 e5 2.Nf3 2...Nc6 3.Bc4 Bc5");
    }

    #[test]
    fn a_line_left_for_a_remark_is_taken_up_again_by_its_number() {
        // The remark names an earlier alternative by number; the line then
        // goes on from where it stopped, not from the alternative.
        let c = content(&chapter(
            "Another example. 1.e4 e5 2.Nf3 Nc6 3.Bc4 Bc5 4.c3 Nf6 5.d4 exd4 6.cxd4 Bb6. By neglecting to play 4...d6 he allows White too much. \
             7.d5 Ne7 8.e5 Ne4 and Black is wedged in.",
        ));
        assert_eq!(unplaced(&c), Vec::<&str>::new());
        assert_eq!(games(&c), ["1. e4 e5 2. Nf3 Nc6 3. Bc4 Bc5 4. c3 Nf6 (4... d6) 5. d4 exd4 6. cxd4 Bb6 7. d5 Ne7 8. e5 Ne4 *"]);

        // The reply is only talked about ("there follows Qxe5"), and the
        // line goes on a move later: from the reply as it was given before.
        let c = content(&chapter(
            "After 1.e4 e5 2.f4 d5 3.exd5 Qxd5 4.Nc3 Qe6 the exchange 5.fxe5 Qxe5+ comes into consideration. However after 5.fxe5 there \
             follows Qxe5 giving check.\n\nIn reality White simply plays 6.Be2 and gains time. 6...Bg4 7.d4 Bxe2 8.Ngxe2 Qe6 9.0-0 and White is ahead.",
        ));
        assert_eq!(unplaced(&c), Vec::<&str>::new());
        assert_eq!(games(&c), ["1. e4 e5 2. f4 d5 3. exd5 Qxd5 4. Nc3 Qe6 5. fxe5 Qxe5+ 6. Be2 Bg4 7. d4 Bxe2 8. Ngxe2 Qe6 9. O-O *"]);
    }

    #[test]
    fn a_threat_named_with_the_next_number_is_not_a_move() {
        // "Threatened by 5.Nxe5" right after White's fourth move. The first
        // game has a position where 5.Nxe5 could be played too; the text
        // must not jump there, or the lines after it land in the wrong game.
        let c = content(&chapter(
            "1.e4 e5 2.Nf3 Nc6 3.d4 d5 4.exd5 Qxd5 5.Nc3 Bb4 and Black is fine.\n\nAfter 1.e4 e5 2.Nf3 Nc6 3.d4 d5 White can also play 4.Bb5. \
             Black sees that he is threatened by 5.Nxe5. The protecting move 4...Bd7 loses a pawn after 5.exd5 Nxd4 6.Bxd7+ Qxd7 7.Nxd4 exd4 8.Qxd4.",
        ));
        assert_eq!(unplaced(&c), Vec::<&str>::new());
        assert!(mentions(&c).iter().any(|(_, uci)| *uci == "f3e5"), "{:?}", mentions(&c));
        assert_eq!(
            games(&c),
            ["1. e4 e5 2. Nf3 Nc6 3. d4 d5 4. exd5 (4. Bb5 Bd7 5. exd5 Nxd4 6. Bxd7+ Qxd7 7. Nxd4 exd4 8. Qxd4) 4... Qxd5 5. Nc3 Bb4 *"]
        );
    }

    #[test]
    fn brackets_nest_and_the_text_returns_to_where_it_was() {
        let c = content(&chapter("**1.e4 c5 2.Nf3 d6 3.d4** (3.Bb5+ Bd7 (3...Nd7 4.d4) 4.Bxd7+ Qxd7; 3.c3 Nf6) **3...cxd4 4.Nxd4**"));
        assert_eq!(
            games(&c),
            vec!["1. e4 c5 2. Nf3 d6 3. d4 (3. Bb5+ Bd7 (3... Nd7 4. d4) 4. Bxd7+ Qxd7) (3. c3 Nf6) 3... cxd4 4. Nxd4 *"]
        );
        assert!(unplaced(&c).is_empty());
    }

    #[test]
    fn moves_that_are_only_talked_about_are_mentions() {
        let c = content(&chapter(
            "**1.e4 e5 2.Nf3 Nc6 3.Bb5 a6 4.Ba4**\n\n\
             Black wants ...b5 next. White could have played Bxc6 instead, giving up the bishop pair. \
             The e5 pawn is safe for now, and Nf6 is the usual move.",
        ));
        assert_eq!(games(&c), vec!["1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 *"], "mentions add nothing to the game");
        assert_eq!(mentions(&c), vec![("...b5", "b7b5"), ("Bxc6", "b5c6"), ("Nf6", "g8f6")]);
        assert!(unplaced(&c).is_empty());
    }

    #[test]
    fn a_list_of_moves_is_not_a_line() {
        let c = content(&chapter(
            "**1.e4 e5**\n\n\
             Now Nf3, Bc4 and Nc3 are all good; Black answers 2.Nf3 with Nc6, Nf6 or d6.",
        ));
        // ("d6" on its own after a word reads as a square, so it stays text.)
        assert_eq!(mentions(&c).iter().map(|m| m.0).collect::<Vec<_>>(), vec!["Nf3", "Bc4", "Nc3", "Nc6", "Nf6"]);
        assert!(unplaced(&c).is_empty());
    }

    #[test]
    fn numbers_in_brackets_and_named_pieces() {
        let c = content(&chapter(
            "(1) P-e4 P-e5 (2) Kt-f3 Kt-c6\n\n\
             White threatens Ktxe5. Because (3) B-c4, B-c5; (4) P-c3 would be answered by Kt-f6.\n\n\
             (3) B-b5 P-a6",
        ));
        assert_eq!(games(&c), vec!["1. e4 e5 2. Nf3 Nc6 3. Bb5 (3. Bc4 Bc5 4. c3) 3... a6 *"]);
        assert_eq!(mentions(&c).iter().map(|m| m.0).collect::<Vec<_>>(), vec!["Ktxe5", "Kt-f6"]);
    }

    #[test]
    fn a_new_heading_starts_a_new_game_and_a_restated_opening_does_not() {
        let c = content(&chapter(
            "# Game 1\n\n**1.e4 e5 2.Nf3** 1-0\n\n\
             # Game 2\n\n**1.e4 c5 2.Nf3**\n\n\
             After 1.e4 c5 2.c3 White avoids the main lines.",
        ));
        assert_eq!(games(&c), vec!["1. e4 e5 2. Nf3 *", "1. e4 c5 2. Nf3 (2. c3) *"]);
        assert_eq!(c.games[1].title.as_deref(), Some("Game 2"));
    }

    #[test]
    fn moves_after_a_diagram_start_from_it() {
        let c = content(&chapter(
            "# Exercises\n\n\
             [D 6k1/5ppp/8/8/8/8/5PPP/3R2K1 | White to move]\n\n\
             White wins with 1.Rd8#.\n\n\
             [D 6k1/5ppp/8/8/8/8/r4PPP/6K1]\n\n\
             Here it is Black who mates: 23...Ra1#.",
        ));
        assert_eq!(c.games.len(), 2);
        assert_eq!(c.games[0].tree.nodes[0].fen, "6k1/5ppp/8/8/8/8/5PPP/3R2K1 w - - 0 1");
        assert_eq!(c.games[0].tree.nodes[1].san.as_deref(), Some("Rd8#"));
        // The number says whose move it is and which move.
        assert_eq!(c.games[1].tree.nodes[0].fen, "6k1/5ppp/8/8/8/8/r4PPP/6K1 b - - 0 23");
        assert_eq!(c.games[1].tree.nodes[1].san.as_deref(), Some("Ra1#"));
        // Each diagram is tied to the start of its fragment.
        let diagrams: Vec<Option<NodeRef>> =
            c.blocks.iter().filter_map(|b| if let Block::Diagram { node, .. } = b { Some(*node) } else { None }).collect();
        assert_eq!(diagrams, vec![Some(NodeRef { game: 0, node: 0 }), Some(NodeRef { game: 1, node: 0 })]);
    }

    #[test]
    fn lines_keep_starting_from_the_diagram_even_paragraphs_later() {
        let c = content(&chapter(
            "[D 8/8/3k4/8/8/2K4Q/8/8]\n\n\
             How will White proceed?\n\n\
             A direct attack is not advisable.\n\n\
             The right way is to confine the king.\n\n\
             This indicates the following play:\n\n\
             (1) Q-f5, K-c6; (2) Q-e5, K-d7; (3) K-c4; K-c6. White must be careful.\n\n\
             If it were Black's move in the diagram, then (1) …, K-d5; (2) Q-f5+ wins too.",
        ));
        assert_eq!(c.games.len(), 2);
        assert_eq!(games(&c)[0], "1. Qf5 Kc6 2. Qe5 Kd7 3. Kc4 Kc6 *");
        assert_eq!(c.games[1].tree.nodes[0].fen, "8/8/3k4/8/8/2K4Q/8/8 b - - 0 1");
        assert_eq!(games(&c)[1], "1... Kd5 2. Qf5+ *");
        assert!(unplaced(&c).is_empty());
        // The diagram shows the first line that started from it.
        assert!(matches!(&c.blocks[0], Block::Diagram { node: Some(NodeRef { game: 0, node: 0 }), .. }));
    }

    #[test]
    fn a_solution_finds_its_exercise_by_the_label() {
        let c = content(&chapter(
            "# Exercises\n\n\
             Ex. 3-1\n\n\
             [D 6k1/5ppp/8/8/8/8/5PPP/3R2K1]\n\n\
             Ex. 3-2\n\n\
             [D 6k1/5ppp/8/8/8/8/r4PPP/6K1]\n\n\
             # Solutions\n\n\
             Ex. 3-1\n\n\
             A back-rank mate: 1.Rd8#.\n\n\
             Ex. 3-2\n\n\
             1...Ra1#\n\n\
             The same idea for Black.",
        ));
        assert_eq!(c.games.len(), 2);
        assert_eq!(c.games[0].tree.nodes[1].san.as_deref(), Some("Rd8#"));
        assert_eq!(c.games[1].tree.nodes[0].fen, "6k1/5ppp/8/8/8/8/r4PPP/6K1 b - - 0 1");
        assert_eq!(c.games[1].tree.nodes[1].san.as_deref(), Some("Ra1#"));
        assert!(unplaced(&c).is_empty());
        // Each exercise diagram opens its solution.
        let diagrams: Vec<Option<NodeRef>> =
            c.blocks.iter().filter_map(|b| if let Block::Diagram { node, .. } = b { Some(*node) } else { None }).collect();
        assert_eq!(diagrams, vec![Some(NodeRef { game: 0, node: 0 }), Some(NodeRef { game: 1, node: 0 })]);
    }

    #[test]
    fn labels_are_told_from_ordinary_short_lines() {
        assert_eq!(diagram_label("Ex. 3-10").as_deref(), Some("ex3-10"));
        assert_eq!(diagram_label("Exercise 3-10:").as_deref(), Some("ex3-10"));
        assert_eq!(diagram_label("Diagram 12").as_deref(), Some("diagram12"));
        assert_eq!(diagram_label("3-4").as_deref(), Some("3-4"));
        for not in ["17", "1.e4 e5", "Moscow 1964", "0-1", "1-0", "Chapter 3", "1964", "Black is better.", "12.5"] {
            assert_eq!(diagram_label(not), None, "{not}");
        }
    }

    #[test]
    fn a_diagram_of_the_game_is_tied_to_its_move() {
        let c = content(&chapter(
            "**1.e4 e5 2.Nf3**\n\n\
             [D rnbqkbnr/pppp1ppp/8/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R | After 2.Nf3]\n\n\
             **2...Nc6**",
        ));
        assert_eq!(games(&c), vec!["1. e4 e5 2. Nf3 Nc6 *"]);
        let node = c.blocks.iter().find_map(|b| if let Block::Diagram { node, .. } = b { *node } else { None }).unwrap();
        assert_eq!(c.games[0].tree.nodes[node.node as usize].san.as_deref(), Some("Nf3"));
        // A diagram printed before the text reaches its position waits for it.
        let c = content(&chapter(
            "**1.e4 e5**\n\n\
             [D rnbqkbnr/pppp1ppp/8/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R]\n\n\
             **2.Nf3 Nc6**",
        ));
        let node = c.blocks.iter().find_map(|b| if let Block::Diagram { node, .. } = b { *node } else { None }).unwrap();
        assert_eq!(c.games[0].tree.nodes[node.node as usize].san.as_deref(), Some("Nf3"));
        assert_eq!(c.games.len(), 1);
    }

    #[test]
    fn a_garbled_move_stays_text_and_the_next_number_recovers() {
        let c = content(&chapter(
            "**1.e4 e5 2.Nf3 Nc6**\n\n\
             **3.Bb5 Qxh7 4.Ba4**\n\n\
             **4...Nf6 5.O-O**",
        ));
        // 3...Qxh7 isn't legal: it and what follows in that run stay text.
        // With Black's third move unknown, the moves after it can't be
        // placed either; what was placed before is undisturbed.
        assert_eq!(unplaced(&c), vec!["Qxh7", "Ba4", "Nf6", "O-O"]);
        assert!(games(&c)[0].starts_with("1. e4 e5 2. Nf3 Nc6 3. Bb5"));
        assert_eq!(c.stats.moves, 9);
        assert_eq!(c.stats.placed, 5);
    }

    #[test]
    fn sloppy_notation_and_numbers_without_dots() {
        let c = content(&chapter("1 e4 e5 2 Nf3 Nc6 3 Bc4 Bc5 4 0-0 Nf6 5 d4 ed 6 e5 d5 7 ef e.p. dc"));
        assert_eq!(games(&c), vec!["1. e4 e5 2. Nf3 Nc6 3. Bc4 Bc5 4. O-O Nf6 5. d4 exd4 6. e5 d5 7. exf6 dxc4 *"]);
        let long = content(&chapter("1.e2-e4 e7-e5 2.Ng1-f3 Nb8-c6 3.Bf1-b5 a7-a6 4.Bb5xc6 d7xc6"));
        assert_eq!(games(&long), vec!["1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Bxc6 dxc6 *"]);
    }

    #[test]
    fn german_piece_letters_are_recognised() {
        let c = content(&chapter("1.e4 e5 2.Sf3 Sc6 3.Lb5 a6 4.La4 Sf6 5.0-0 Le7 6.Te1 b5 7.Lb3 d6 8.c3 0-0 9.h3 Sa5 10.Lc2 c5 11.d4 Dc7"));
        assert!(games(&c)[0].ends_with("10. Bc2 c5 11. d4 Qc7 *"), "{:?}", games(&c));
        assert!(unplaced(&c).is_empty());
    }

    #[test]
    fn every_sentence_keeps_its_text() {
        let markup = "**1.e4 e5** A good start. Then **2.Nf3**, attacking e5 (2.f4!? is the King's Gambit).";
        let c = content(&chapter(markup));
        let text: String = c
            .blocks
            .iter()
            .filter_map(|b| {
                if let Block::Para { sentences, .. } = b {
                    Some(sentences.iter().map(Sentence::text).collect::<String>())
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(text, markup.replace("**", ""));
    }

    /// The diagram blocks' positions (boards only), in order.
    fn diagram_boards(content: &ChapterContent) -> Vec<Option<&str>> {
        content
            .blocks
            .iter()
            .filter_map(|b| match b {
                Block::Diagram { fen, .. } => Some(fen.as_deref().map(|f| f.split(' ').next().unwrap_or(""))),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_bold_move_takes_the_game_to_its_line() {
        // The section names its lines in bold, then follows the last of them
        // in bold after the other two are dealt with in plain text.
        let c = content(&chapter(
            "# Early sidelines\n\n\
             **1.d4 Nf6 2.c4 g6 3.f3**\n\n\
             **a) 3...c6, 3...e5, 3...Nh5**\n\n\
             **1.d4 Nf6 2.c4 g6 3.f3**\n\n\
             **3...Nh5**\n\n\
             A) 3...c6 4.e4 d5 5.e5 Nfd7 is too slow.\n\n\
             B) 3...e5 4.dxe5 Nh5 5.Nh3 is good for White.\n\n\
             **4.e4**\n\n\
             The knight on h5 is misplaced.\n\n\
             **4...e5 5.Be3 d6 6.Ne2 Bg7 7.Nbc3 0-0 8.g4! Nf4 9.Nxf4 exf4**",
        ));
        assert_eq!(
            games(&c),
            vec!["1. d4 Nf6 2. c4 g6 3. f3 Nh5 (3... e5 4. dxe5 Nh5 5. Nh3) (3... c6 4. e4 d5 5. e5 Nfd7) 4. e4 e5 5. Be3 d6 6. Ne2 Bg7 \
                  7. Nbc3 O-O 8. g4 Nf4 9. Nxf4 exf4 *"
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")]
        );
        assert!(unplaced(&c).is_empty());
        // The text shows the bold moves as the game's, as the book does.
        assert!(main_moves(&c).starts_with("1.d4 Nf6 2.c4 g6 3.f3 3...c6 3...e5 3...Nh5 1.d4"), "{}", main_moves(&c));
        assert!(main_moves(&c).ends_with("3...Nh5 4.e4 4...e5 5.Be3 d6 6.Ne2 Bg7 7.Nbc3 0-0 8.g4! Nf4 9.Nxf4 exf4"), "{}", main_moves(&c));
    }

    #[test]
    fn a_caption_names_the_position_of_its_picture() {
        let c = content(&chapter(
            "**1.e4 e5 2.Nf3 Nc6 3.Bb5 a6**\n\n\
             [D]\n\n\
             Position after: 3...a6\n\n\
             The bishop retreats, as 4.Bxc6 dxc6 gives Black the bishop pair.\n\n\
             **4.Ba4 Nf6**\n\n\
             [D | Position after 4...Nf6]\n\n\
             **5.0-0**\n\n\
             [D]\n\n\
             A diagram without a caption.",
        ));
        assert_eq!(
            diagram_boards(&c),
            vec![
                Some("r1bqkbnr/1ppp1ppp/p1n5/1B2p3/4P3/5N2/PPPP1PPP/RNBQK2R"),
                Some("r1bqkb1r/1ppp1ppp/p1n2n2/4p3/B3P3/5N2/PPPP1PPP/RNBQK2R"),
                None
            ]
        );
    }

    #[test]
    fn a_caption_move_is_played_not_threatened() {
        // A bracket left open at a page break puts the text back where the
        // bracket began; the caption's move is still the line's.
        let c = content(&chapter(
            "**1.e4 e5 2.Nf3 Nc6 3.Bc4**\n\n\
             3...Bc5 [Black can also try 3...Nf6 4.Ng5 d5\n\n\
             [D]\n\n\
             Position after: 4...d5\n\n\
             5.exd5 Na5 with play for the pawn.] **4.c3 Nf6**",
        ));
        assert_eq!(diagram_boards(&c), vec![Some("r1bqkb1r/ppp2ppp/2n2n2/3pp1N1/2B1P3/8/PPPP1PPP/RNBQK2R")]);
        assert!(mentions(&c).is_empty(), "{:?}", mentions(&c));
    }

    #[test]
    fn a_line_goes_on_after_a_paragraph_break() {
        // "…5.O-O" ends one paragraph and "f6 6.d4" opens the next (a page
        // break in the middle of the line).
        let c = content(&chapter(
            "**1.e4 e5 2.Nf3 Nc6 3.Bb5 a6**\n\n\
             The Exchange Variation: 4.Bxc6 dxc6 5.O-O\n\n\
             f6 6.d4 Bg4 is solid.\n\n\
             **4.Ba4**\n\n\
             The main move. Here 4...b5 5.Bb3\n\n\
             Na5 6.d4 is also played.",
        ));
        assert_eq!(games(&c), vec!["1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 (4. Bxc6 dxc6 5. O-O f6 6. d4 Bg4) 4... b5 5. Bb3 Na5 6. d4 *"]);
        assert!(unplaced(&c).is_empty());
        // One move on its own is still something talked about.
        let c = content(&chapter(
            "**1.e4 e5 2.Nf3 Nc6 3.Bb5**

The Spanish. After 3...a6 4.Ba4

Nf6 is the main move.",
        ));
        assert_eq!(mentions(&c), vec![("Nf6", "g8f6")]);
    }

    #[test]
    fn a_diagram_restarts_a_line_only_at_its_own_move() {
        // "2.Kf6 Kb6" in the remark is about another position (the king on
        // a7); started again from the diagram at move 2 it would be legal,
        // and the real line after it would then have no place.
        let c = content(&chapter(
            "[D 8/8/2p5/k1p1K3/p1P5/P7/8/8]\n\n\
             **1.Kf5! Kb6**\n\n\
             If Black's king had been on a7, 1...Kb7 would draw: 2.Ke6 Ka6; or 2.Kf6 Kb6.\n\n\
             **2.Kf6!**\n\n\
             2...Kb7 3.Kf7 Kb6 4.Ke8",
        ));
        assert_eq!(games(&c), vec!["1. Kf5 Kb6 2. Kf6 (2. Ke6 Ka6) 2... Kb7 3. Kf7 Kb6 4. Ke8 *"]);
    }

    #[test]
    fn a_bracket_goes_on_over_a_page_break() {
        // The side line in brackets is broken by the end of a page; the
        // bracket closes on the next one, and the line goes on from 4...Nf6.
        let c = content(&chapter(
            "**1.e4 e5 2.Nf3 Nc6 3.Bb5**\n\n\
             A) 3...a6 4.Ba4 Nf6 [4...b5 5.Bb3 Na5\n\n\
             [D]\n\n\
             6.Bxf7+ Kxf7 7.Nxe5+ is a trap.] 5.0-0N Be7 is the main line.",
        ));
        assert_eq!(games(&c), vec!["1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 Nf6 (4... b5 5. Bb3 Na5 6. Bxf7+ Kxf7 7. Nxe5+) 5. O-O Be7 *"]);
        assert!(unplaced(&c).is_empty());
    }
}
