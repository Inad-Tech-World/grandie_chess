//! Cutting a paragraph into prose and moves. The tokens cover the text end
//! to end, so the paragraph can be put back together with its moves marked.

use super::notation::{parse_move, split_suffix, MovePattern, PieceMap};

#[derive(Debug, Clone, PartialEq)]
pub enum TokKind {
    /// Prose, spaces, punctuation.
    Text,
    /// A move number: "12." before a White move, "12..." before a Black one.
    Number {
        number: u32,
        black: bool,
    },
    /// A move. `black` when written with dots in front ("...Nf6").
    Move {
        pattern: MovePattern,
        black: bool,
    },
    Open,
    Close,
    Semicolon,
    /// "1-0", "0-1", "½-½": a game ends here.
    Result,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Tok {
    pub kind: TokKind,
    pub start: usize,
    pub end: usize,
}

const RESULTS: &[&str] = &["1-0", "0-1", "1/2-1/2", "½-½", "1–0", "0–1", "½–½"];

/// Marks that can stand between two moves of a line without breaking it:
/// "!", "+-", "±", "=".
pub fn is_transparent(text: &str) -> bool {
    text.chars().all(|c| c.is_whitespace() || "!?+-–−=±∓⩲⩱∞µμ©○⊙‚„↑→⇆⇄/,".contains(c))
}

fn is_word_end(c: char) -> bool {
    c.is_whitespace() || matches!(c, '(' | ')' | '[' | ']' | ';')
}

/// The word starting at `at`, up to a space, bracket or semicolon.
fn word(text: &str, at: usize) -> &str {
    let rest = &text[at..];
    &rest[..rest.find(is_word_end).unwrap_or(rest.len())]
}

/// A word without the sentence punctuation stuck to its end ("Nf3," or
/// "Qxd5."), keeping the dots of "e.p.".
fn without_trailing_punctuation(w: &str) -> &str {
    if w.ends_with("e.p.") {
        return w;
    }
    w.trim_end_matches([',', '.', ':', '"', '\'', '”', '’', '…'])
}

/// Dots in front of a Black move: "..." or "…". Returns their length.
fn leading_dots(s: &str) -> usize {
    if s.starts_with("...") {
        s.len() - s.trim_start_matches('.').len()
    } else if s.starts_with('…') {
        '…'.len_utf8()
    } else if s.starts_with("..") {
        2
    } else {
        0
    }
}

/// The word at `at`, taking a move broken after its dash by the end of a
/// line ("R- d5") as one word.
fn move_word<'a>(text: &'a str, at: usize, map: &PieceMap) -> &'a str {
    let w = word(text, at);
    let dots = leading_dots(w);
    if w.ends_with('-') && w.len() <= dots + 3 {
        let after = &text[at + w.len()..];
        let spaces = after.len() - after.trim_start_matches([' ', '\u{a0}']).len();
        let next = word(text, at + w.len() + spaces);
        let joined = format!("{}{}", &w[dots..], without_trailing_punctuation(next));
        if spaces > 0 && next.starts_with(|c: char| ('a'..='h').contains(&c)) && parse_move(&joined, map).is_some() {
            return &text[at..at + w.len() + spaces + next.len()];
        }
    }
    w
}

/// Whether a move is written at `at`.
fn is_move_at(text: &str, at: usize, map: &PieceMap) -> bool {
    let w = without_trailing_punctuation(move_word(text, at, map));
    parse_move(&w.replace([' ', '\u{a0}'], ""), map).is_some()
}

pub fn tokenize(text: &str, map: &PieceMap) -> Vec<Tok> {
    tokenize_from(text, map, false)
}

