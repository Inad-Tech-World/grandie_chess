//! PGN files as books. Publishers' PGN editions, Lichess study exports and
//! annotated game collections are already structured: every game becomes a
//! chapter, laid out the way a book prints it — the game's moves, the
//! comments as paragraphs between them, and side lines in brackets.

use super::text::sentences;
use super::{Block, BookGame, ChapterContent, NodeRef, Span};
use crate::game::pgn::{parse_pgn, write_pgn};
use crate::game::position::START_FEN;
use crate::game::tree::{GameTree, TreeNode};

/// The usual mark for a numeric annotation glyph.
pub fn nag_symbol(nag: u8) -> Option<&'static str> {
    Some(match nag {
        1 => "!",
        2 => "?",
        3 => "!!",
        4 => "??",
        5 => "!?",
        6 => "?!",
        7 => "□",
        10 => "=",
        13 => "∞",
        14 => "⩲",
        15 => "⩱",
        16 => "±",
        17 => "∓",
        18 => "+-",
        19 => "-+",
        146 => "N",
        _ => return None,
    })
}

fn known(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|v| !v.is_empty() && *v != "?" && *v != "*")
}

/// The study a Lichess export came from ("Study name: Chapter name" in the
/// Event tag), split into its two parts.
fn lichess_study(tree: &GameTree) -> Option<(&str, &str)> {
    let from_study = tree.header("Site").is_some_and(|s| s.contains("lichess.org/study"));
    let event = known(tree.header("Event"))?;
    let (study, chapter) = event.split_once(": ")?;
    (from_study || tree.header("ChapterName").is_some() || tree.header("StudyName").is_some()).then_some((study.trim(), chapter.trim()))
}

/// What to call the chapter made from this game.
pub fn chapter_title(tree: &GameTree, number: usize) -> String {
    if let Some(name) = known(tree.header("ChapterName")) {
        return name.to_string();
    }
    if let Some((_, chapter)) = lichess_study(tree) {
        return chapter.to_string();
    }
    let (white, black) = (known(tree.header("White")), known(tree.header("Black")));
    let year = known(tree.header("Date")).and_then(|d| d.get(..4)).filter(|y| y.chars().all(|c| c.is_ascii_digit()));
    match (white, black) {
        (Some(w), Some(b)) => {
            let event = known(tree.header("Event"));
            let place = match (event, year) {
                (Some(e), Some(y)) if !e.contains(y) => format!(", {e} {y}"),
                (Some(e), _) => format!(", {e}"),
                (None, Some(y)) => format!(", {y}"),
                (None, None) => String::new(),
            };
            format!("{w} – {b}{place}")
        }
        _ => known(tree.header("Event")).map(str::to_string).unwrap_or_else(|| format!("Game {number}")),
    }
}

/// A title for the whole book, if the games agree on one.
pub fn book_title(games: &[GameTree]) -> Option<String> {
    let first = games.first()?;
    if let Some(name) = known(first.header("StudyName")) {
        return Some(name.to_string());
    }
    if let Some((study, _)) = lichess_study(first) {
        if games.iter().all(|g| lichess_study(g).is_some_and(|(s, _)| s == study)) {
            return Some(study.to_string());
        }
    }
    let event = known(first.header("Event"))?;
    (games.len() > 1 && games.iter().all(|g| known(g.header("Event")) == Some(event))).then(|| event.to_string())
}

pub fn book_author(games: &[GameTree]) -> Option<String> {
    let first = known(games.first()?.header("Annotator"))?;
    // Lichess writes the annotator as a profile link.
    let name = first.rsplit('/').next().unwrap_or(first).trim_start_matches('@');
    games.iter().all(|g| known(g.header("Annotator")) == Some(first)).then(|| name.to_string())
}

/// The raw chapters of a PGN file: one per game, each kept as its own PGN.
pub fn chapters(text: &str) -> (Vec<(String, String)>, Vec<GameTree>, Vec<String>) {
    let parsed = parse_pgn(text);
    let chapters = parsed.games.iter().enumerate().map(|(i, g)| (chapter_title(g, i + 1), write_pgn(g))).collect();
    (chapters, parsed.games, parsed.errors)
}

/// "12." before a White move, "12..." before a Black one, from the position
/// the move is played in.
fn move_number(fen_before: &str, always: bool) -> String {
    let mut fields = fen_before.split(' ');
    let black = fields.nth(1) == Some("b");
    let number = fields.nth(3).and_then(|n| n.parse::<u32>().ok()).unwrap_or(1);
    match (black, always) {
        (false, _) => format!("{number}."),
        (true, true) => format!("{number}..."),
        (true, false) => String::new(),
    }
}

