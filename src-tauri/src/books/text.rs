//! Splitting book text into sentences, the unit that is read aloud and
//! highlighted.

use super::{Block, ChapterContent, RawBlock, Sentence, Span};

/// A sentence read aloud shouldn't run much longer than this: the system
/// voice gives up on very long lines and the cloud voice cuts them.
const MAX_SENTENCE_CHARS: usize = 320;
/// Moves in one spoken line, before a new one starts.
const MAX_SENTENCE_MOVES: usize = 8;

const ABBREVIATIONS: &[&str] =
    &["e.g.", "i.e.", "vs.", "cf.", "etc.", "ch.", "no.", "mr.", "dr.", "st.", "p.", "pp.", "ed.", "vol.", "e.p."];

/// Byte positions in `text` just after the end of each sentence (after the
/// closing punctuation and the spaces that follow).
fn sentence_ends(text: &str) -> Vec<usize> {
    let bytes = text.as_bytes();
    let mut ends = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c == b'.' || c == b'!' || c == b'?' {
            // Run of closing punctuation and quotes/brackets.
            let mut j = i + 1;
            while j < bytes.len() && matches!(bytes[j], b'.' | b'!' | b'?' | b'"' | b'\'' | b')' | b']') {
                j += 1;
            }
            let spaces = bytes[j..].iter().take_while(|b| b.is_ascii_whitespace()).count();
            let after = text[j + spaces..].chars().next();
            let starts_new =
                matches!(after, Some(ch) if ch.is_uppercase() || ch.is_ascii_digit() || matches!(ch, '"' | '\'' | '(' | '[' | '“' | '‘'));
            if spaces > 0 && starts_new && !is_abbreviation(text, i) && !is_move_number(text, i) && !is_annotation(text, i, j + spaces) {
                ends.push(j + spaces);
            }
            i = j;
        } else {
            i += 1;
        }
    }
    ends
}

/// "12. Nf3" and "12... Nf6": the dot belongs to a move number.
fn is_move_number(text: &str, dot: usize) -> bool {
    if text.as_bytes()[dot] != b'.' {
        return false;
    }
    let before = &text[..dot];
    let digits = before.chars().rev().take_while(char::is_ascii_digit).count();
    if digits == 0 || digits > 3 {
        return false;
    }
    let head = &before[..before.len() - digits];
    head.chars().next_back().is_none_or(|c| !c.is_alphanumeric())
}

fn is_abbreviation(text: &str, dot: usize) -> bool {
    if text.as_bytes()[dot] != b'.' {
        return false;
    }
    let upto = text[..=dot].to_lowercase();
    if ABBREVIATIONS
        .iter()
        .any(|a| upto.ends_with(a) && upto[..upto.len() - a.len()].chars().next_back().is_none_or(|c| !c.is_alphanumeric()))
    {
        return true;
    }
    // A single capital and a dot: an initial ("J. R. Capablanca").
    let before = &text[..dot];
    let mut rev = before.chars().rev();
    matches!((rev.next(), rev.next()), (Some(c), prev) if c.is_uppercase() && prev.is_none_or(|p| !p.is_alphanumeric()))
}

/// "Nf3! Black..." ends a sentence, but "Nf3! Nc6" is a move with a mark,
/// followed by another move: no sentence ends there. So does "Qh5? g6".
fn is_annotation(text: &str, mark: usize, next: usize) -> bool {
    if text.as_bytes()[mark] == b'.' {
        return false;
    }
    let before = &text[..mark];
    let after_square = {
        let b = before.as_bytes();
        b.len() >= 2 && (b'1'..=b'8').contains(&b[b.len() - 1]) && (b'a'..=b'h').contains(&b[b.len() - 2])
    } || before.ends_with("O-O")
        || before.ends_with("0-0")
        || before.ends_with('+')
        || before.ends_with('#');
    if !after_square {
        return false;
    }
    // What follows looks like a move or a move number rather than a word.
    let word: String = text[next..].chars().take_while(|c| !c.is_whitespace()).collect();
    let w = word.trim_end_matches(['.', ',', ';', ')', '!', '?', '+', '#']);
    w.chars().next().is_some_and(|c| c.is_ascii_digit())
        || w.starts_with("O-O")
        || w.starts_with("0-0")
        || (w.len() >= 2
            && w.len() <= 7
            && w.chars().any(|c| c.is_ascii_digit())
            && w.chars().all(|c| c.is_ascii_alphanumeric() || c == 'x' || c == '='))
}

/// A place to break an over-long sentence: after a comma, semicolon or
/// colon followed by a space, nearest to `around`.
fn clause_break(text: &str, around: usize) -> Option<usize> {
    let mut best: Option<usize> = None;
    for (i, c) in text.char_indices() {
        if matches!(c, ',' | ';' | ':') && text[i + c.len_utf8()..].starts_with(' ') {
            let at = i + c.len_utf8() + 1;
            if at < 40 || text.len() - at < 40 {
                continue;
            }
            if best.is_none_or(|b| at.abs_diff(around) < b.abs_diff(around)) {
                best = Some(at);
            }
        }
    }
    best
}

/// Split plain text into sentences, each short enough to read aloud.
pub fn split_sentences(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut start = 0;
    for end in sentence_ends(text).into_iter().chain([text.len()]) {
        if end > start {
            split_long(&text[start..end], &mut out);
            start = end;
        }
    }
    out
}

fn split_long(sentence: &str, out: &mut Vec<String>) {
    if sentence.len() <= MAX_SENTENCE_CHARS {
        out.push(sentence.to_string());
        return;
    }
    match clause_break(sentence, sentence.len() / 2) {
        Some(at) if sentence.is_char_boundary(at) => {
            split_long(&sentence[..at], out);
            split_long(&sentence[at..], out);
        }
        _ => out.push(sentence.to_string()),
    }
}

