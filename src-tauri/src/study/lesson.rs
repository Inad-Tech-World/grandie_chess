//! A lesson's steps and words for the interactive player: the opponent's
//! moves are played and explained, the learner finds their own moves (with
//! hints), like an interactive lesson on Lichess.
//!
//! The words come from what is known about each move (how often it is
//! played at the learner's level and by masters, the engine's view, what it
//! attacks, where the opening's name changes). With AI on, the coach
//! rewrites them in its own voice, naming only moves of the course.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use shakmaty::{Color, Position};
use specta::Type;

use super::course::{Choice, Course, CourseMove};
use crate::coach::facts::{color_name, eval_words, line_facts, phase};
use crate::coach::narrate::NarrationContext;
use crate::coach::numbered;
use crate::coach::script::{CoachScript, CoachStep, SayRole};
use crate::error::{Error, Result};
use crate::game::openings::OpeningBook;
use crate::game::position::{fen_of, Side};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Alternative {
    pub uci: String,
    pub san: String,
    pub share: Option<f64>,
    /// The lesson that teaches it, when the course does.
    pub lesson: Option<u32>,
    /// What a study's author says about it.
    #[serde(default)]
    pub comment: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LessonStep {
    pub node: u32,
    pub fen_before: String,
    pub last_move_before: Option<String>,
    pub uci: String,
    pub san: String,
    /// The learner plays this move: the lesson waits for it.
    pub by_learner: bool,
    /// Learned in an earlier lesson: played quickly, without a question.
    pub known: bool,
    /// Said before the move (on the learner's turn: the question).
    pub before: Option<String>,
    /// Said after the move.
    pub after: String,
    /// Other course moves here (taught in other lessons) and other moves
    /// strong players choose.
    pub alternatives: Vec<Alternative>,
    /// For the learner's move: a hint in words.
    pub hint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LessonScript {
    pub course_id: i32,
    pub index: u32,
    /// How many lessons the course has.
    pub lessons: u32,
    pub title: String,
    pub side: Side,
    /// The course's start, after the opening's moves.
    pub start_fen: String,
    pub start_last_move: Option<String>,
    /// The opening's moves leading to the start, in SAN.
    pub opening_moves: Vec<String>,
    pub intro: String,
    pub steps: Vec<LessonStep>,
    pub outro: String,
    pub ai_narrated: bool,
    pub notice: Option<String>,
}

fn pct(x: f64) -> String {
    let p = (x * 100.0).round();
    if p < 1.0 {
        "under 1%".into()
    } else {
        format!("{p}%")
    }
}

fn learner_win(course: &Course, white_win: f64) -> f64 {
    if course.learner_color() == Color::White {
        white_win
    } else {
        100.0 - white_win
    }
}

/// "It attacks the knight on c6." for a move that hits pieces.
fn attacks(pos: &shakmaty::Chess, san: &str) -> Option<String> {
    let facts = line_facts(pos, &[san.to_string()]);
    let pieces: Vec<String> =
        facts.first_move_attacks.iter().filter(|p| p.role != "pawn").take(2).map(|p| format!("the {} on {}", p.role, p.square)).collect();
    match pieces.len() {
        0 => None,
        1 => Some(format!("It attacks {}.", pieces[0])),
        _ => Some(format!("It attacks {} and {} at once.", pieces[0], pieces[1])),
    }
}

/// The lesson that teaches the line through `node`, the first one.
fn lesson_of(course: &Course, node: u32) -> Option<u32> {
    course.lessons.iter().position(|l| l.path.contains(&node)).map(|i| i as u32)
}

pub fn build(course: &Course, course_id: i32, index: u32, learned: &[u32]) -> Result<LessonScript> {
    let lesson = course.lessons.get(index as usize).ok_or_else(|| Error::NotFound("That lesson isn't in the course.".into()))?;
    let learner = course.learner_color();
    let opp = color_name(!learner);
    let side_word = color_name(learner);
    let book = OpeningBook::get();
    // Nodes the learner already knows: the lines of lessons learned before.
    let known_nodes: HashSet<u32> = course
        .lessons
        .iter()
        .enumerate()
        .filter(|(i, _)| *i as u32 != index && learned.contains(&(*i as u32)))
        .flat_map(|(_, l)| l.path.iter().copied())
        .collect();

    let start = course.tree.nodes.get(course.start as usize).ok_or_else(|| Error::other("the course has no start"))?;
    let opening_moves: Vec<String> =
        course.tree.path_to(course.start).iter().filter_map(|id| course.tree.nodes[*id as usize].san.clone()).collect();
    let mut steps = Vec::new();
    let mut still_known = true;
    let mut last_eval: Option<&str> = None;
    let mut name_before = book.classify(None, &course.tree.uci_moves_to(course.start)).map(|o| o.name);
    for node in &lesson.path {
        let tree_node = &course.tree.nodes[*node as usize];
        let parent = tree_node.parent.unwrap_or(0);
        let pos = course.tree.position(parent)?;
        let mv: CourseMove = course.move_at(*node).cloned().ok_or_else(|| Error::other("a lesson move without its facts"))?;
        let known = still_known && known_nodes.contains(node);
        still_known = known;
        let label = numbered(&pos, &mv.san);
        let siblings: Vec<Alternative> = course
            .moves_after(parent)
            .into_iter()
            .filter(|m| m.node != *node)
            .map(|m| Alternative {
                uci: m.uci.clone(),
                san: m.san.clone(),
                share: m.club_share.or(m.masters_share),
                lesson: lesson_of(course, m.node),
                comment: None,
            })
            .collect();
        let name_here = book.classify(None, &course.tree.uci_moves_to(*node)).map(|o| o.name);
        let renamed = name_here.as_ref().filter(|n| Some(*n) != name_before.as_ref()).cloned();
        name_before = name_here.or(name_before);

        let mut after = String::new();
        let (before, hint, alternatives);
        if mv.by_learner {
            before = Some("Your move.".to_string());
            hint = Some(match mv.choice {
                Some(Choice::Plan) => format!("Stick to the plan of the {}.", course.name),
                Some(Choice::Masters) => match mv.masters_share {
                    Some(s) => format!("Strong players choose this move in {} of their games.", pct(s)),
                    None => "Look for the move strong players choose.".into(),
                },
                Some(Choice::Club) => "The most common good move at your level.".into(),
                _ => "The engine's choice: look for the most active move.".into(),
            });
            after.push_str(&label);
            after.push_str(match mv.choice {
                Some(Choice::Plan) => " follows the plan of the opening.",
                Some(Choice::Masters) => " is today's main move among strong players.",
                Some(Choice::Club) => " is the most common good move at your level.",
                _ => " is the engine's choice here.",
            });
            if let Some(o) = mv.others.iter().find(|o| o.share >= 0.2) {
                after.push_str(&format!(" Masters also play {} ({}).", o.san, pct(o.share)));
            }
            alternatives = mv
                .others
                .iter()
                .map(|o| Alternative {
                    uci: o.uci.clone(),
                    san: o.san.clone(),
                    share: (o.share > 0.0).then_some(o.share),
                    lesson: None,
                    comment: o.comment.clone(),
                })
                .collect();
        } else {
            before = None;
            hint = None;
            after.push_str(&format!("{opp} plays {label}"));
            match (mv.club_share, mv.masters_share) {
                (Some(c), _) if c > 0.0 => after.push_str(&format!(", the choice of {} of players at your level", pct(c))),
                (_, Some(m)) => after.push_str(&format!(", played in {} of master games", pct(m))),
                _ => {}
            }
            after.push('.');
            for sib in siblings.iter().filter(|s| s.lesson.is_some()).take(2) {
                after.push_str(&format!(
                    " {opp} can also play {}{}: that's lesson {}.",
                    sib.san,
                    sib.share.map(|s| format!(" ({})", pct(s))).unwrap_or_default(),
                    sib.lesson.unwrap_or(0) + 1
                ));
            }
            alternatives = siblings;
        }
        if let Some(name) = renamed {
            after.push_str(&format!(" This is the {name}."));
        }
        // An imported study's author speaks for themselves.
        if let Some(comment) = mv.comment.as_ref().filter(|c| !c.trim().is_empty()) {
            after = comment.trim().to_string();
        }
        if let Some(a) = attacks(&pos, &mv.san) {
            after.push(' ');
            after.push_str(&a);
        }
        if mv.by_learner {
            if let Some(w) = mv.white_win {
                let words = eval_words(learner_win(course, w));
                if last_eval != Some(words) {
                    after.push_str(&format!(" The position is {words} for you."));
                    last_eval = Some(words);
                }
            }
        }
        steps.push(LessonStep {
            node: *node,
            fen_before: fen_of(&pos),
            last_move_before: course.tree.nodes[parent as usize].uci.clone(),
            uci: mv.uci.clone(),
            san: mv.san.clone(),
            by_learner: mv.by_learner,
            known,
            before,
            after,
            alternatives,
            hint,
        });
    }

    // How often the whole line comes up, when that says something (a long
    // line is rarely met move for move).
    let reach = if lesson.reach >= 0.05 { format!(" You'll meet it in about {} of your games.", pct(lesson.reach)) } else { String::new() };
    let intro = if index == 0 {
        format!(
            "This course teaches the {} as {side_word}: {} lines, the ones you'll meet most first. Lesson 1: {}.{reach}",
            course.name,
            course.lessons.len(),
            lesson.title
        )
    } else {
        format!("Lesson {}: {}.{reach}", index + 1, lesson.title)
    };
    let end_eval =
        lesson.path.last().and_then(|n| course.move_at(*n)).and_then(|m| m.white_win).map(|w| eval_words(learner_win(course, w)));
    let outro = format!(
        "That's the end of lesson {}.{} Test yourself on it, or play it out against an opponent at your level.",
        index + 1,
        end_eval.map(|e| format!(" The position is {e} for you.")).unwrap_or_default()
    );
    Ok(LessonScript {
        course_id,
        index,
        lessons: course.lessons.len() as u32,
        title: lesson.title.clone(),
        side: course.side,
        start_fen: start.fen.clone(),
        start_last_move: start.uci.clone(),
        opening_moves,
        intro,
        steps,
        outro,
        ai_narrated: false,
        notice: None,
    })
}

/// The lesson's words as a coach script, for the AI to rewrite.
pub fn as_script(lesson: &LessonScript, course: &Course, coach_id: &str) -> (CoachScript, NarrationContext) {
    let mut steps = vec![CoachStep::Say { id: "intro".into(), role: SayRole::Intro, text: lesson.intro.clone() }];
    let mut allowed: Vec<String> = Vec::new();
    for (k, s) in lesson.steps.iter().enumerate() {
        if let Some(b) = &s.before {
            steps.push(CoachStep::Say { id: format!("b{k}"), role: SayRole::Idea, text: b.clone() });
        }
        steps.push(CoachStep::Say {
            id: format!("a{k}"),
            role: if s.by_learner { SayRole::Better } else { SayRole::Played },
            text: s.after.clone(),
        });
        allowed.push(s.san.clone());
        allowed.extend(s.alternatives.iter().map(|a| a.san.clone()));
    }
    steps.push(CoachStep::Say { id: "outro".into(), role: SayRole::Summary, text: lesson.outro.clone() });
    allowed.extend(course.moves.iter().map(|m| m.san.clone()));
    allowed.sort();
    allowed.dedup();
    let learner = course.learner_color();
    let facts = serde_json::json!({
        "lesson": lesson.title,
        "steps": lesson.steps.iter().map(|s| {
            let mv = course.move_at(s.node);
            serde_json::json!({
                "move": s.san,
                "by": if s.by_learner { "the student" } else { color_name(!learner) },
                "atStudentsLevel": mv.and_then(|m| m.club_share).map(pct),
                "amongMasters": mv.and_then(|m| m.masters_share).map(pct),
                "evaluationForStudent": mv.and_then(|m| m.white_win).map(|w| eval_words(learner_win(course, w))),
            })
        }).collect::<Vec<_>>(),
    });
    let pos = crate::game::position::parse_fen(&lesson.start_fen).ok();
    let script = CoachScript {
        id: format!("lesson-{}-{}", lesson.course_id, lesson.index),
        coach_id: coach_id.to_string(),
        title: lesson.title.clone(),
        start_fen: lesson.start_fen.clone(),
        start_last_move: None,
        return_fen: lesson.start_fen.clone(),
        return_last_move: None,
        steps,
        ai_narrated: false,
        notice: None,
    };
    let ctx = NarrationContext {
        side_to_move: pos.as_ref().map(|p| color_name(p.turn()).to_string()).unwrap_or_default(),
        phase: pos.as_ref().map(|p| phase(p).to_string()).unwrap_or_else(|| "opening".into()),
        opening: Some(course.name.clone()),
        facts,
        allowed_moves: allowed,
        teaching: true,
        student: format!(
            "The student is learning the {} as {}: speak to them as \"you\" about {}'s moves; the other side is {}. Explain the ideas \
             behind the moves the way a coach teaching this opening would, using only the facts given.",
            course.name,
            color_name(learner),
            color_name(learner),
            color_name(!learner)
        ),
    };
    (script, ctx)
}

/// Put the rewritten words back into the lesson.
pub fn apply_words(lesson: &mut LessonScript, script: &CoachScript) {
    let said: std::collections::HashMap<&str, &str> = script.says().map(|(id, _, t)| (id, t)).collect();
    if let Some(t) = said.get("intro") {
        lesson.intro = t.to_string();
    }
    if let Some(t) = said.get("outro") {
        lesson.outro = t.to_string();
    }
    for (k, s) in lesson.steps.iter_mut().enumerate() {
        if let (Some(t), Some(_)) = (said.get(format!("b{k}").as_str()), &s.before) {
            s.before = Some(t.to_string());
        }
        if let Some(t) = said.get(format!("a{k}").as_str()) {
            s.after = t.to_string();
        }
    }
    lesson.ai_narrated = script.ai_narrated;
    lesson.notice = script.notice.clone();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::study::course::{build as build_course, tests::caro_fake, CourseSpec};

    async fn caro() -> Course {
        let spec = CourseSpec {
            name: "Caro-Kann Defence".into(),
            opening_id: Some("caro-kann".into()),
            side: Side::Black,
            root: crate::study::catalog::uci_moves("e4 c6").unwrap(),
            plan: vec![],
            ratings: vec![1600, 1800],
        };
        build_course(&caro_fake(), &spec, 0).await.unwrap()
    }

    #[tokio::test]
    async fn a_lesson_plays_the_opponent_and_asks_for_the_learners_moves() {
        let course = caro().await;
        let lesson = build(&course, 1, 0, &[]).unwrap();
        let moves: Vec<(&str, bool)> = lesson.steps.iter().map(|s| (s.san.as_str(), s.by_learner)).collect();
        assert_eq!(moves, vec![("d4", false), ("d5", true), ("e5", false), ("Bf5", true)]);
        assert_eq!(lesson.opening_moves, vec!["e4", "c6"]);
        assert!(lesson.intro.starts_with("This course teaches the Caro-Kann Defence as Black"), "{}", lesson.intro);
        // The opponent's move: how often it is played, and the other lessons.
        assert!(
            lesson.steps[0].after.starts_with("White plays 2. d4, the choice of 70% of players at your level."),
            "{}",
            lesson.steps[0].after
        );
        assert!(lesson.steps[0].after.contains("White can also play Nc3 (15%): that's lesson"), "{}", lesson.steps[0].after);
        // The learner's move: a question, a hint, then why.
        assert_eq!(lesson.steps[1].before.as_deref(), Some("Your move."));
        assert!(lesson.steps[1].hint.as_deref().unwrap().contains("Strong players choose this move"));
        assert!(lesson.steps[3].after.starts_with("3... Bf5 is today's main move among strong players."), "{}", lesson.steps[3].after);
        assert!(lesson.steps[3].after.contains("Masters also play c5 (20%)"), "{}", lesson.steps[3].after);
        assert!(lesson.steps[2].after.contains("Advance Variation"), "{}", lesson.steps[2].after);
        assert!(lesson.steps.iter().all(|s| !s.known));
    }

    #[tokio::test]
    async fn moves_learned_in_an_earlier_lesson_are_played_quickly() {
        let course = caro().await;
        let second = course.lessons.iter().position(|l| l.path.len() == 4 && l.title != course.lessons[0].title).unwrap() as u32;
        let lesson = build(&course, 1, second, &[0]).unwrap();
        // 2.d4 d5 are lesson 1's moves; the line leaves it at move 3.
        assert!(lesson.steps[0].known && lesson.steps[1].known);
        assert!(!lesson.steps[2].known && !lesson.steps[3].known);
    }

    #[tokio::test]
    async fn the_words_go_to_the_ai_and_come_back() {
        let course = caro().await;
        let mut lesson = build(&course, 1, 0, &[]).unwrap();
        let (mut script, ctx) = as_script(&lesson, &course, "stockfish");
        assert!(ctx.allowed_moves.contains(&"Bf5".to_string()) && ctx.allowed_moves.contains(&"Nc3".to_string()));
        assert!(ctx.student.contains("as Black"));
        script.set_text("a3", "Bf5 develops the bishop before ...e6 locks it in.");
        script.ai_narrated = true;
        apply_words(&mut lesson, &script);
        assert_eq!(lesson.steps[3].after, "Bf5 develops the bishop before ...e6 locks it in.");
        assert!(lesson.ai_narrated);
    }
}
