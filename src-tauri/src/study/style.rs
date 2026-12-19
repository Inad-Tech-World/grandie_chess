//! Play-style training, from `resources/study/positional.json`: for each
//! style, units with lessons (the coach shows an idea on the board) and
//! practice positions with a plan to carry out against the engine, plus
//! classic structures to play a whole game from.

use serde::{Deserialize, Serialize};
use shakmaty::Position;
use specta::Type;

use super::goals;
use crate::coach::script::{CoachScript, CoachShape, SayRole, ScriptBuilder};
use crate::error::{Error, Result};
use crate::game::position::{fen_of, parse_fen, parse_san, Side, START_FEN};

#[derive(Debug, Clone, Deserialize)]
struct LessonStep {
    #[serde(default)]
    back: u32,
    #[serde(default)]
    moves: Vec<String>,
    /// `None` leaves the shapes as they are; an empty list clears them.
    shapes: Option<Vec<String>>,
    say: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct LessonDef {
    id: String,
    title: String,
    line: Option<String>,
    fen: Option<String>,
    steps: Vec<LessonStep>,
}

#[derive(Debug, Clone, Deserialize)]
struct PracticeDef {
    id: String,
    title: String,
    line: Option<String>,
    fen: Option<String>,
    goal: String,
    par: u32,
    intro: String,
    hints: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct UnitDef {
    id: String,
    title: String,
    summary: String,
    lessons: Vec<LessonDef>,
    practice: Vec<PracticeDef>,
}

#[derive(Debug, Clone, Deserialize)]
struct StyleDef {
    id: String,
    title: String,
    tagline: String,
    description: String,
    units: Vec<UnitDef>,
}

#[derive(Debug, Clone, Deserialize)]
struct StructureDef {
    id: String,
    title: String,
    side: Side,
    line: String,
    summary: String,
}

#[derive(Deserialize)]
struct File {
    styles: Vec<StyleDef>,
    structures: Vec<StructureDef>,
}

fn file() -> File {
    serde_json::from_str(include_str!("../../resources/study/positional.json")).expect("valid positional.json")
}

/// The position a line of SAN moves from the start leads to, or a FEN.
fn position_of(line: Option<&str>, fen: Option<&str>) -> Result<shakmaty::Chess> {
    if let Some(f) = fen {
        return parse_fen(f);
    }
    let mut pos = parse_fen(START_FEN)?;
    for san in line.unwrap_or_default().split_whitespace() {
        let m = parse_san(&pos, san)?;
        pos.play_unchecked(m);
    }
    Ok(pos)
}

fn side_of(pos: &shakmaty::Chess) -> Side {
    if pos.turn() == shakmaty::Color::White {
        Side::White
    } else {
        Side::Black
    }
}

// ---- what the UI sees ----

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StyleLessonInfo {
    pub id: String,
    pub title: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StylePractice {
    pub id: String,
    pub title: String,
    pub fen: String,
    /// The learner plays the side to move.
    pub side: Side,
    pub goal: String,
    /// The goal as a task, in words.
    pub goal_text: String,
    pub par: u32,
    pub intro: String,
    pub hints: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StyleUnit {
    pub id: String,
    pub title: String,
    pub summary: String,
    pub lessons: Vec<StyleLessonInfo>,
    pub practice: Vec<StylePractice>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StyleStructure {
    pub id: String,
    pub title: String,
    /// The side the learner takes.
    pub side: Side,
    pub fen: String,
    /// The moves that lead there, numbered.
    pub moves: String,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PlayStyle {
    pub id: String,
    pub title: String,
    pub tagline: String,
    pub description: String,
    pub units: Vec<StyleUnit>,
    pub structures: Vec<StyleStructure>,
}

fn numbered(line: &str) -> String {
    line.split_whitespace()
        .enumerate()
        .map(|(i, san)| if i % 2 == 0 { format!("{}. {san}", i / 2 + 1) } else { san.to_string() })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn styles() -> Result<Vec<PlayStyle>> {
    let f = file();
    let structures = f
        .structures
        .iter()
        .map(|s| {
            Ok(StyleStructure {
                id: s.id.clone(),
                title: s.title.clone(),
                side: s.side,
                fen: fen_of(&position_of(Some(&s.line), None)?),
                moves: numbered(&s.line),
                summary: s.summary.clone(),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    f.styles
        .into_iter()
        .map(|style| {
            let units = style
                .units
                .into_iter()
                .map(|u| {
                    let practice = u
                        .practice
                        .into_iter()
                        .map(|p| {
                            let pos = position_of(p.line.as_deref(), p.fen.as_deref())?;
                            let goal = goals::parse(&p.goal).ok_or_else(|| Error::other(format!("{}: unknown goal {}", p.id, p.goal)))?;
                            Ok(StylePractice {
                                id: p.id,
                                title: p.title,
                                fen: fen_of(&pos),
                                side: side_of(&pos),
                                goal: p.goal,
                                goal_text: goals::describe(goal),
                                par: p.par,
                                intro: p.intro,
                                hints: p.hints,
                            })
                        })
                        .collect::<Result<Vec<_>>>()?;
                    Ok(StyleUnit {
                        id: u.id,
                        title: u.title,
                        summary: u.summary,
                        lessons: u.lessons.into_iter().map(|l| StyleLessonInfo { id: l.id, title: l.title }).collect(),
                        practice,
                    })
                })
                .collect::<Result<Vec<_>>>()?;
            Ok(PlayStyle {
                id: style.id,
                title: style.title,
                tagline: style.tagline,
                description: style.description,
                units,
                structures: structures.clone(),
            })
        })
        .collect()
}

fn shape(text: &str) -> Option<CoachShape> {
    let (squares, brush) = text.split_once(':').unwrap_or((text, "green"));
    match squares.len() {
        2 => Some(CoachShape::circle(squares, brush)),
        4 => CoachShape::arrow(squares, brush),
        _ => None,
    }
}

/// A lesson as a coach script: the steps in order, ending back at the start.
pub fn lesson_script(style: &str, unit: &str, lesson: &str, coach_id: &str) -> Result<CoachScript> {
    let def = file()
        .styles
        .into_iter()
        .find(|s| s.id == style)
        .and_then(|s| s.units.into_iter().find(|u| u.id == unit))
        .and_then(|u| u.lessons.into_iter().find(|l| l.id == lesson))
        .ok_or_else(|| Error::NotFound(format!("no lesson {style}/{unit}/{lesson}")))?;
    let start = position_of(def.line.as_deref(), def.fen.as_deref())?;
    let start_fen = fen_of(&start);
    let mut b = ScriptBuilder::new(&start_fen, None)?;
    let last = def.steps.len().saturating_sub(1);
    for (i, step) in def.steps.iter().enumerate() {
        b.back(step.back as usize);
        for san in &step.moves {
            if !b.play_san(san) {
                return Err(Error::other(format!("{lesson}: {san} isn't legal")));
            }
            b.pause(crate::coach::script::MOVE_PAUSE_MS);
        }
        if let Some(shapes) = &step.shapes {
            b.shapes(shapes.iter().filter_map(|s| shape(s)).collect());
        }
        if let Some(text) = &step.say {
            b.say(
                match i {
                    0 => SayRole::Intro,
                    i if i == last => SayRole::Summary,
                    _ => SayRole::Idea,
                },
                text.clone(),
            );
        }
    }
    b.clear_shapes();
    b.back_to_start();
    Ok(b.finish(format!("style-{style}-{unit}-{lesson}"), coach_id, def.title, start_fen, None))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coach::script::CoachStep;

    #[test]
    fn the_curriculum_is_legal_and_complete() {
        let all = styles().unwrap();
        let positional = all.iter().find(|s| s.id == "positional").unwrap();
        assert!(positional.units.len() >= 10);
        let mut ids = std::collections::HashSet::new();
        for unit in &positional.units {
            assert!(!unit.lessons.is_empty(), "{} has no lesson", unit.id);
            assert!(!unit.practice.is_empty(), "{} has no practice", unit.id);
            for l in &unit.lessons {
                assert!(ids.insert(format!("lesson:{}", l.id)), "duplicate {}", l.id);
                let script = lesson_script("positional", &unit.id, &l.id, "stockfish").unwrap_or_else(|e| panic!("{}: {e}", l.id));
                assert!(script.says().count() >= 3, "{}", l.id);
                // Every shape is a real circle or arrow.
                for s in &script.steps {
                    if let CoachStep::Shapes { shapes } = s {
                        for sh in shapes {
                            assert!(sh.orig.parse::<shakmaty::Square>().is_ok(), "{}: {sh:?}", l.id);
                            assert!(sh.dest.as_deref().is_none_or(|d| d.parse::<shakmaty::Square>().is_ok()), "{}: {sh:?}", l.id);
                        }
                    }
                }
                // The board ends where it began.
                assert_eq!(script.return_fen, script.start_fen);
            }
            for p in &unit.practice {
                assert!(ids.insert(format!("practice:{}", p.id)), "duplicate {}", p.id);
                let pos = parse_fen(&p.fen).unwrap();
                assert!(!pos.is_game_over(), "{}", p.id);
                assert!(p.par > 0 && p.hints.len() >= 2 && p.intro.len() > 40, "{}", p.id);
                assert!(!p.goal_text.is_empty());
            }
        }
        assert!(positional.structures.len() >= 6);
        for s in &positional.structures {
            assert!(s.moves.starts_with("1. "), "{}", s.id);
        }
    }

    /// Every practice position is playable: the learner, to move, has 42 to
    /// 85 % by Stockfish. Needs a UCI engine:
    /// `STOCKFISH=/path/to/stockfish cargo test -- --ignored positional_curriculum_is_sound`.
    #[tokio::test]
    #[ignore]
    async fn positional_curriculum_is_sound() {
        let path = std::env::var("STOCKFISH").expect("set STOCKFISH to a UCI engine");
        let engine = crate::engine::process::Engine::spawn(std::path::Path::new(&path), &[]).await.unwrap();
        for style in styles().unwrap() {
            for unit in style.units {
                for p in unit.practice {
                    let r = engine.search(&format!("position fen {}", p.fen), "go depth 16", |_| {}).await.unwrap();
                    let top = r.top().unwrap();
                    let win = crate::analysis::accuracy::win_percent(top.score, top.wdl).unwrap();
                    assert!((42.0..=85.0).contains(&win), "{}: {win:.0}%", p.id);
                }
            }
        }
    }

    #[test]
    fn a_lesson_plays_moves_takes_them_back_and_speaks_in_order() {
        let script = lesson_script("positional", "outposts", "the-d5-outpost", "stockfish").unwrap();
        let said: Vec<(SayRole, &str)> = script.says().map(|(_, r, t)| (r, t)).collect();
        assert_eq!(said[0].0, SayRole::Intro);
        assert_eq!(said.last().unwrap().0, SayRole::Summary);
        assert!(script.steps.iter().any(|s| matches!(s, CoachStep::Move { san, .. } if san == "Nd5")));
        assert!(script
            .steps
            .iter()
            .any(|s| matches!(s, CoachStep::Shapes { shapes } if shapes.iter().any(|x| x.orig == "d5" && x.brush == "green"))));
        assert!(lesson_script("positional", "outposts", "nope", "stockfish").is_err());
    }
}