fn move_text(tree: &GameTree, node: &TreeNode, numbered: bool) -> String {
    let before = node.parent.map(|p| tree.nodes[p as usize].fen.as_str()).unwrap_or(START_FEN);
    let marks: String = node.nags.iter().filter_map(|n| nag_symbol(*n)).filter(|m| m.starts_with(['!', '?'])).collect();
    format!("{}{}{}", move_number(before, numbered), node.san.as_deref().unwrap_or("?"), marks)
}

/// Evaluation marks ("±", "+-") are printed after the move, with a space.
fn evaluation_marks(node: &TreeNode) -> String {
    node.nags.iter().filter_map(|n| nag_symbol(*n)).filter(|m| !m.starts_with(['!', '?'])).map(|m| format!(" {m}")).collect()
}

struct Layout<'a> {
    tree: &'a GameTree,
    game: u32,
    blocks: Vec<Block>,
}

impl Layout<'_> {
    fn para(&mut self, spans: Vec<Span>) {
        if spans.iter().any(|s| !s.as_str().trim().is_empty()) {
            self.blocks.push(Block::Para { sentences: sentences(spans), page: None });
        }
    }

    fn move_span(&self, node: &TreeNode, numbered: bool, main: bool) -> Span {
        Span::Move { text: move_text(self.tree, node, numbered), node: NodeRef { game: self.game, node: node.id }, main }
    }

    /// A side line in brackets, with its comments and its own side lines
    /// inside: "(12...Nf6 13.e5 Nd5 is also possible (13...Ne4? 14.Qd4))".
    fn variation(&self, first: u32, spans: &mut Vec<Span>) {
        spans.push(Span::text("("));
        let mut id = first;
        let mut numbered = true;
        loop {
            let node = &self.tree.nodes[id as usize];
            spans.push(self.move_span(node, numbered, false));
            numbered = false;
            let marks = evaluation_marks(node);
            if !marks.is_empty() {
                spans.push(Span::text(marks));
            }
            if let Some(comment) = node.comment.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
                spans.push(Span::text(format!(" {comment}")));
                numbered = true;
            }
            // Alternatives to this move come right after it.
            if let Some(parent) = node.parent {
                let siblings = &self.tree.nodes[parent as usize].children;
                if siblings.first() == Some(&id) {
                    for alt in &siblings[1..] {
                        spans.push(Span::text(" "));
                        self.variation(*alt, spans);
                        numbered = true;
                    }
                }
            }
            match node.children.first() {
                Some(next) => {
                    spans.push(Span::text(" "));
                    id = *next;
                }
                None => break,
            }
        }
        spans.push(Span::text(")"));
    }

    fn game(&mut self) {
        let tree = self.tree;
        let root = tree.root();
        if root.fen != START_FEN {
            self.blocks.push(Block::Diagram {
                fen: Some(root.fen.clone()),
                node: Some(NodeRef { game: self.game, node: 0 }),
                image: None,
                caption: None,
                page: None,
            });
        }
        if let Some(intro) = root.comment.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
            for para in intro.split("\n\n") {
                self.para(vec![Span::text(para.trim())]);
            }
        }
        // The main line, a paragraph of moves at a time; a comment or a side
        // line ends the paragraph and gets its own.
        let mut run: Vec<Span> = Vec::new();
        let mut numbered = true;
        let mut id = root.children.first().copied();
        while let Some(current) = id {
            let node = &tree.nodes[current as usize];
            if !run.is_empty() {
                run.push(Span::text(" "));
            }
            run.push(self.move_span(node, numbered, true));
            numbered = false;
            let marks = evaluation_marks(node);
            if !marks.is_empty() {
                run.push(Span::text(marks));
            }
            let comment = node.comment.as_deref().map(str::trim).filter(|c| !c.is_empty());
            let alternatives: Vec<u32> = node.parent.map(|p| tree.nodes[p as usize].children[1..].to_vec()).unwrap_or_default();
            if comment.is_some() || !alternatives.is_empty() {
                self.para(std::mem::take(&mut run));
                numbered = true;
                if let Some(comment) = comment {
                    for para in comment.split("\n\n") {
                        self.para(vec![Span::text(para.trim())]);
                    }
                }
                for alt in alternatives {
                    let mut spans = Vec::new();
                    self.variation(alt, &mut spans);
                    self.para(spans);
                }
            }
            id = node.children.first().copied();
        }
        if let Some(result) = known(tree.header("Result")) {
            if !run.is_empty() {
                run.push(Span::text(" "));
            }
            run.push(Span::text(result));
        }
        self.para(run);
    }
}

