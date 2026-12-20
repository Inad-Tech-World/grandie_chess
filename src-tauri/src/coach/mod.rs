//! The talking coach. It shows ideas on the board, not just in words: it
//! plays the reply that punishes a mistake, takes the moves back, plays the
//! better line, and narrates as it goes. The chess always comes from an
//! engine (Stockfish, or Leela in the AlphaZero style); an AI model, when
//! enabled, only puts the engine's lines into words.

pub mod chat;
pub mod engine;
pub mod facts;
pub mod motifs;
pub mod narrate;
pub mod positional;
pub mod script;
pub mod structures;

use serde::{Deserialize, Serialize};
use shakmaty::{Color, Position};
use specta::Type;

use crate::analysis::classify::{classify, MoveClass, MoveFacts};
use crate::error::Result;
use crate::game::position::{fen_of, parse_fen, parse_uci, san_of};
use engine::{CoachAnalysis, CoachDef};
use facts::{color_name, eval_words, line_facts, LineFacts};
use script::{CoachScript, CoachShape, SayRole, ScriptBuilder};

/// How many moves of a line the coach plays on the board.
const LINE_MOVES: usize = 4;

/// Who the user is in the moves being explained, so that "you" is always
/// the user: their own move in a puzzle, a game in progress or training
/// (`Mover`), one side of a reviewed game, or nobody (someone else's game).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Student {
    #[default]
    Mover,
    White,
    Black,
    Nobody,
}

impl Student {
    /// The user's colour, when it is one side of the game.
    pub fn color(self) -> Option<Color> {
        match self {
            Student::White => Some(Color::White),
            Student::Black => Some(Color::Black),
            Student::Mover | Student::Nobody => None,
        }
    }
}

/// The players' names, when the game has them.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Players {
    pub white: Option<String>,
    pub black: Option<String>,
}

impl Players {
    /// How to call `color`'s player: the name ("Maia 2200"; "Fischer" for
    /// "Fischer, Robert James"), or the colour.
    fn name(&self, color: Color) -> String {
        let name = match color {
            Color::White => self.white.as_deref(),
            Color::Black => self.black.as_deref(),
        };
        name.map(|n| n.split(',').next().unwrap_or(n).trim())
            .filter(|n| !n.is_empty() && *n != "?" && !n.eq_ignore_ascii_case("you"))
            .map_or_else(|| color_name(color).to_string(), str::to_string)
    }
}

/// One side of the board as the coach speaks of it.
#[derive(Debug, Clone, PartialEq)]
enum Person {
    You,
    Named(String),
}

impl Person {
    fn is_you(&self) -> bool {
        *self == Person::You
    }
    /// "You" / "Maia 2200", to start a sentence.
    fn subject(&self) -> &str {
        match self {
            Person::You => "You",
            Person::Named(n) => n,
        }
    }
    /// "your" / "Maia 2200's".
    fn possessive(&self) -> String {
        match self {
            Person::You => "your".into(),
            Person::Named(n) => format!("{n}'s"),
        }
    }
    /// "you're" / "Maia 2200 is".
    fn is(&self) -> String {
        match self {
            Person::You => "you're".into(),
            Person::Named(n) => format!("{n} is"),
        }
    }
    /// "you have" / "Black has".
    fn has(&self) -> String {
        match self {
            Person::You => "you have".into(),
            Person::Named(n) => format!("{n} has"),
        }
    }
}

/// The side that moved and the other side, as the coach names them.
fn persons(student: Student, players: &Players, mover: Color) -> (Person, Person) {
    let named = |c: Color| match student {
        // In someone else's game the sides are White and Black.
        Student::Nobody => Person::Named(color_name(c).to_string()),
        _ => Person::Named(players.name(c)),
    };
    let you = match student {
        Student::Mover => Some(mover),
        s => s.color(),
    };
    let person = |c: Color| if you == Some(c) { Person::You } else { named(c) };
    (person(mover), person(!mover))
}

/// Who "you" are, for the narrator.
fn student_note(student: Student, players: &Players) -> String {
    match student.color() {
        Some(c) => format!(
            "The student played {} in this game; {} played {}. Speak to the student as \"you\" only about {}'s moves, \
             and call the other side {}.",
            color_name(c),
            players.name(!c),
            color_name(!c),
            color_name(c),
            players.name(!c)
        ),
        None if student == Student::Nobody => {
            "This is not the student's own game: speak of the sides as White and Black, never as \"you\".".into()
        }
        None => "The student made the move being explained: speak to them as \"you\".".into(),
    }
}

