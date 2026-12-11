//! Reading a chapter aloud: its sentences become a coach script in which
//! every move named in the text is played on the board as it is spoken.
//! Side lines are played and the board goes back when the text returns to
//! the game. The script is made a stretch at a time, so reading can start
//! at any sentence and a long chapter never becomes one huge script.

use serde::{Deserialize, Serialize};
use specta::Type;

use super::{Block, ChapterContent, NodeRef, ReadPosition, Span};
use crate::coach::script::{CoachScript, CoachStep, CueKind, ReadCue};
use crate::game::tree::TreeNode;

/// Sentences in one stretch.
pub const CHUNK_SENTENCES: usize = 25;

/// A stretch of a chapter to read, and where the next one starts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReadChunk {
    pub script: CoachScript,
    /// Where to go on reading; `None` at the end of the chapter.
    pub next: Option<ReadPosition>,
    /// The book move the board is on when the stretch ends (pass it back
    /// when asking for the next stretch).
    pub board: Option<NodeRef>,
}

/// Take-backs shown one by one; further back than this the board jumps.
const MAX_ANIMATED_BACK: usize = 2;

struct BoardTracker<'a> {
    content: &'a ChapterContent,
    at: Option<NodeRef>,
}

impl<'a> BoardTracker<'a> {
    fn node(&self, r: NodeRef) -> Option<&'a TreeNode> {
        self.content.games.get(r.game as usize)?.tree.nodes.get(r.node as usize)
    }

    fn cue(&self, offset: u32, kind: CueKind, at: NodeRef, san: Option<String>) -> Option<ReadCue> {
        let node = self.node(at)?;
        Some(ReadCue { offset, kind, fen: node.fen.clone(), last_move: node.uci.clone(), san, node: Some(at) })
    }

    /// How many moves back from where the board is `ancestor` lies, if it is
    /// on the way back to the start of the same game.
    fn steps_back_to(&self, ancestor: NodeRef) -> Option<usize> {
        let mut at = self.at.filter(|a| a.game == ancestor.game)?;
        for steps in 0..=MAX_ANIMATED_BACK {
            if at.node == ancestor.node {
                return Some(steps);
            }
            at = NodeRef { game: at.game, node: self.node(at)?.parent? };
        }
        None
    }

    /// Show the position `target` directly.
    fn jump(&mut self, target: NodeRef, offset: u32, cues: &mut Vec<ReadCue>) {
        if self.at != Some(target) {
            cues.extend(self.cue(offset, CueKind::Jump, target, None));
            self.at = Some(target);
        }
    }

    /// Play the move `target`, first bringing the board to the position it
    /// is played in.
    fn play(&mut self, target: NodeRef, offset: u32, cues: &mut Vec<ReadCue>) {
        let Some(node) = self.node(target) else { return };
        if self.at == Some(target) {
            return;
        }
        let Some(parent) = node.parent.map(|p| NodeRef { game: target.game, node: p }) else {
            return self.jump(target, offset, cues);
        };
        match self.steps_back_to(parent) {
            Some(steps) => {
                // Take the side line back, one move at a time.
                for _ in 0..steps {
                    let Some(here) = self.at else { break };
                    let Some(prev) = self.node(here).and_then(|n| n.parent) else { break };
                    let prev = NodeRef { game: here.game, node: prev };
                    cues.extend(self.cue(offset, CueKind::Back, prev, None));
                    self.at = Some(prev);
                }
            }
            None => self.jump(parent, offset, cues),
        }
        cues.extend(self.cue(offset, CueKind::Move, target, node.san.clone()));
        self.at = Some(target);
    }
}

fn utf16_len(s: &str) -> u32 {
    s.encode_utf16().count() as u32
}

