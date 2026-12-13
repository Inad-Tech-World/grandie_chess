//! Lichess studies imported by link, at the user's request (studies aren't
//! bundled: their content belongs to their authors). A chapter becomes a
//! lesson: the author's comments are the coach's words, and variations at the
//! learner's moves explain wrong tries, like Lichess's interactive lessons. A
//! chapter with a goal in its `Termination` tag ("mate in 2", "draw in 20")
//! becomes a practice position.

use std::collections::HashMap;

use shakmaty::{Color, Position};

use super::course::{Course, CourseMove, Lesson, OtherMove, PracticePosition, COURSE_VERSION};
use super::goals;
use crate::error::{Error, Result};
use crate::game::position::{parse_fen, Side, START_FEN};
use crate::game::tree::GameTree;

/// The study's id from a link ("https://lichess.org/study/AbCdEfGh/IjKl"),
/// or the id itself.
pub fn study_id(input: &str) -> Option<String> {
    let t = input.trim().trim_end_matches('/');
    let id = match t.find("/study/") {
        Some(i) => t[i + "/study/".len()..].split(['/', '?', '#']).next().unwrap_or(""),
        None => t,
    };
    (id.len() == 8 && id.chars().all(|c| c.is_ascii_alphanumeric())).then(|| id.to_string())
}

/// The study as PGN (public studies need no token).
pub async fn fetch(client: &reqwest::Client, id: &str) -> Result<String> {
    let url = format!("https://lichess.org/api/study/{id}.pgn?comments=true&variations=true&orientation=true&clocks=false");
    let response = client.get(url).send().await?;
    match response.status() {
        reqwest::StatusCode::NOT_FOUND | reqwest::StatusCode::FORBIDDEN | reqwest::StatusCode::UNAUTHORIZED => {
            Err(Error::NotFound("That study wasn't found, or it isn't public.".into()))
        }
        reqwest::StatusCode::TOO_MANY_REQUESTS => Err(Error::other("Lichess is busy; wait a minute and try again.")),
        _ => Ok(response.error_for_status()?.text().await?),
    }
}