/// A move to explain, with the engine's view of it. Win percentages are from
/// the mover's point of view.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MoveContext {
    pub fen_before: String,
    /// The move that led to `fen_before`, to highlight on the board.
    pub last_move_before: Option<String>,
    /// The move played (UCI).
    pub played: String,
    /// The engine's best line from `fen_before`, in SAN (first = best move).
    pub best_line: Vec<String>,
    /// The engine's line after the played move, in SAN (the reply first).
    pub reply_line: Vec<String>,
    pub win_before: f64,
    pub win_after: f64,
    pub class: MoveClass,
}

impl MoveContext {
    /// Work out the context with the coach's engine.
    pub async fn from_engine(state: &crate::state::AppState, coach: &CoachDef, fen_before: &str, played: &str) -> Result<MoveContext> {
        let pos = parse_fen(fen_before)?;
        let m = parse_uci(&pos, played)?;
        let mover = pos.turn();
        let mut after = pos.clone();
        after.play_unchecked(m);
        let before = state.coach.analyse(state, coach, fen_before, 2).await?;
        let after_an = state.coach.analyse(state, coach, &fen_of(&after), 1).await?;
        let pov = |white_win: f64| if mover == Color::White { white_win } else { 100.0 - white_win };
        let best_win = pov(before.white_win(0));
        let played_win = terminal_win(&after, mover).unwrap_or_else(|| pov(after_an.white_win(0)));
        let played_best = before.best_uci() == Some(played);
        let facts = MoveFacts {
            best_win,
            played_win,
            second_win: before.lines.get(1).and_then(|l| l.white_win).map(pov),
            played_best,
            sacrificed: 0,
        };
        Ok(MoveContext {
            fen_before: fen_of(&pos),
            last_move_before: None,
            played: played.to_string(),
            best_line: before.lines.first().map(|l| l.san.clone()).unwrap_or_default(),
            reply_line: after_an.lines.first().map(|l| l.san.clone()).unwrap_or_default(),
            win_before: best_win,
            win_after: played_win,
            class: classify(&facts),
        })
    }
}

/// The mover's win% if the move ended the game.
fn terminal_win(after: &shakmaty::Chess, mover: Color) -> Option<f64> {
    if after.is_checkmate() {
        return Some(if after.turn() == mover { 0.0 } else { 100.0 });
    }
    after.is_game_over().then_some(50.0)
}

fn class_words(class: MoveClass) -> &'static str {
    match class {
        MoveClass::Brilliant => "a brilliant move",
        MoveClass::Great => "a great move",
        MoveClass::Best => "the best move",
        MoveClass::Good => "a good move",
        MoveClass::Inaccuracy => "an inaccuracy",
        MoveClass::Mistake => "a mistake",
        MoveClass::Blunder => "a blunder",
    }
}

/// "14. Nf3" or "14... Nf6".
pub fn numbered(pos: &shakmaty::Chess, san: &str) -> String {
    let n = pos.fullmoves().get();
    if pos.turn() == Color::White {
        format!("{n}. {san}")
    } else {
        format!("{n}... {san}")
    }
}

fn plural(n: i32, word: &str) -> String {
    if n.abs() == 1 {
        format!("{} {word}", n.abs())
    } else {
        format!("{} {word}s", n.abs())
    }
}

/// What a move cost, in words: the change of verdict, or, when the verdict
/// stays the same ("about equal" both times), how much of the winning
/// chances went. Win percentages are the mover's; an opponent's mistake is
/// told from the student's side ("your position goes from about equal to
/// clearly better").
fn what_it_costs(win_before: f64, win_after: f64, mover: &Person, other: &Person) -> String {
    let lost = (win_before - win_after).round().max(1.0);
    let (whose, before, after, change) = if other.is_you() {
        (other, eval_words(100.0 - win_before), eval_words(100.0 - win_after), "rise")
    } else {
        (mover, eval_words(win_before), eval_words(win_after), "drop")
    };
    let possessive = whose.possessive();
    let mut position = format!("{possessive} position");
    position[..1].make_ascii_uppercase();
    if before != after {
        return format!("{position} goes from {before} to {after}.");
    }
    format!("{position} is still {before}, but {possessive} winning chances {change} by about {lost:.0}%.")
}