/// The script for up to [`CHUNK_SENTENCES`] sentences of `content` from
/// `from`. `board` is the book move the board shows now, if any.
pub fn read_script(content: &ChapterContent, chapter_id: i32, title: &str, from: ReadPosition, board: Option<NodeRef>) -> ReadChunk {
    // Nothing on the board yet: start from the first game's first position.
    let at = board
        .filter(|b| content.games.get(b.game as usize).is_some_and(|g| (b.node as usize) < g.tree.nodes.len()))
        .or_else(|| (!content.games.is_empty()).then_some(NodeRef { game: 0, node: 0 }));
    let mut tracker = BoardTracker { content, at };
    let (start_fen, start_last_move) = match tracker.at.and_then(|at| tracker.node(at)) {
        Some(node) => (node.fen.clone(), node.uci.clone()),
        None => (String::new(), None),
    };
    let mut steps: Vec<CoachStep> = Vec::new();
    let mut spoken = 0;
    let mut next: Option<ReadPosition> = None;
    'blocks: for (b, block) in content.blocks.iter().enumerate().skip(from.block as usize) {
        let block_index = b as u32;
        let first_sentence = if block_index == from.block { from.sentence } else { 0 };
        match block {
            Block::Heading { text, .. } => {
                if first_sentence > 0 {
                    continue;
                }
                if spoken >= CHUNK_SENTENCES {
                    next = Some(ReadPosition { block: block_index, sentence: 0 });
                    break 'blocks;
                }
                steps.push(CoachStep::Read { id: format!("b{b}"), text: text.clone(), block: block_index, sentence: 0, cues: vec![] });
                steps.push(CoachStep::Pause { ms: 350 });
                spoken += 1;
            }
            Block::Diagram { node, fen, .. } => {
                if first_sentence > 0 {
                    continue;
                }
                // A diagram isn't spoken: the board shows it for a moment.
                let mut cues = Vec::new();
                match (node, fen) {
                    (Some(node), _) => tracker.jump(*node, 0, &mut cues),
                    (None, Some(fen)) => {
                        cues.push(ReadCue { offset: 0, kind: CueKind::Jump, fen: fen.clone(), last_move: None, san: None, node: None });
                        tracker.at = None;
                    }
                    (None, None) => {}
                }
                steps.push(CoachStep::Read { id: format!("b{b}"), text: String::new(), block: block_index, sentence: 0, cues });
                steps.push(CoachStep::Pause { ms: 500 });
            }
            Block::Para { sentences, .. } => {
                for (s, sentence) in sentences.iter().enumerate().skip(first_sentence as usize) {
                    if spoken >= CHUNK_SENTENCES {
                        next = Some(ReadPosition { block: block_index, sentence: s as u32 });
                        break 'blocks;
                    }
                    let mut text = String::new();
                    let mut cues = Vec::new();
                    for span in &sentence.spans {
                        if let Span::Move { node, .. } = span {
                            tracker.play(*node, utf16_len(&text), &mut cues);
                        }
                        text.push_str(span.as_str());
                    }
                    steps.push(CoachStep::Read { id: format!("b{b}s{s}"), text, block: block_index, sentence: s as u32, cues });
                    spoken += 1;
                }
                // A breath between paragraphs.
                steps.push(CoachStep::Pause { ms: 250 });
            }
        }
    }
    let script = CoachScript {
        id: format!("read-{chapter_id}-{}-{}", from.block, from.sentence),
        coach_id: String::new(),
        title: title.to_string(),
        start_fen: start_fen.clone(),
        start_last_move: start_last_move.clone(),
        return_fen: start_fen,
        return_last_move: start_last_move,
        steps,
        ai_narrated: false,
        notice: None,
    };
    ReadChunk { script, next, board: tracker.at }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::books::pgn_book::content_from_pgn;

    const GAME: &str = "1. e4 e5 2. Nf3 { Develops. Attacks e5. } 2... Nc6 (2... d6 3. d4 exd4 4. Nxd4) 3. Bb5 a6 *";

    fn reads(chunk: &ReadChunk) -> Vec<(&str, &[ReadCue])> {
        chunk
            .script
            .steps
            .iter()
            .filter_map(|s| match s {
                CoachStep::Read { text, cues, .. } => Some((text.as_str(), cues.as_slice())),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn every_move_is_cued_where_its_text_starts() {
        let content = content_from_pgn(GAME);
        let chunk = read_script(&content, 7, "Test", ReadPosition::default(), None);
        let reads = reads(&chunk);
        let (text, cues) = reads[0];
        assert_eq!(text, "1.e4 e5 2.Nf3");
        assert_eq!(cues.iter().map(|c| c.offset).collect::<Vec<_>>(), vec![0, 5, 8]);
        assert!(cues.iter().all(|c| c.kind == CueKind::Move));
        assert_eq!(cues[2].san.as_deref(), Some("Nf3"));
        assert!(cues[2].fen.starts_with("rnbqkbnr/pppp1ppp/8/4p3/4P3/5N2/"));
        // The comment is read as it is, with nothing happening on the board.
        assert_eq!(reads[1], ("Develops. ", &[][..]));
        assert_eq!(reads[2], ("Attacks e5.", &[][..]));
        assert_eq!(chunk.script.start_fen, crate::game::position::START_FEN);
        assert_eq!(chunk.next, None);
    }

    #[test]
    fn a_side_line_is_played_and_the_board_returns_to_the_game() {
        let content = content_from_pgn(GAME);
        let chunk = read_script(&content, 7, "Test", ReadPosition::default(), None);
        let reads = reads(&chunk);
        let side = reads.iter().find(|(t, _)| t.starts_with("(2...d6")).unwrap();
        // 2...d6 is an alternative to 2...Nc6, which was just played: one
        // move back, then the side line.
        let kinds: Vec<CueKind> = side.1.iter().map(|c| c.kind).collect();
        assert_eq!(kinds, vec![CueKind::Back, CueKind::Move, CueKind::Move, CueKind::Move, CueKind::Move]);
        assert_eq!(side.1[0].offset, side.1[1].offset, "the take-back happens with the first move");
        // Back in the game, four moves deep in the side line: a jump to the
        // position before 3.Bb5, then the move.
        let main = reads.iter().find(|(t, _)| t.starts_with("3.Bb5")).unwrap();
        assert_eq!(main.1.iter().map(|c| c.kind).collect::<Vec<_>>(), vec![CueKind::Jump, CueKind::Move, CueKind::Move]);
        assert!(main.1[0].fen.starts_with("r1bqkbnr/pppp1ppp/2n5/4p3/4P3/5N2/"), "{}", main.1[0].fen);
    }

    #[test]
    fn reading_can_start_anywhere_and_comes_in_stretches() {
        let content = content_from_pgn(GAME);
        // From the comment's second sentence, with the board already on 2.Nf3.
        let nf3 = content.games[0].tree.mainline()[2];
        let from = ReadPosition { block: 1, sentence: 1 };
        let chunk = read_script(&content, 7, "Test", from, Some(NodeRef { game: 0, node: nf3 }));
        assert_eq!(reads(&chunk)[0].0, "Attacks e5.");
        assert!(chunk.script.start_fen.contains("5N2"), "starts from the board's position");
        // 2...Nc6 follows directly from the board's position: just a move.
        assert_eq!(reads(&chunk)[1].1.iter().map(|c| c.kind).collect::<Vec<_>>(), vec![CueKind::Move]);

        // A long chapter is read a stretch at a time.
        let long = format!("1. e4 {{ {} }} e5 *", "This is a sentence. ".repeat(CHUNK_SENTENCES + 5));
        let content = content_from_pgn(&long);
        let first = read_script(&content, 7, "Test", ReadPosition::default(), None);
        let next = first.next.expect("more to read");
        assert_eq!(reads(&first).len(), CHUNK_SENTENCES);
        let second = read_script(&content, 7, "Test", next, first.board);
        assert_eq!(second.next, None);
        assert_eq!(reads(&second).last().unwrap().0, "1...e5");
        assert_eq!(reads(&second).last().unwrap().1[0].kind, CueKind::Move, "the board was left on 1.e4");
    }
}
