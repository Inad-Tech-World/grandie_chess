//! The endgame curriculum, from `resources/study/endgames.json`: classic
//! positions with a goal, practised against perfect defence.

use serde::{Deserialize, Serialize};
use specta::Type;

use super::goals::{self, Goal};
use crate::error::{Error, Result};
use crate::game::position::{parse_fen, Side};

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EndgamePosition {
    pub id: String,
    pub title: String,
    pub fen: String,
    /// The goal as written ("mate", "draw in 20", "promote").
    pub goal: String,
    /// A fair number of moves for the goal: within it earns a star.
    pub par: u32,
    pub intro: String,
    pub hints: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EndgameSection {
    pub id: String,
    pub title: String,
    pub positions: Vec<EndgamePosition>,
}

#[derive(Deserialize)]
struct File {
    sections: Vec<EndgameSection>,
}

pub fn sections() -> Vec<EndgameSection> {
    let file: File = serde_json::from_str(include_str!("../../resources/study/endgames.json")).expect("valid endgames.json");
    file.sections
}

pub fn find(id: &str) -> Result<EndgamePosition> {
    sections()
        .into_iter()
        .flat_map(|s| s.positions)
        .find(|p| p.id == id)
        .ok_or_else(|| Error::NotFound(format!("no endgame {id} in the curriculum")))
}

impl EndgamePosition {
    pub fn goal(&self) -> Goal {
        goals::parse(&self.goal).unwrap_or(Goal::Mate)
    }

    /// The learner plays the side to move.
    pub fn side(&self) -> Side {
        match parse_fen(&self.fen).map(|p| shakmaty::Position::turn(&p)) {
            Ok(shakmaty::Color::Black) => Side::Black,
            _ => Side::White,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_position_is_legal_with_a_goal_and_hints() {
        let all: Vec<EndgamePosition> = sections().into_iter().flat_map(|s| s.positions).collect();
        assert!(all.len() >= 18);
        let mut ids = std::collections::HashSet::new();
        for p in &all {
            assert!(ids.insert(p.id.clone()), "duplicate {}", p.id);
            let pos = parse_fen(&p.fen).unwrap_or_else(|e| panic!("{}: {e}", p.id));
            assert!(!shakmaty::Position::is_game_over(&pos), "{}", p.id);
            assert!(goals::parse(&p.goal).is_some(), "{}: goal {}", p.id, p.goal);
            assert!(p.par > 0 && p.hints.len() >= 2 && p.intro.len() > 40, "{}", p.id);
        }
        assert_eq!(find("lucena").unwrap().side(), Side::White);
        assert_eq!(find("philidor").unwrap().side(), Side::Black);
    }

    /// The tablebase agrees with every goal: winning goals are wins for the
    /// learner, drawing goals are draws. Needs the network:
    /// `cargo test -- --ignored endgames_match_the_tablebase`.
    #[tokio::test]
    #[ignore]
    async fn endgames_match_the_tablebase() {
        let client = crate::net::download::http_client();
        for p in sections().into_iter().flat_map(|s| s.positions) {
            let pos = parse_fen(&p.fen).unwrap();
            if !crate::net::tablebase::covers(&pos) {
                continue;
            }
            let (tb, _) = crate::net::tablebase::probe(&client, &p.fen).await.unwrap();
            let want = match p.goal() {
                Goal::DrawIn { .. } | Goal::Equalize { .. } => 0,
                _ => 1,
            };
            assert_eq!(tb.category.score(), Some(want), "{}: {:?}", p.id, tb.category);
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }
    }
}
