//! The Lichess tablebase: perfect play in endgames of up to seven pieces
//! (Syzygy tables). No token is needed.
//! https://lichess.org/api#tag/Tablebase

use serde::{Deserialize, Serialize};
use shakmaty::{Chess, Position};
use specta::Type;

use crate::error::{Error, Result};

const BASE: &str = "https://tablebase.lichess.ovh/standard";

/// Positions with more pieces than this aren't in the tables.
pub const MAX_PIECES: usize = 7;

/// A position's result with perfect play, for the side to move.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "kebab-case")]
pub enum Category {
    Win,
    SyzygyWin,
    MaybeWin,
    /// A win only without the fifty-move rule: a draw in practice.
    CursedWin,
    Draw,
    /// A loss only without the fifty-move rule: a draw in practice.
    BlessedLoss,
    MaybeLoss,
    SyzygyLoss,
    Loss,
    #[serde(other)]
    Unknown,
}

impl Category {
    /// 1 won, 0 drawn, -1 lost for the side to move; `None` if unknown.
    pub fn score(self) -> Option<i8> {
        match self {
            Category::Win | Category::SyzygyWin | Category::MaybeWin => Some(1),
            Category::CursedWin | Category::Draw | Category::BlessedLoss => Some(0),
            Category::MaybeLoss | Category::SyzygyLoss | Category::Loss => Some(-1),
            Category::Unknown => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TbMove {
    pub uci: String,
    pub san: String,
    /// The result for the side to move *after* this move (the opponent).
    pub category: Category,
    pub dtz: Option<i32>,
    pub dtm: Option<i32>,
    #[serde(default)]
    pub checkmate: bool,
    #[serde(default)]
    pub stalemate: bool,
    #[serde(default)]
    pub zeroing: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TbPosition {
    pub category: Category,
    pub dtz: Option<i32>,
    pub dtm: Option<i32>,
    #[serde(default)]
    pub checkmate: bool,
    #[serde(default)]
    pub stalemate: bool,
    #[serde(default, alias = "insufficient_material")]
    pub insufficient_material: bool,
    /// The legal moves, best first for the side to move.
    pub moves: Vec<TbMove>,
}

#[derive(Deserialize)]
struct Mainline {
    mainline: Vec<MainlineMove>,
}

#[derive(Deserialize)]
struct MainlineMove {
    uci: String,
    san: String,
}

/// Whether the tables cover `pos`: few enough pieces, and no castling left.
pub fn covers(pos: &Chess) -> bool {
    pos.board().occupied().count() <= MAX_PIECES && pos.castles().castling_rights().is_empty()
}

/// Lichess writes castling as king-takes-rook (e1h1); the app uses e1g1.
fn normalise_castling(uci: &str, san: &str) -> String {
    match (uci, san.trim_end_matches(['+', '#'])) {
        ("e1h1", "O-O") => "e1g1".into(),
        ("e1a1", "O-O-O") => "e1c1".into(),
        ("e8h8", "O-O") => "e8g8".into(),
        ("e8a8", "O-O-O") => "e8c8".into(),
        _ => uci.to_string(),
    }
}

fn url(path: &str, fen: &str) -> Result<reqwest::Url> {
    reqwest::Url::parse_with_params(&format!("{BASE}{path}"), &[("fen", fen.replace(' ', "_"))])
        .map_err(|e| Error::other(format!("bad tablebase URL: {e}")))
}

/// Parse a probe answer (also used for cached answers).
pub fn parse(json: &str) -> Result<TbPosition> {
    let mut position: TbPosition = serde_json::from_str(json)?;
    for m in &mut position.moves {
        m.uci = normalise_castling(&m.uci, &m.san);
    }
    Ok(position)
}

/// The tablebase's view of `fen`: its result and every move's. Returns the
/// raw answer too, for caching.
pub async fn probe(client: &reqwest::Client, fen: &str) -> Result<(TbPosition, String)> {
    let response = client.get(url("", fen)?).send().await?;
    if response.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return Err(Error::other("The endgame tablebase is busy; wait a minute and try again."));
    }
    let text = response.error_for_status()?.text().await?;
    Ok((parse(&text)?, text))
}

/// The best line from `fen` (to mate or to the next capture or pawn move),
/// as (uci, san) pairs.
pub async fn mainline(client: &reqwest::Client, fen: &str) -> Result<Vec<(String, String)>> {
    let response = client.get(url("/mainline", fen)?).send().await?;
    let line: Mainline = response.error_for_status()?.json().await?;
    Ok(line.mainline.into_iter().map(|m| (normalise_castling(&m.uci, &m.san), m.san)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::position::parse_fen;

    #[test]
    fn an_answer_is_read_with_castling_in_the_apps_notation() {
        let json = r#"{"checkmate":false,"stalemate":false,"insufficient_material":false,"dtz":null,"dtm":null,"category":"win",
            "moves":[{"uci":"a1a4","san":"Ra4","zeroing":false,"checkmate":false,"stalemate":false,"dtz":-20,"dtm":-20,"category":"loss"},
                     {"uci":"e1a1","san":"O-O-O","zeroing":false,"checkmate":false,"stalemate":false,"dtz":-30,"dtm":-30,"category":"loss"},
                     {"uci":"a1e1","san":"Re1+","category":"something-new"}]}"#;
        let p = parse(json).unwrap();
        assert_eq!(p.category, Category::Win);
        assert_eq!(p.moves[0].dtz, Some(-20));
        assert_eq!(p.moves[1].uci, "e1c1");
        assert_eq!(p.moves[2].category, Category::Unknown);
        assert_eq!(Category::CursedWin.score(), Some(0));
        assert_eq!(Category::Loss.score(), Some(-1));
    }

    #[test]
    fn the_tables_cover_small_endgames_without_castling() {
        assert!(covers(&parse_fen("8/8/8/8/8/4k3/8/R3K3 w - - 0 1").unwrap()));
        assert!(!covers(&parse_fen("8/8/8/8/8/4k3/8/R3K3 w Q - 0 1").unwrap()));
        assert!(!covers(&parse_fen(crate::game::position::START_FEN).unwrap()));
    }
}