/// Tokens of a text that may go on with a line of moves from the text
/// before it (`in_line`), so that a square at its start is a move: "f6
/// 6.d4" after a paragraph that stopped at "5.O-O".
pub fn tokenize_from(text: &str, map: &PieceMap, in_line: bool) -> Vec<Tok> {
    let mut toks: Vec<Tok> = Vec::new();
    // The last token that isn't spaces or marks: a bare square counts as a
    // move only right after a number or another move.
    let mut after_move = in_line;
    let mut i = 0;
    let push = |toks: &mut Vec<Tok>, kind: TokKind, start: usize, end: usize| {
        if end > start {
            match (toks.last_mut(), &kind) {
                // Keep prose in as few tokens as possible.
                (Some(Tok { kind: TokKind::Text, end: last_end, .. }), TokKind::Text) if *last_end == start => *last_end = end,
                _ => toks.push(Tok { kind, start, end }),
            }
        }
    };
    while i < text.len() {
        let rest = &text[i..];
        let c = rest.chars().next().unwrap();
        let prev_is_word_char = text[..i].chars().next_back().is_some_and(|p| p.is_alphanumeric());

        if c.is_whitespace() {
            let n = rest.len() - rest.trim_start().len();
            push(&mut toks, TokKind::Text, i, i + n);
            i += n;
            continue;
        }
        // "(3) P-c3" and "(4) ... Qxd5": some books put the number in brackets.
        if c == '(' {
            let digits = rest[1..].len() - rest[1..].trim_start_matches(|d: char| d.is_ascii_digit()).len();
            if (1..=3).contains(&digits) && rest[1 + digits..].starts_with(')') {
                let mut j = i + 1 + digits + 1;
                let spaces = text[j..].len() - text[j..].trim_start_matches([' ', '\u{a0}']).len();
                let dots = leading_dots(&text[j + spaces..]);
                // "(2) …, K-c5": a comma may follow the dots.
                let comma = usize::from(dots > 0 && text[j + spaces + dots..].starts_with(','));
                let after_dots = j + spaces + dots + comma;
                let more = text[after_dots..].len() - text[after_dots..].trim_start_matches([' ', '\u{a0}']).len();
                if let (Ok(number), true) = (rest[1..1 + digits].parse::<u32>(), is_move_at(text, after_dots + more, map)) {
                    if dots > 0 {
                        j = after_dots;
                    }
                    push(&mut toks, TokKind::Number { number: number.max(1), black: dots > 0 }, i, j);
                    after_move = true;
                    i = j;
                    continue;
                }
            }
        }
        if matches!(c, '(' | '[') {
            push(&mut toks, TokKind::Open, i, i + 1);
            after_move = false;
            i += 1;
            continue;
        }
        if matches!(c, ')' | ']') {
            push(&mut toks, TokKind::Close, i, i + 1);
            after_move = false;
            i += 1;
            continue;
        }
        if c == ';' {
            push(&mut toks, TokKind::Semicolon, i, i + 1);
            after_move = false;
            i += 1;
            continue;
        }
        if !prev_is_word_char {
            if let Some(result) =
                RESULTS.iter().find(|r| rest.starts_with(**r) && !rest[r.len()..].starts_with(|n: char| n.is_alphanumeric() || n == '-'))
            {
                push(&mut toks, TokKind::Result, i, i + result.len());
                after_move = false;
                i += result.len();
                continue;
            }
        }

        // Castling written with zeros starts with a digit, but it is a word.
        let zero_castle = c == '0' && parse_move(without_trailing_punctuation(word(text, i)), map).is_some_and(|p| p.castle.is_some());

        // A move number, if a move follows it.
        if c.is_ascii_digit() && !prev_is_word_char && !zero_castle {
            let digits = rest.len() - rest.trim_start_matches(|d: char| d.is_ascii_digit()).len();
            let mut j = i + digits;
            let mut black = false;
            let dots = leading_dots(&text[j..]);
            if dots > 0 {
                black = true;
                j += dots;
            } else if text[j..].starts_with('.') {
                j += 1;
                // "12. ...Nf6"
                let spaces = text[j..].len() - text[j..].trim_start_matches(' ').len();
                let more = leading_dots(&text[j + spaces..]);
                if more > 0 {
                    black = true;
                    j += spaces + more;
                }
            }
            let spaces = text[j..].len() - text[j..].trim_start_matches([' ', '\u{a0}']).len();
            let mut k = j + spaces;
            // "12 ...Nf6" (no dot after the number).
            let more = leading_dots(&text[k..]);
            if more > 0 {
                black = true;
                k += more;
            }
            let number: Option<u32> = if digits <= 3 { rest[..digits].parse().ok().filter(|n| *n >= 1) } else { None };
            if let (Some(number), true) = (number, is_move_at(text, k, map)) {
                // The dots before a Black move belong to the number.
                push(&mut toks, TokKind::Number { number, black }, i, if more > 0 { k } else { j });
                after_move = true;
                i = if more > 0 { k } else { j };
                continue;
            }
            // Just a number: prose.
            let w = word(text, i);
            push(&mut toks, TokKind::Text, i, i + w.len().max(digits));
            after_move = false;
            i += w.len().max(digits);
            continue;
        }

        // A word: a move, or prose.
        let w = move_word(text, i, map);
        let dots = leading_dots(w);
        let core = without_trailing_punctuation(&w[dots..]);
        let unbroken: String;
        let core_for_parsing = if core.contains(' ') {
            unbroken = core.replace([' ', '\u{a0}'], "");
            unbroken.as_str()
        } else {
            core
        };
        let parsed = if prev_is_word_char { None } else { parse_move(core_for_parsing, map) };
        let accepted = parsed.filter(|p| {
            // A square on its own ("the e4 square") or two files ("ed") is a
            // move only in a line of moves, or when marked ("e4!", "...e5").
            let needs_context = p.bare_square || p.to_file.is_some();
            !needs_context || after_move || dots > 0 || !split_suffix(core_for_parsing).1.is_empty()
        });
        match accepted {
            Some(pattern) => {
                let start = i;
                let mut end = i + dots + core.len();
                let mut word_end = i + w.len();
                // "exd6 e.p.": the note belongs to the move.
                if end == word_end {
                    let after = &text[end..];
                    let spaces = after.len() - after.trim_start_matches(' ').len();
                    if spaces <= 1 && after[spaces..].starts_with("e.p.") {
                        end += spaces + "e.p.".len();
                        word_end = end;
                    }
                }
                push(&mut toks, TokKind::Move { pattern, black: dots > 0 }, start, end);
                after_move = true;
                push(&mut toks, TokKind::Text, end, word_end);
                // "Nf3." ends the sentence, and the line of moves with it.
                if word_end > end && !is_transparent(&text[end..word_end]) {
                    after_move = false;
                }
                i = word_end;
                continue;
            }
            None => {
                let len = w.len().max(c.len_utf8());
                push(&mut toks, TokKind::Text, i, i + len);
                if !is_transparent(&text[i..i + len]) {
                    after_move = false;
                }
            }
        }
        i += w.len().max(c.len_utf8());
    }
    toks
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tokens written compactly: moves as `<…>`, numbers as `#12` / `#12b`,
    /// results as `{…}`, brackets as they are, prose dropped.
    fn shape(text: &str) -> String {
        let toks = tokenize(text, &PieceMap::english());
        // The tokens cover the text exactly.
        assert_eq!(toks.first().map(|t| t.start), Some(0));
        assert_eq!(toks.last().map(|t| t.end), Some(text.len()));
        assert!(toks.windows(2).all(|w| w[0].end == w[1].start));
        toks.iter()
            .filter_map(|t| {
                let s = &text[t.start..t.end];
                Some(match &t.kind {
                    TokKind::Text => return None,
                    TokKind::Number { number, black } => format!("#{number}{}", if *black { "b" } else { "" }),
                    TokKind::Move { black, .. } => format!("<{}{s}>", if *black && !s.starts_with(['.', '…']) { "b:" } else { "" }),
                    TokKind::Open | TokKind::Close | TokKind::Semicolon => s.to_string(),
                    TokKind::Result => format!("{{{s}}}"),
                })
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn numbered_lines_of_moves() {
        assert_eq!(shape("1.e4 e5 2.Nf3 Nc6"), "#1 <e4> <e5> #2 <Nf3> <Nc6>");
        assert_eq!(shape("1. e4 e5 2. Nf3"), "#1 <e4> <e5> #2 <Nf3>");
        assert_eq!(shape("12...Qxd5+! 13.Nf3"), "#12b <Qxd5+!> #13 <Nf3>");
        assert_eq!(shape("12. ...Nf6 and 12…Nd7"), "#12b <Nf6> #12b <Nd7>");
        // British style: no dot after the number.
        assert_eq!(shape("12 Nf3 Nf6 13 0-0"), "#12 <Nf3> <Nf6> #13 <0-0>");
        assert_eq!(shape("12 ...Nf6"), "#12b <Nf6>");
    }

    #[test]
    fn moves_inside_prose() {
        assert_eq!(shape("White plays Nf3, and after ...Nf6 castles."), "<Nf3> <...Nf6>");
        assert_eq!(shape("(12...Nf6 13.e5; 12...d5 13.exd5) and 1-0"), "( #12b <Nf6> #13 <e5> ; #12b <d5> #13 <exd5> ) {1-0}");
        assert_eq!(shape("After 14.Bxh7+! Kxh7 15.Ng5+ Black is lost."), "#14 <Bxh7+!> <Kxh7> #15 <Ng5+>");
        assert_eq!(shape("Not 9...Qh5? 10.g4."), "#9b <Qh5?> #10 <g4>");
        // Evaluation signs stuck to the moves.
        assert_eq!(shape("[9...Nc7 10.h5±] 10.Bg5"), "[ #9b <Nc7> #10 <h5±> ] #10 <Bg5>");
        assert_eq!(shape("16...Bg6 17.h4+– and 7.Kd2 exd4µ"), "#16b <Bg6> #17 <h4+–> #7 <Kd2> <exd4µ>");
        assert_eq!(shape("Position after: 14.Qd2±"), "#14 <Qd2±>");
    }

    #[test]
    fn squares_and_numbers_in_prose_are_not_moves() {
        assert_eq!(shape("The e4 square is weak, and so is d5."), "");
        assert_eq!(shape("In 1972 Fischer won 12.5 points. 1. The first idea."), "");
        assert_eq!(shape("He scored 3.5 from 4 and plays on e4."), "");
        // But a marked square is a move, and so is one after another move.
        assert_eq!(shape("Strong was e4! or ...e5 at once."), "<e4!> <...e5>");
        assert_eq!(shape("Nf3 d5 is the game."), "<Nf3> <d5>");
        // A full stop ends the line of moves.
        assert_eq!(shape("He played Nf3. e4 was better?"), "<Nf3>");
    }

    #[test]
    fn numbers_in_brackets_and_named_pawns() {
        assert_eq!(shape("(3) P-c3 P-d5! (4) Pxd5"), "#3 <P-c3> <P-d5!> #4 <Pxd5>");
        assert_eq!(shape("(4) … Qxd5 (5) Pxd4 Kt-c6"), "#4b <Qxd5> #5 <Pxd4> <Kt-c6>");
        // Ordinary brackets are still brackets.
        assert_eq!(shape("(see page 3) and (12...Nf6)"), "( ) ( #12b <Nf6> )");
        assert_eq!(shape("(5) Pxe5, Pxe5; (6) Ktxe5"), "#5 <Pxe5> <Pxe5> ; #6 <Ktxe5>");
        assert_eq!(shape("(2) …, K-c5; (3) R-e5; K-d6"), "#2b <K-c5> ; #3 <R-e5> ; <K-d6>");
        // A move broken by the end of a line.
        assert_eq!(shape("(5) R- d5, K-b6 and Kt- c3."), "#5 <R- d5> <K-b6> <Kt- c3>");
        assert_eq!(shape("a well- known idea"), "");
    }

    #[test]
    fn castling_and_results_are_told_apart() {
        assert_eq!(shape("10.0-0 0-0-0 and 1/2-1/2"), "#10 <0-0> <0-0-0> {1/2-1/2}");
        assert_eq!(shape("12.O-O O-O 0-1"), "#12 <O-O> <O-O> {0-1}");
    }
}
