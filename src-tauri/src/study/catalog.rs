//! The openings offered in Study, from `resources/study/openings.json`.

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::error::{Error, Result};
use crate::game::position::{parse_san, uci_of, Side, START_FEN};

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CatalogOpening {
    pub id: String,
    pub group: String,
    /// The side the learner plays.
    pub side: Side,
    pub name: String,
    /// SAN moves from the initial position to the course's start.
    pub moves: String,
    /// Moves the learner prefers whenever they're legal and sound (system
    /// openings such as the London).
    #[serde(default)]
    pub plan: Vec<String>,
    pub summary: String,
}

#[derive(Deserialize)]
struct CatalogFile {
    openings: Vec<CatalogOpening>,
}

pub fn openings() -> Vec<CatalogOpening> {
    let file: CatalogFile = serde_json::from_str(include_str!("../../resources/study/openings.json")).expect("valid openings.json");
    file.openings
}

pub fn find(id: &str) -> Result<CatalogOpening> {
    openings().into_iter().find(|o| o.id == id).ok_or_else(|| Error::NotFound(format!("no opening {id} in the catalogue")))
}

/// The opening's moves in UCI, from the initial position.
pub fn uci_moves(sans: &str) -> Result<Vec<String>> {
    let mut pos = crate::game::position::parse_fen(START_FEN)?;
    let mut out = Vec::new();
    for san in sans.split_whitespace() {
        let m = parse_san(&pos, san)?;
        out.push(uci_of(m));
        shakmaty::Position::play_unchecked(&mut pos, m);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_opening_is_legal_and_named() {
        let all = openings();
        assert!(all.len() >= 35);
        let mut ids = std::collections::HashSet::new();
        for o in &all {
            assert!(ids.insert(o.id.clone()), "duplicate id {}", o.id);
            let ucis = uci_moves(&o.moves).unwrap_or_else(|e| panic!("{}: {e}", o.id));
            // The learner's side is the one to move after the opening's
            // moves (they choose the next move), or the opponent's reply
            // comes first.
            assert!(!ucis.is_empty(), "{}", o.id);
            let named = crate::game::openings::OpeningBook::get().classify(None, &ucis);
            assert!(named.is_some(), "{} has no opening name", o.id);
        }
    }
}