/// Material won, in the words a coach would use ("a piece", "the queen").
fn material_words(n: i32) -> String {
    match n.abs() {
        1 => "a pawn".into(),
        3 => "a piece".into(),
        4 => "a piece and a pawn".into(),
        5 => "a rook".into(),
        9 => "the queen".into(),
        n => format!("{} of material", plural(n, "pawn")),
    }
}

/// What a line achieves, in one sentence, from its first mover's view.
/// `them` is the other side.
/// A pattern's name in a sentence, for the patterns worth naming to a
/// player ("a fork"); a plain "mate in two" isn't.
fn pattern_words(id: &str) -> Option<(&'static str, bool)> {
    Some(match id {
        "fork" => ("a fork", false),
        "discoveredAttack" => ("a discovered attack", false),
        "discoveredCheck" => ("a discovered check", false),
        "doubleCheck" => ("a double check", false),
        "greekGift" => ("the Greek gift", false),
        "backRankMate" => ("a back-rank mate", true),
        "smotheredMate" => ("a smothered mate", true),
        _ => return None,
    })
}

/// The end of a sentence about a line: ", a fork, winning the rook." or,
/// for a named mate, ": a back-rank mate."
fn with_pattern(pattern: Option<(&'static str, bool)>, outcome: Option<String>) -> String {
    match (pattern, outcome) {
        (Some((name, true)), _) => format!(": {name}."),
        (Some((name, false)), Some(o)) => format!(": {name}, {o}"),
        (Some((name, false)), None) => format!(": {name}."),
        (None, Some(o)) => format!(", {o}"),
        (None, None) => ".".into(),
    }
}

fn line_outcome(f: &LineFacts, them: &Person) -> Option<String> {
    if f.mate {
        return Some("and that's checkmate.".into());
    }
    if f.material_change >= 1 {
        return Some(format!("winning {}.", material_words(f.material_change)));
    }
    if f.material_change <= -2 {
        return Some(format!("giving up material, but {} to be careful.", them.has()));
    }
    if f.first_move_attacks.len() >= 2 {
        let names: Vec<String> = f.first_move_attacks.iter().take(2).map(|t| format!("the {} on {}", t.role, t.square)).collect();
        return Some(format!("attacking {} at the same time.", names.join(" and ")));
    }
    if f.checks > 0 {
        return Some("keeping the initiative with checks.".into());
    }
    None
}

/// Facts for the narrator about a move and its lines.
fn context_facts(ctx: &MoveContext, played_san: &str, reply: &LineFacts, better: &LineFacts) -> serde_json::Value {
    serde_json::json!({
        "played": played_san,
        "class": class_words(ctx.class),
        "beforeMove": eval_words(ctx.win_before),
        "afterMove": eval_words(ctx.win_after),
        "winBefore": ctx.win_before.round(),
        "winAfter": ctx.win_after.round(),
        "replyLine": reply,
        "betterLine": better,
    })
}

/// Script for one move: why it fails (or works) and what was better, shown
/// on the board. Ends back on `return_fen`.
pub fn explain_move_script(
    id: String,
    coach: &CoachDef,
    ctx: &MoveContext,
    return_fen: &str,
    return_last_move: Option<String>,
    student: Student,
    players: &Players,
) -> Result<(CoachScript, narrate::NarrationContext)> {
    let pos = parse_fen(&ctx.fen_before)?;
    let mover = pos.turn();
    let m = parse_uci(&pos, &ctx.played)?;
    let played_san = san_of(&pos, m);
    let label = numbered(&pos, &played_san);
    let mut after = pos.clone();
    after.play_unchecked(m);
    let reply = line_facts(&after, &ctx.reply_line);
    let better = line_facts(&pos, &ctx.best_line);
    // The tactical patterns of both lines, named when they are clear ones.
    let allowed_pattern = motifs::detect_san(&fen_of(&after), &ctx.reply_line).and_then(pattern_words);
    let missed_pattern = motifs::detect_san(&ctx.fen_before, &ctx.best_line).and_then(pattern_words);
    let best_san = ctx.best_line.first().cloned();
    // Who moved and who answers, as the coach names them: "you" is always
    // the student.
    let (me, them) = persons(student, players, mover);
    // The opponent's move in the student's game: "29. Rb6 is a blunder by Maia 2200".
    let by = if them.is_you() { format!(" by {}", me.subject()) } else { String::new() };

    let mut b = ScriptBuilder::new(&ctx.fen_before, ctx.last_move_before.clone())?;
    let error = ctx.class.is_error();
    b.shapes(CoachShape::arrow(&ctx.played, if error { "red" } else { "green" }).into_iter().collect());
    if error {
        b.say(
            SayRole::Intro,
            format!(
                "{label} is {}{by}. {} Let's see why.",
                class_words(ctx.class),
                what_it_costs(ctx.win_before, ctx.win_after, &me, &them)
            ),
        );
        b.play_san(&played_san);
        b.clear_shapes();
        let theirs = eval_words(100.0 - ctx.win_after);
        match ctx.reply_line.first() {
            Some(r) => {
                let outcome = with_pattern(allowed_pattern, line_outcome(&reply.clone(), &me));
                let answer =
                    if them.is_you() { format!("You can answer {r}{outcome}") } else { format!("{} answers {r}{outcome}", them.subject()) };
                b.say(SayRole::Refutation, answer);
                b.play_line(&ctx.reply_line, LINE_MOVES);
                b.say(SayRole::Consequence, format!("Now {} {theirs}.", them.is()));
            }
            None => {
                let mut now = format!("{} now {theirs}.", them.is());
                now[..1].make_ascii_uppercase();
                b.say(SayRole::Refutation, now);
            }
        }
        b.back_to_start();
        if let Some(best) = &best_san {
            b.shapes(CoachShape::arrow(&san_to_uci(&pos, best).unwrap_or_default(), "green").into_iter().collect());
            let why = with_pattern(missed_pattern, line_outcome(&better, &them));
            let kept = eval_words(ctx.win_before);
            let (better_say, summary) = match (&me, them.is_you()) {
                (Person::You, _) => (format!("Instead, {best} was stronger{why}"), format!("With this line you'd stay {kept}.")),
                (Person::Named(n), true) => (
                    format!("{n} should have played {best}{}", why.replace("you have to", "you'd have to")),
                    format!("That would have kept {n} {kept}."),
                ),
                (Person::Named(n), false) => (format!("Instead, {best} was stronger{why}"), format!("With that line {n} stays {kept}.")),
            };
            b.say(SayRole::Better, better_say);
            b.clear_shapes();
            b.play_line(&ctx.best_line, LINE_MOVES + 1);
            b.say(SayRole::Summary, summary);
            b.back_to_start();
        }
    } else {
        let quality = if ctx.class == MoveClass::Good { "a good move".to_string() } else { class_words(ctx.class).to_string() };
        b.say(SayRole::Intro, format!("{label} is {quality}{by}."));
        b.play_san(&played_san);
        b.clear_shapes();
        if !ctx.reply_line.is_empty() {
            b.say(SayRole::Idea, format!("The engine expects {} next.", ctx.reply_line.first().cloned().unwrap_or_default()));
            b.play_line(&ctx.reply_line, LINE_MOVES);
        }
        let stays = match &me {
            Person::You => "You stay".to_string(),
            Person::Named(n) => format!("{n} stays"),
        };
        b.say(SayRole::Summary, format!("{stays} {}.", eval_words(ctx.win_after)));
        b.back_to_start();
        if ctx.class == MoveClass::Good {
            if let Some(best) = best_san.as_ref().filter(|b| **b != played_san) {
                b.say(SayRole::Better, format!("{best} was a little more precise."));
                b.play_line(&ctx.best_line, LINE_MOVES);
                b.back_to_start();
            }
        }
    }
    b.clear_shapes();
    let title = format!("{label}: {}", class_words(ctx.class));
    let script = b.finish(id, &coach.id, title, return_fen.to_string(), return_last_move);
    let mut allowed: Vec<String> = vec![played_san.clone()];
    allowed.extend(reply.san.iter().cloned());
    allowed.extend(better.san.iter().cloned());
    let nctx = narrate::NarrationContext {
        side_to_move: color_name(mover).into(),
        phase: facts::phase(&pos).into(),
        opening: None,
        facts: {
            let mut facts = context_facts(ctx, &played_san, &reply, &better);
            facts["playedBy"] = serde_json::json!(match &me {
                Person::You => "the student".to_string(),
                Person::Named(n) if them.is_you() => format!("{n}, the student's opponent"),
                Person::Named(n) => n.clone(),
            });
            facts
        },
        allowed_moves: allowed,
        student: student_note(student, players),
        teaching: false,
    };
    Ok((script, nctx))
}

/// The moments of a reviewed game to walk through, in game order. Knowing
/// the student's side, their own moments come first: up to four mistakes
/// and blunders (topped up with inaccuracies when there are few, and one
/// brilliant move if they found one), then up to two of the opponent's
/// worst mistakes. Otherwise the review's key moments, at most six.
pub fn walk_moments(review: &crate::analysis::review::ReviewResult, student: Student) -> Vec<u32> {
    use crate::analysis::review::MoveReview;
    use crate::game::position::Side;
    let Some(me) = student.color().map(Side::from) else {
        let mut plies = review.key_moments.clone();
        plies.sort_unstable();
        plies.dedup();
        plies.truncate(6);
        return plies;
    };
    let by_cost = |side: Side, classes: &[MoveClass]| {
        let mut moves: Vec<&MoveReview> = review.moves.iter().filter(|m| m.side == side && classes.contains(&m.class)).collect();
        moves.sort_by(|a, b| (b.win_before - b.win_after).total_cmp(&(a.win_before - a.win_after)));
        moves.into_iter().map(|m| m.ply).collect::<Vec<u32>>()
    };
    let mut mine = by_cost(me, &[MoveClass::Mistake, MoveClass::Blunder]);
    if mine.len() < 3 {
        mine.extend(by_cost(me, &[MoveClass::Inaccuracy]).into_iter().take(3 - mine.len()));
    }
    let brilliant = review.moves.iter().find(|m| m.side == me && m.class == MoveClass::Brilliant).map(|m| m.ply);
    mine.truncate(if brilliant.is_some() { 3 } else { 4 });
    mine.extend(brilliant);
    mine.extend(by_cost(me.other(), &[MoveClass::Mistake, MoveClass::Blunder]).into_iter().take(2));
    mine.sort_unstable();
    mine.dedup();
    mine
}

/// The walk-through's first words: whose game it is and what is coming.
pub fn walk_intro(review: &crate::analysis::review::ReviewResult, plies: &[u32], student: Student, players: &Players) -> String {
    let Some(me) = student.color() else {
        return if plies.len() == 1 {
            "Let's look at the key moment of this game.".to_string()
        } else {
            format!("Let's go through the {} key moments of this game.", plies.len())
        };
    };
    let side = crate::game::position::Side::from(me);
    let moves: Vec<&crate::analysis::review::MoveReview> =
        plies.iter().filter_map(|p| review.moves.get((*p as usize).saturating_sub(1))).collect();
    let own = |m: &&crate::analysis::review::MoveReview| m.side == side;
    let improve = moves.iter().filter(|m| own(m) && m.class != MoveClass::Brilliant).count();
    let brilliant = moves.iter().any(|m| own(m) && m.class == MoveClass::Brilliant);
    let theirs = moves.iter().filter(|m| !own(m)).count();
    let moments = |n: usize| if n == 1 { "one moment".to_string() } else { format!("{n} moments") };
    let mut parts = Vec::new();
    if improve > 0 {
        parts.push(format!("{} where you could have done better", moments(improve)));
    }
    if brilliant {
        parts.push("your brilliant move".to_string());
    }
    if theirs > 0 {
        parts.push(format!("{} where {} went wrong", moments(theirs), players.name(!me)));
    }
    let list = match parts.len() {
        0 => return format!("You played {}, and there's nothing to correct in this game.", color_name(me)),
        1 => parts.remove(0),
        _ => {
            let last = parts.pop().unwrap_or_default();
            format!("{}, and {last}", parts.join(", "))
        }
    };
    format!("You played {}. Let's look at {list}.", color_name(me))
}

/// After an opponent's mistake: did the student take the chance? `reply`
/// is the move that punishes it, `played` the student's move in the game.
pub fn punished(reply: &str, played: Option<&str>) -> Option<String> {
    let bare = |san: &str| san.trim_end_matches(['+', '#', '!', '?']).to_string();
    let played = played?;
    Some(if bare(played) == bare(reply) {
        format!("And you found it: {played}.")
    } else {
        format!("In the game you played {played}; {reply} was the way to punish it.")
    })
}

/// Script that plays an engine line from a position and explains where it
/// leads ("Why?" next to an engine line).
pub fn explain_line_script(
    id: String,
    coach: &CoachDef,
    fen: &str,
    last_move: Option<String>,
    line: &[String],
    white_win: Option<f64>,
) -> Result<(CoachScript, narrate::NarrationContext)> {
    let pos = parse_fen(fen)?;
    let mover = pos.turn();
    let f = line_facts(&pos, line);
    let mut b = ScriptBuilder::new(fen, last_move.clone())?;
    let first = f.san.first().cloned().unwrap_or_default();
    let outcome = line_outcome(&f, &Person::Named(color_name(!mover).to_string())).map(|o| format!(", {o}")).unwrap_or_else(|| ".".into());
    if let Some(uci) = san_to_uci(&pos, &first) {
        b.shapes(CoachShape::arrow(&uci, "green").into_iter().collect());
    }
    b.say(SayRole::Intro, format!("The engine's idea here is {}{outcome}", numbered(&pos, &first)));
    b.clear_shapes();
    b.play_line(line, LINE_MOVES + 2);
    if let Some(w) = white_win {
        let mover_win = if mover == Color::White { w } else { 100.0 - w };
        b.say(SayRole::Summary, format!("{} ends up {}.", color_name(mover), eval_words(mover_win)));
    }
    b.back_to_start();
    let script = b.finish(id, &coach.id, format!("The idea behind {first}"), fen_of(&pos), last_move);
    let nctx = narrate::NarrationContext {
        side_to_move: color_name(mover).into(),
        phase: facts::phase(&pos).into(),
        opening: None,
        facts: serde_json::json!({ "line": f, "evalForSideToMove": white_win.map(|w| eval_words(if mover == Color::White { w } else { 100.0 - w })) }),
        allowed_moves: f.san.clone(),
        student: String::new(),
        teaching: false,
    };
    Ok((script, nctx))
}

/// A short script that just demonstrates moves with given narration (the
/// chat coach's `show_line` tool). Illegal moves end the line early.
pub fn demo_script(
    id: String,
    coach_id: &str,
    fen: &str,
    moves: &[String],
    narration: &[String],
    title: &str,
) -> Result<(CoachScript, usize)> {
    let mut b = ScriptBuilder::new(fen, None)?;
    if let Some(intro) = narration.first() {
        b.say(SayRole::Intro, intro.clone());
    }
    let mut played = 0;
    for (i, san) in moves.iter().enumerate().take(12) {
        if !b.play_san(san) {
            break;
        }
        played += 1;
        if let Some(line) = narration.get(i + 1).filter(|l| !l.trim().is_empty()) {
            b.say(SayRole::Idea, line.clone());
        } else {
            b.pause(script::MOVE_PAUSE_MS);
        }
    }
    b.pause(600);
    b.back_to_start();
    let return_fen = fen_of(&parse_fen(fen)?);
    Ok((b.finish(id, coach_id, title, return_fen, None), played))
}

pub fn san_to_uci(pos: &shakmaty::Chess, san: &str) -> Option<String> {
    crate::game::position::parse_san(pos, san).ok().map(crate::game::position::uci_of)
}

/// Turn a coach analysis line into SAN from its position.
pub fn top_line(an: &CoachAnalysis) -> Vec<String> {
    an.lines.first().map(|l| l.san.clone()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coach::script::CoachStep;

    fn coach() -> CoachDef {
        engine::coach_defs().into_iter().next().unwrap()
    }

    #[test]
    fn a_mistake_shows_the_refutation_then_the_better_move() {
        // 1. e4 e5 2. Nf3 Nc6 3. Bc4 Nd4?! 4. Nxe5? Qg5 (hitting e5 and g2).
        let fen = "r1bqkbnr/pppp1ppp/8/4p3/2BnP3/5N2/PPPP1PPP/RNBQK2R w KQkq - 4 4";
        let ctx = MoveContext {
            fen_before: fen.into(),
            last_move_before: Some("c6d4".into()),
            played: "f3e5".into(),
            best_line: vec!["Nxd4".into(), "exd4".into(), "c3".into()],
            reply_line: vec!["Qg5".into(), "Nxf7".into(), "Qxg2".into(), "Rf1".into()],
            win_before: 62.0,
            win_after: 30.0,
            class: MoveClass::Blunder,
        };
        let (script, nctx) =
            explain_move_script("t".into(), &coach(), &ctx, fen, Some("c6d4".into()), Student::Mover, &Players::default()).unwrap();
        let moves: Vec<&str> =
            script.steps.iter().filter_map(|s| if let CoachStep::Move { san, .. } = s { Some(san.as_str()) } else { None }).collect();
        assert_eq!(moves[0], "Nxe5", "first the move that was played");
        assert_eq!(&moves[1..5], ["Qg5", "Nxf7", "Qxg2", "Rf1"], "then the punishment");
        assert!(moves.contains(&"Nxd4"), "then the better move");
        let backs = script.steps.iter().filter(|s| matches!(s, CoachStep::Back { .. })).count();
        assert_eq!(backs, 5 + 3, "every demonstrated move is taken back");
        let texts: Vec<&str> = script.says().map(|(_, _, t)| t).collect();
        assert!(texts[0].starts_with("4. Nxe5 is a blunder"), "{}", texts[0]);
        assert!(texts.iter().any(|t| t.contains("Instead, Nxd4")), "{texts:?}");
        assert!(nctx.allowed_moves.contains(&"Qg5".to_string()));
        assert_eq!(script.return_fen, fen);
    }

    #[test]
    fn the_coach_names_the_fork_a_blunder_allows() {
        // 3. h3?? lets ...Nxc2+ fork the king and the rook.
        let fen = "r1bqkbnr/pppp1ppp/8/4p3/1n2P3/8/PPPP1PPP/RNBQKBNR w KQkq - 2 3";
        let ctx = MoveContext {
            fen_before: fen.into(),
            last_move_before: None,
            played: "h2h3".into(),
            best_line: vec!["Na3".into(), "Nf6".into()],
            reply_line: vec!["Nxc2+".into(), "Ke2".into(), "Nxa1".into()],
            win_before: 50.0,
            win_after: 8.0,
            class: MoveClass::Blunder,
        };
        let (script, _) = explain_move_script("t".into(), &coach(), &ctx, fen, None, Student::Mover, &Players::default()).unwrap();
        let said: Vec<&str> = script.says().map(|(_, _, t)| t).collect();
        assert!(said.iter().any(|t| t.contains("answers Nxc2+: a fork, winning")), "{said:?}");
    }

    /// The blunder 4. Nxe5? from the test above, explained for `student`.
    fn nxe5_said(student: Student) -> Vec<String> {
        let fen = "r1bqkbnr/pppp1ppp/8/4p3/2BnP3/5N2/PPPP1PPP/RNBQK2R w KQkq - 4 4";
        let ctx = MoveContext {
            fen_before: fen.into(),
            last_move_before: Some("c6d4".into()),
            played: "f3e5".into(),
            best_line: vec!["Nxd4".into(), "exd4".into(), "c3".into()],
            reply_line: vec!["Qg5".into(), "Nxf7".into(), "Qxg2".into(), "Rf1".into()],
            win_before: 62.0,
            win_after: 30.0,
            class: MoveClass::Blunder,
        };
        let players = Players { white: Some("Maia 2200".into()), black: Some("Arnold Nehemiah".into()) };
        let (script, nctx) = explain_move_script("t".into(), &coach(), &ctx, fen, None, student, &players).unwrap();
        let mut said: Vec<String> = script.says().map(|(_, _, t)| t.to_string()).collect();
        said.push(nctx.student);
        said
    }

    #[test]
    fn the_students_own_move_is_theirs() {
        // Played as White, or the user's move in a puzzle: "you".
        for student in [Student::Mover, Student::White] {
            let said = nxe5_said(student);
            assert_eq!(said[0], "4. Nxe5 is a blunder. Your position goes from a little better to a little worse. Let's see why.");
            // The other side by its player's name.
            assert_eq!(said[1], "Arnold Nehemiah answers Qg5.");
            assert!(said.iter().any(|t| t.starts_with("Instead, Nxd4 was stronger")), "{said:?}");
            assert!(said.iter().any(|t| t == "With this line you'd stay a little better."), "{said:?}");
        }
    }

    #[test]
    fn the_opponents_mistake_is_named_and_told_from_the_students_side() {
        // The user played Black: White's blunder is Maia's, and the chance is theirs.
        let said = nxe5_said(Student::Black);
        assert_eq!(said[0], "4. Nxe5 is a blunder by Maia 2200. Your position goes from a little worse to a little better. Let's see why.");
        assert!(said[1].starts_with("You can answer Qg5"), "{said:?}");
        assert_eq!(said[2], "Now you're a little better.");
        assert!(said.iter().any(|t| t.starts_with("Maia 2200 should have played Nxd4")), "{said:?}");
        assert!(said.iter().any(|t| t == "That would have kept Maia 2200 a little better."), "{said:?}");
        assert!(said.last().unwrap().contains("The student played Black"), "{said:?}");
    }

    #[test]
    fn in_someone_elses_game_the_sides_are_white_and_black() {
        let said = nxe5_said(Student::Nobody);
        assert_eq!(said[0], "4. Nxe5 is a blunder. White's position goes from a little better to a little worse. Let's see why.");
        assert!(said[1].starts_with("Black answers Qg5"), "{said:?}");
        assert_eq!(said[2], "Now Black is a little better.");
        assert!(said.iter().any(|t| t == "With that line White stays a little better."), "{said:?}");
        let spoken = said[..said.len() - 1].join(" ").to_lowercase();
        assert!(!spoken.contains("you") && !spoken.contains("maia"), "{spoken}");
    }

    fn review_of(moves: &[(crate::game::position::Side, MoveClass, f64)]) -> crate::analysis::review::ReviewResult {
        use crate::analysis::review::{MoveReview, ReviewDepth, ReviewResult};
        let moves: Vec<MoveReview> = moves
            .iter()
            .enumerate()
            .map(|(i, (side, class, drop))| MoveReview {
                ply: i as u32 + 1,
                side: *side,
                uci: String::new(),
                san: format!("m{}", i + 1),
                class: *class,
                win_before: 50.0,
                win_after: 50.0 - drop,
                accuracy: 0.0,
                best: None,
                best_san: None,
                best_line: vec![],
                pattern: None,
            })
            .collect();
        let mut errors: Vec<&MoveReview> = moves.iter().filter(|m| m.class.is_error() && m.class != MoveClass::Inaccuracy).collect();
        errors.sort_by(|a, b| a.win_after.total_cmp(&b.win_after));
        ReviewResult {
            start_fen: crate::game::position::START_FEN.into(),
            engine: "test".into(),
            depth: ReviewDepth::Quick,
            evals: vec![],
            key_moments: errors.iter().map(|m| m.ply).collect(),
            moves,
            white: Default::default(),
            black: Default::default(),
        }
    }

    #[test]
    fn the_walk_puts_the_students_moves_first() {
        use crate::game::position::Side::{Black as B, White as W};
        use MoveClass::*;
        // White (the opponent) blunders three times; Black (the user) makes
        // one mistake and two inaccuracies.
        let review = review_of(&[
            (W, Best, 0.0),
            (B, Inaccuracy, 6.0),
            (W, Blunder, 40.0),
            (B, Mistake, 15.0),
            (W, Blunder, 30.0),
            (B, Inaccuracy, 8.0),
            (W, Blunder, 45.0),
            (B, Best, 0.0),
        ]);
        let plies = walk_moments(&review, Student::Black);
        // The user's three moments, and the opponent's two worst.
        assert_eq!(plies, vec![2, 3, 4, 6, 7]);
        let players = Players { white: Some("Maia 2200".into()), black: Some("Arnold Nehemiah".into()) };
        assert_eq!(
            walk_intro(&review, &plies, Student::Black, &players),
            "You played Black. Let's look at 3 moments where you could have done better, and 2 moments where Maia 2200 went wrong."
        );
        // Not knowing the side: the review's own key moments.
        assert_eq!(walk_moments(&review, Student::Nobody), vec![3, 4, 5, 7]);
    }

    #[test]
    fn the_walk_says_whether_the_student_took_the_chance() {
        assert_eq!(punished("Rd1+", Some("Rd1+")).as_deref(), Some("And you found it: Rd1+."));
        assert_eq!(punished("Rd1+", Some("Rd1")).as_deref(), Some("And you found it: Rd1."));
        assert_eq!(punished("Rd1+", Some("Kg8")).as_deref(), Some("In the game you played Kg8; Rd1+ was the way to punish it."));
        assert_eq!(punished("Rd1+", None), None);
    }

    #[test]
    fn demo_lines_stop_at_illegal_moves() {
        let (script, played) = demo_script(
            "d".into(),
            "stockfish",
            crate::game::position::START_FEN,
            &["e4".into(), "e5".into(), "Ke3".into()],
            &["Watch the centre.".into()],
            "Demo",
        )
        .unwrap();
        assert_eq!(played, 2);
        assert!(matches!(script.steps.first(), Some(CoachStep::Say { .. })));
    }
}