/// A comment without Lichess's drawing commands ("[%cal Ge2e4]").
fn clean(comment: &str) -> String {
    let mut out = String::new();
    let mut rest = comment;
    while let Some(i) = rest.find("[%") {
        out.push_str(&rest[..i]);
        match rest[i..].find(']') {
            Some(j) => rest = &rest[i + j + 1..],
            None => {
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn side_of(tree: &GameTree, fallback: Color) -> Side {
    match tree.header("Orientation").map(str::to_lowercase).as_deref() {
        Some("black") => Side::Black,
        Some("white") => Side::White,
        _ if fallback == Color::Black => Side::Black,
        _ => Side::White,
    }
}

/// Courses from a study's PGN: one per starting position used by its
/// lessons (most studies have one), with the practice chapters attached to
/// the first.
pub fn courses_from_pgn(pgn: &str, url: &str, now: i64) -> Result<Vec<Course>> {
    let parsed = crate::game::pgn::parse_pgn(pgn);
    if parsed.games.is_empty() {
        return Err(Error::other("That study has no chapters the app can read."));
    }
    let study_name = parsed.games[0].header("StudyName").or_else(|| parsed.games[0].header("Event")).unwrap_or("Lichess study").to_string();
    let mut practice = Vec::new();
    let mut groups: Vec<(String, Side, Vec<&GameTree>)> = Vec::new();
    for tree in &parsed.games {
        let root = parse_fen(&tree.nodes[0].fen)?;
        let title = tree.header("ChapterName").unwrap_or("Chapter").to_string();
        if let Some(goal) = tree.header("Termination").filter(|t| goals::parse(t).is_some()) {
            practice.push(PracticePosition {
                title,
                fen: tree.nodes[0].fen.clone(),
                goal: goal.to_string(),
                side: side_of(tree, root.turn()),
                intro: tree.nodes[0].comment.as_deref().map(clean).filter(|c| !c.is_empty()),
            });
            continue;
        }
        if tree.nodes.len() < 2 {
            continue;
        }
        let fen = tree.nodes[0].fen.clone();
        let side = side_of(tree, Color::White);
        match groups.iter_mut().find(|(f, s, _)| *f == fen && *s == side) {
            Some((_, _, list)) => list.push(tree),
            None => groups.push((fen, side, vec![tree])),
        }
    }
    let mut courses = Vec::new();
    for (k, (fen, side, chapters)) in groups.into_iter().enumerate() {
        let learner = if side == Side::White { Color::White } else { Color::Black };
        let mut tree = GameTree::new(if fen == START_FEN { None } else { Some(fen.as_str()) })?;
        let mut moves: HashMap<u32, CourseMove> = HashMap::new();
        let mut lessons = Vec::new();
        for chapter in chapters {
            let mut ids = Vec::new();
            let mut at_course = 0;
            let mut at_chapter = 0usize;
            while let Some(&next) = chapter.nodes[at_chapter].children.first() {
                let node = &chapter.nodes[next as usize];
                let Some(uci) = node.uci.clone() else { break };
                let mover = parse_fen(&chapter.nodes[at_chapter].fen)?.turn();
                let id = tree.add_move(at_course, &uci)?;
                // Variations at a learner's move: tries the author explains.
                let others: Vec<OtherMove> = chapter.nodes[at_chapter]
                    .children
                    .iter()
                    .skip(1)
                    .filter_map(|c| {
                        let v = &chapter.nodes[*c as usize];
                        Some(OtherMove {
                            uci: v.uci.clone()?,
                            san: v.san.clone()?,
                            share: 0.0,
                            comment: v.comment.as_deref().map(clean).filter(|c| !c.is_empty()),
                        })
                    })
                    .collect();
                let entry = moves.entry(id).or_insert_with(|| CourseMove {
                    node: id,
                    uci: uci.clone(),
                    san: node.san.clone().unwrap_or_default(),
                    by_learner: mover == learner,
                    club_share: None,
                    club_games: 0,
                    masters_share: None,
                    masters_games: 0,
                    white_win: None,
                    choice: None,
                    others: vec![],
                    comment: None,
                });
                if entry.comment.is_none() {
                    entry.comment = node.comment.as_deref().map(clean).filter(|c| !c.is_empty());
                }
                for o in others {
                    if !entry.others.iter().any(|x| x.uci == o.uci) {
                        entry.others.push(o);
                    }
                }
                ids.push(id);
                at_course = id;
                at_chapter = next as usize;
            }
            if !ids.is_empty() {
                lessons.push(Lesson { title: chapter.header("ChapterName").unwrap_or("Chapter").to_string(), path: ids, reach: 0.0 });
            }
        }
        let mut moves: Vec<CourseMove> = moves.into_values().collect();
        moves.sort_by_key(|m| m.node);
        courses.push(Course {
            version: COURSE_VERSION,
            name: if k == 0 { study_name.clone() } else { format!("{study_name} ({})", k + 1) },
            opening_id: None,
            side,
            tree,
            start: 0,
            moves,
            lessons,
            ratings: vec![],
            since: 0,
            built_at: now,
            practice: if k == 0 { std::mem::take(&mut practice) } else { vec![] },
            source_url: Some(url.to_string()),
        });
    }
    if courses.is_empty() && !practice.is_empty() {
        // A study of practice positions only.
        courses.push(Course {
            version: COURSE_VERSION,
            name: study_name,
            opening_id: None,
            side: practice[0].side,
            tree: GameTree::new(None)?,
            start: 0,
            moves: vec![],
            lessons: vec![],
            ratings: vec![],
            since: 0,
            built_at: now,
            practice,
            source_url: Some(url.to_string()),
        });
    }
    if courses.is_empty() {
        return Err(Error::other("That study has no lessons or practice positions."));
    }
    Ok(courses)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_and_ids_are_understood() {
        assert_eq!(study_id("https://lichess.org/study/pqUSUw8Y").as_deref(), Some("pqUSUw8Y"));
        assert_eq!(study_id("https://lichess.org/study/pqUSUw8Y/AbCd1234?x=1").as_deref(), Some("pqUSUw8Y"));
        assert_eq!(study_id(" pqUSUw8Y ").as_deref(), Some("pqUSUw8Y"));
        assert_eq!(study_id("https://lichess.org/abc"), None);
    }

    const STUDY: &str = r#"[Event "Italian lessons: Main line"]
[StudyName "Italian lessons"]
[ChapterName "Main line"]
[Orientation "white"]
[Site "https://lichess.org/study/aaaaaaaa/bbbbbbbb"]

1. e4 { The centre. [%csl Ge4] } e5 2. Nf3 (2. Qh5 { Too early: the queen gets chased. }) 2... Nc6 3. Bc4 { Aiming at f7. } *

[Event "Italian lessons: Mate in one"]
[StudyName "Italian lessons"]
[ChapterName "Mate in one"]
[FEN "k7/3Q4/1K6/8/8/8/8/8 w - - 0 1"]
[SetUp "1"]
[Termination "mate in 1"]
[Orientation "white"]

{ Find the mate. } *
"#;

    #[test]
    fn chapters_become_lessons_and_goals_practice() {
        let courses = courses_from_pgn(STUDY, "https://lichess.org/study/aaaaaaaa", 0).unwrap();
        assert_eq!(courses.len(), 1);
        let c = &courses[0];
        assert_eq!((c.name.as_str(), c.side), ("Italian lessons", Side::White));
        assert_eq!(c.lessons.len(), 1);
        assert_eq!(c.lessons[0].title, "Main line");
        let e4 = c.moves.iter().find(|m| m.san == "e4").unwrap();
        assert!(e4.by_learner);
        assert_eq!(e4.comment.as_deref(), Some("The centre."));
        let nf3 = c.moves.iter().find(|m| m.san == "Nf3").unwrap();
        assert_eq!(nf3.others[0].san, "Qh5");
        assert_eq!(nf3.others[0].comment.as_deref(), Some("Too early: the queen gets chased."));
        assert!(!c.moves.iter().find(|m| m.san == "e5").unwrap().by_learner);
        assert_eq!(c.practice.len(), 1);
        assert_eq!((c.practice[0].goal.as_str(), c.practice[0].intro.as_deref()), ("mate in 1", Some("Find the mate.")));
        // The lesson reads the author's words.
        let lesson = crate::study::lesson::build(c, 1, 0, &[]).unwrap();
        assert_eq!(lesson.steps[0].after, "The centre.");
        assert_eq!(lesson.steps[2].alternatives[0].comment.as_deref(), Some("Too early: the queen gets chased."));
    }
}