/// Group a paragraph's spans into sentences. Text spans are cut where
/// sentences end; a long run of moves is cut every few moves.
pub fn sentences(spans: Vec<Span>) -> Vec<Sentence> {
    let mut out: Vec<Sentence> = Vec::new();
    let mut current: Vec<Span> = Vec::new();
    let mut moves = 0;
    let flush = |current: &mut Vec<Span>, out: &mut Vec<Sentence>, moves: &mut usize| {
        if current.iter().any(|s| !s.as_str().trim().is_empty()) {
            out.push(Sentence { spans: std::mem::take(current) });
        } else if let Some(last) = out.last_mut() {
            // Only spaces left over: keep them with the previous sentence.
            last.spans.append(current);
        } else {
            current.clear();
        }
        *moves = 0;
    };
    // Neighbouring pieces of text are one text: a sentence may end in one
    // and the space after it sit in the next.
    let mut merged: Vec<Span> = Vec::with_capacity(spans.len());
    for span in spans {
        match (merged.last_mut(), span) {
            (Some(Span::Text { text: last }), Span::Text { text }) => last.push_str(&text),
            (_, span) => merged.push(span),
        }
    }
    for span in merged {
        match span {
            Span::Text { text } => {
                let pieces = split_sentences(&text);
                let n = pieces.len();
                for (i, piece) in pieces.into_iter().enumerate() {
                    let ends_sentence = i + 1 < n || ends_with_sentence_end(&piece);
                    // Between moves: a good place to end a long run of them.
                    let between_moves = piece.trim().is_empty() && moves >= MAX_SENTENCE_MOVES;
                    current.push(Span::Text { text: piece });
                    if ends_sentence || between_moves {
                        flush(&mut current, &mut out, &mut moves);
                    }
                }
            }
            other => {
                if matches!(other, Span::Move { .. }) {
                    moves += 1;
                }
                current.push(other);
            }
        }
    }
    flush(&mut current, &mut out, &mut moves);
    out
}

fn ends_with_sentence_end(piece: &str) -> bool {
    let trimmed = piece.trim_end();
    trimmed.len() < piece.len() && sentence_ends(&format!("{piece}A")).last() == Some(&piece.len())
}

/// Text with no moves placed: every paragraph becomes sentences of plain
/// text. This is what a chapter looks like before the move placer has run,
/// and what is left when it finds nothing.
pub fn plain_content(blocks: &[RawBlock]) -> ChapterContent {
    let blocks = blocks
        .iter()
        .map(|b| match b {
            RawBlock::Heading { level, text, page } => Block::Heading { level: *level, text: text.clone(), page: *page },
            RawBlock::Para { runs, page } => {
                let text: String = runs.iter().map(|r| r.text.as_str()).collect();
                Block::Para { sentences: sentences(vec![Span::text(text)]), page: *page }
            }
            RawBlock::Figure { image, board, caption, page } => {
                Block::Diagram { fen: board.clone(), node: None, image: image.clone(), caption: caption.clone(), page: *page }
            }
        })
        .collect();
    ChapterContent::new(blocks, vec![])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::books::NodeRef;

    #[test]
    fn splits_prose_but_not_move_numbers_or_abbreviations() {
        let s =
            split_sentences("White plays 12. Nf3 and stands well. Black, e.g. after 12... Nf6, is fine. What now? J. R. Capablanca knew.");
        assert_eq!(
            s,
            vec!["White plays 12. Nf3 and stands well. ", "Black, e.g. after 12... Nf6, is fine. ", "What now? ", "J. R. Capablanca knew."]
        );
    }

    #[test]
    fn a_mark_after_a_move_does_not_end_the_sentence() {
        assert_eq!(split_sentences("14.Bxh7+! Kxh7 15.Ng5+ wins.").len(), 1);
        assert_eq!(split_sentences("He played 14.Bxh7+! The king must take.").len(), 2);
        assert_eq!(split_sentences("Not 9...Qh5? 10.g4 and the queen is lost.").len(), 1);
    }

    #[test]
    fn long_sentences_are_cut_at_clauses() {
        let long = format!("{}, and then {}.", "word ".repeat(50).trim_end(), "more ".repeat(40).trim_end());
        let parts = split_sentences(&long);
        assert!(parts.len() >= 2);
        assert!(parts.iter().all(|p| p.len() <= MAX_SENTENCE_CHARS + 60), "{:?}", parts.iter().map(String::len).collect::<Vec<_>>());
        assert_eq!(parts.concat(), long);
    }

    #[test]
    fn spans_keep_their_text_and_long_move_runs_are_cut() {
        let mv = |n: u32| Span::Move { text: format!("m{n}"), node: NodeRef { game: 0, node: n }, main: true };
        let mut spans = vec![Span::text("The game went ")];
        for n in 1..=12 {
            spans.push(mv(n));
            spans.push(Span::text(" "));
        }
        spans.push(Span::text("and White won. A fine game."));
        let all: String = spans.iter().map(Span::as_str).collect();
        let out = sentences(spans);
        assert_eq!(out.iter().map(Sentence::text).collect::<String>(), all, "no text is lost");
        assert!(out.len() >= 3, "{out:?}");
        let most_moves = out.iter().map(|s| s.spans.iter().filter(|s| matches!(s, Span::Move { .. })).count()).max().unwrap();
        assert!(most_moves <= MAX_SENTENCE_MOVES);
        assert_eq!(out.last().unwrap().text(), "A fine game.");
    }
}