/// Lay one game out as a chapter.
pub fn content(tree: GameTree) -> ChapterContent {
    let mut layout = Layout { tree: &tree, game: 0, blocks: Vec::new() };
    layout.game();
    let blocks = layout.blocks;
    let title = known(tree.header("White")).zip(known(tree.header("Black"))).map(|(w, b)| format!("{w} – {b}"));
    ChapterContent::new(blocks, vec![BookGame { title, tree }])
}

/// A chapter from the PGN text of its game (the stored raw form).
pub fn content_from_pgn(pgn: &str) -> ChapterContent {
    match parse_pgn(pgn).games.into_iter().next() {
        Some(tree) => content(tree),
        None => ChapterContent::new(vec![], vec![]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::books::Sentence;

    const STUDY: &str = r#"[Event "My openings: The Italian Game"]
[Site "https://lichess.org/study/abc/def"]
[Result "*"]
[Annotator "https://lichess.org/@/someone"]

{ A quiet opening. It aims at f7. }
1. e4 e5 2. Nf3 Nc6 3. Bc4 { The Italian. } 3... Bc5 (3... Nf6 { The Two Knights. } 4. Ng5 d5 (4... Bc5 $5) 5. exd5) 4. c3 $1 Nf6 $14 *

[Event "My openings: Endgame"]
[Site "https://lichess.org/study/abc/ghi"]
[FEN "8/8/8/4k3/8/4K3/4P3/8 w - - 0 1"]
[SetUp "1"]
[Result "1-0"]
[Annotator "https://lichess.org/@/someone"]

1. Kd3 Kd5 2. e4+ 1-0
"#;

    fn text_of(content: &ChapterContent) -> Vec<String> {
        content
            .blocks
            .iter()
            .map(|b| match b {
                Block::Heading { text, .. } => format!("# {text}"),
                Block::Para { sentences, .. } => sentences.iter().map(Sentence::text).collect::<Vec<_>>().join("|"),
                Block::Diagram { fen, .. } => format!("[diagram {}]", fen.as_deref().unwrap_or("?")),
            })
            .collect()
    }

    #[test]
    fn a_study_becomes_titled_chapters() {
        let (chapters, games, errors) = chapters(STUDY);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(chapters.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), vec!["The Italian Game", "Endgame"]);
        assert_eq!(book_title(&games).as_deref(), Some("My openings"));
        assert_eq!(book_author(&games).as_deref(), Some("someone"));
    }

    #[test]
    fn a_game_is_laid_out_like_a_book() {
        let (chapters, _, _) = chapters(STUDY);
        let content = content_from_pgn(&chapters[0].1);
        assert_eq!(
            text_of(&content),
            vec![
                "A quiet opening. |It aims at f7.",
                "1.e4 e5 2.Nf3 Nc6 3.Bc4",
                "The Italian.",
                "3...Bc5",
                "(3...Nf6 The Two Knights. |4.Ng5 d5 (4...Bc5!?) 5.exd5)",
                "4.c3! Nf6 ⩲",
            ]
        );
        // Every move points at its node, and side lines aren't the main line.
        let spans: Vec<&Span> = content
            .blocks
            .iter()
            .flat_map(|b| match b {
                Block::Para { sentences, .. } => sentences.iter().flat_map(|s| &s.spans).collect::<Vec<_>>(),
                _ => vec![],
            })
            .collect();
        let tree = &content.games[0].tree;
        for span in &spans {
            if let Span::Move { text, node, main } = span {
                let n = &tree.nodes[node.node as usize];
                assert!(text.contains(n.san.as_deref().unwrap()), "{text}");
                assert_eq!(*main, tree.mainline().contains(&n.id), "{text}");
            }
        }
        assert_eq!(content.stats.moves, 13);
        assert_eq!(content.stats.placed, 13);
    }

    #[test]
    fn a_position_starts_with_its_diagram_and_numbers_follow_the_fen() {
        let (chapters, _, _) = chapters(STUDY);
        let content = content_from_pgn(&chapters[1].1);
        assert_eq!(text_of(&content), vec!["[diagram 8/8/8/4k3/8/4K3/4P3/8 w - - 0 1]", "1.Kd3 Kd5 2.e4+ 1-0"]);
        assert_eq!(content.stats.diagrams_known, 1);
    }

    #[test]
    fn games_are_titled_by_their_players() {
        let (chapters, games, _) =
            chapters("[Event \"Reykjavik\"]\n[White \"Fischer\"]\n[Black \"Spassky\"]\n[Date \"1972.07.23\"]\n\n1. c4 e6 1-0\n\n[White \"?\"]\n\n1. e4 *\n");
        assert_eq!(chapters[0].0, "Fischer – Spassky, Reykjavik 1972");
        assert_eq!(chapters[1].0, "Game 2");
        assert_eq!(book_title(&games), None);
    }
}
