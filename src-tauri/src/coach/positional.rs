//! Positional facts, worked out by the rules like [`super::facts`]: pawn
//! weaknesses, outposts, open files, good and bad bishops, space and piece
//! activity. The positional coach builds its words and board shapes on these
//! (and the engine judges the moves), so it never invents a plan the board
//! doesn't show.

use serde::Serialize;
use shakmaty::{attacks, Bitboard, Chess, Color, File, Move, Piece, Position, Rank, Role, Square};

use super::facts::{color_name, role_name};
use super::script::CoachShape;

/// The rank of `sq` counted from `color`'s side, 0 (own back rank) to 7.
fn rel_rank(sq: Square, color: Color) -> u32 {
    let r = sq.rank().to_u32();
    if color == Color::White {
        r
    } else {
        7 - r
    }
}

fn file_bb(file: File) -> Bitboard {
    Bitboard::from_file(file)
}

/// The files next to `file`.
fn adjacent_files(file: File) -> Bitboard {
    let mut bb = Bitboard::EMPTY;
    for d in [-1, 1] {
        if let Some(f) = file.offset(d) {
            bb |= file_bb(f);
        }
    }
    bb
}

/// Squares strictly in front of `sq` from `color`'s side, on the files in `files`.
fn ahead(sq: Square, color: Color, files: Bitboard) -> Bitboard {
    let mut out = Bitboard::EMPTY;
    for s in files {
        if (color == Color::White && s.rank() > sq.rank()) || (color == Color::Black && s.rank() < sq.rank()) {
            out.add(s);
        }
    }
    out
}

/// Squares behind or level with `sq` from `color`'s side, on `files`.
fn behind_or_level(sq: Square, color: Color, files: Bitboard) -> Bitboard {
    let mut out = Bitboard::EMPTY;
    for s in files {
        if (color == Color::White && s.rank() <= sq.rank()) || (color == Color::Black && s.rank() >= sq.rank()) {
            out.add(s);
        }
    }
    out
}

fn pawns_of(pos: &Chess, color: Color) -> Bitboard {
    pos.board().by_piece(Piece { color, role: Role::Pawn })
}

/// Every square `color`'s pawns attack.
fn pawn_attacks_of(pos: &Chess, color: Color) -> Bitboard {
    let mut bb = Bitboard::EMPTY;
    for sq in pawns_of(pos, color) {
        bb |= attacks::pawn_attacks(color, sq);
    }
    bb
}

fn forward(sq: Square, color: Color) -> Option<Square> {
    sq.offset(if color == Color::White { 8 } else { -8 })
}

fn file_name(file: File) -> String {
    format!("{}-file", file.char())
}

fn names<S: serde::Serializer>(squares: &[Square], s: S) -> Result<S::Ok, S::Error> {
    s.collect_seq(squares.iter().map(|q| q.to_string()))
}

fn name<S: serde::Serializer>(square: &Option<Square>, s: S) -> Result<S::Ok, S::Error> {
    match square {
        Some(q) => s.serialize_some(&q.to_string()),
        None => s.serialize_none(),
    }
}

fn pair<S: serde::Serializer>(squares: &Option<(Square, Square)>, s: S) -> Result<S::Ok, S::Error> {
    match squares {
        Some((a, b)) => s.serialize_some(&[a.to_string(), b.to_string()]),
        None => s.serialize_none(),
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PawnFacts {
    #[serde(serialize_with = "names")]
    pub isolated: Vec<Square>,
    /// The front pawns of doubled (or tripled) pawns.
    #[serde(serialize_with = "names")]
    pub doubled: Vec<Square>,
    #[serde(serialize_with = "names")]
    pub backward: Vec<Square>,
    #[serde(serialize_with = "names")]
    pub passed: Vec<Square>,
    pub islands: u32,
    /// An isolated d-pawn (the "IQP").
    #[serde(serialize_with = "name")]
    pub isolated_queen_pawn: Option<Square>,
    /// Pawns side by side on the c- and d-files with no pawns beside them.
    #[serde(serialize_with = "pair")]
    pub hanging: Option<(Square, Square)>,
}

pub fn pawn_facts(pos: &Chess, color: Color) -> PawnFacts {
    let own = pawns_of(pos, color);
    let enemy = pawns_of(pos, !color);
    let enemy_attacks = pawn_attacks_of(pos, !color);
    let mut f = PawnFacts::default();
    for sq in own {
        let file = sq.file();
        let neighbours = adjacent_files(file);
        let isolated = (own & neighbours).is_empty();
        if isolated {
            f.isolated.push(sq);
        }
        // Another own pawn behind it on the same file: this one is the front of a doubled pair.
        if (own & file_bb(file) & behind_or_level(sq, color, file_bb(file))).count() > 1 {
            f.doubled.push(sq);
        }
        if (enemy & ahead(sq, color, file_bb(file) | neighbours)).is_empty() {
            f.passed.push(sq);
        }
        // Backward: no own pawn beside or behind it that could ever support
        // it, and the square in front is controlled by an enemy pawn.
        if !isolated && (own & behind_or_level(sq, color, neighbours)).is_empty() {
            if let Some(front) = forward(sq, color) {
                if enemy_attacks.contains(front) {
                    f.backward.push(sq);
                }
            }
        }
    }
    let mut in_island = false;
    for file in File::ALL {
        let has = !(own & file_bb(file)).is_empty();
        if has && !in_island {
            f.islands += 1;
        }
        in_island = has;
    }
    f.isolated_queen_pawn = f.isolated.iter().copied().find(|s| s.file() == File::D);
    let on = |file: File| (own & file_bb(file)).first();
    if let (Some(c), Some(d)) = (on(File::C), on(File::D)) {
        if c.rank() == d.rank()
            && (own & (file_bb(File::B) | file_bb(File::E))).is_empty()
            && (own & (file_bb(File::C) | file_bb(File::D))).count() == 2
        {
            f.hanging = Some((c, d));
        }
    }
    f
}

/// Outposts for `color`: squares in the enemy half (4th to 6th rank from
/// `color`'s side) that a pawn of `color` defends and no enemy pawn can ever
/// attack. Squares with a pawn on them don't count.
pub fn outposts(pos: &Chess, color: Color) -> Bitboard {
    let own = pawns_of(pos, color);
    let enemy = pawns_of(pos, !color);
    let pawns = own | enemy;
    let mut out = Bitboard::EMPTY;
    for sq in Square::ALL {
        let r = rel_rank(sq, color);
        if !(3..=5).contains(&r) || pawns.contains(sq) {
            continue;
        }
        // Defended by an own pawn: an own pawn stands where an enemy pawn on `sq` would attack.
        if (attacks::pawn_attacks(!color, sq) & own).is_empty() {
            continue;
        }
        if (enemy & ahead(sq, color, adjacent_files(sq.file()))).is_empty() {
            out.add(sq);
        }
    }
    out
}

/// Files without pawns.
pub fn open_files(pos: &Chess) -> Vec<File> {
    let pawns = pos.board().pawns();
    File::ALL.into_iter().filter(|f| (pawns & file_bb(*f)).is_empty()).collect()
}

/// Files with only the opponent's pawns: half-open for `color`.
pub fn half_open_files(pos: &Chess, color: Color) -> Vec<File> {
    let own = pawns_of(pos, color);
    let enemy = pawns_of(pos, !color);
    File::ALL.into_iter().filter(|f| (own & file_bb(*f)).is_empty() && !(enemy & file_bb(*f)).is_empty()).collect()
}

fn bishops_of(pos: &Chess, color: Color) -> Bitboard {
    pos.board().by_piece(Piece { color, role: Role::Bishop })
}

pub fn bishop_pair(pos: &Chess, color: Color) -> bool {
    let b = bishops_of(pos, color);
    !(b & Bitboard::LIGHT_SQUARES).is_empty() && !(b & Bitboard::DARK_SQUARES).is_empty()
}

/// Bishops hemmed in by their own pawns: at least two of `color`'s pawns
/// fixed (blocked by an enemy pawn) on the bishop's colour, and most of its
/// pawns on that colour.
pub fn bad_bishops(pos: &Chess, color: Color) -> Vec<Square> {
    let own = pawns_of(pos, color);
    let enemy = pawns_of(pos, !color);
    let mut out = Vec::new();
    for b in bishops_of(pos, color) {
        let complex = if b.is_light() { Bitboard::LIGHT_SQUARES } else { Bitboard::DARK_SQUARES };
        let same = own & complex;
        let fixed = same.into_iter().filter(|p| forward(*p, color).is_some_and(|f| enemy.contains(f))).count();
        if fixed >= 2 && same.count() * 2 > own.count() {
            out.push(b);
        }
    }
    out
}

/// The squares a piece can go to that its own pieces don't block and enemy
/// pawns don't attack.
pub fn mobility(pos: &Chess, sq: Square) -> u32 {
    let board = pos.board();
    let Some(piece) = board.piece_at(sq) else { return 0 };
    if matches!(piece.role, Role::Pawn | Role::King) {
        return 0;
    }
    let reach = attacks::attacks(sq, piece, board.occupied());
    (reach & !board.by_color(piece.color) & !pawn_attacks_of(pos, !piece.color)).count() as u32
}

/// The least active knight or bishop, when it is really poor (two safe
/// squares or fewer).
pub fn worst_piece(pos: &Chess, color: Color) -> Option<(Square, Role, u32)> {
    let board = pos.board();
    (board.by_color(color) & (board.by_role(Role::Knight) | board.by_role(Role::Bishop)))
        .into_iter()
        .map(|sq| (sq, board.piece_at(sq).map_or(Role::Knight, |p| p.role), mobility(pos, sq)))
        .filter(|(_, _, m)| *m <= 2)
        .min_by_key(|(_, _, m)| *m)
}

/// Squares in the enemy half `color`'s pawns control: a simple measure of space.
pub fn space(pos: &Chess, color: Color) -> u32 {
    pawn_attacks_of(pos, color).into_iter().filter(|s| rel_rank(*s, color) >= 4).count() as u32
}

/// Own pawns on the king's file and the files beside it, on the 2nd and 3rd
/// rank, when the king has castled (or walked) to a wing. `None` for a king
/// in the centre.
pub fn king_shelter(pos: &Chess, color: Color) -> Option<u32> {
    let king = pos.board().king_of(color)?;
    if rel_rank(king, color) > 1 || matches!(king.file(), File::D | File::E) {
        return None;
    }
    let files = file_bb(king.file()) | adjacent_files(king.file());
    Some(pawns_of(pos, color).into_iter().filter(|p| files.contains(*p) && (1..=2).contains(&rel_rank(*p, color))).count() as u32)
}

/// One side's positional picture.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SideFacts {
    pub color: &'static str,
    pub pawns: PawnFacts,
    /// Outpost squares, and which of them a knight or bishop already holds.
    pub outposts: Vec<String>,
    pub pieces_on_outposts: Vec<String>,
    pub half_open_files: Vec<String>,
    pub rooks_on_open_files: Vec<String>,
    pub rooks_on_seventh: Vec<String>,
    pub bishop_pair: bool,
    pub bad_bishops: Vec<String>,
    pub worst_piece: Option<String>,
    pub space: u32,
    pub king_shelter_pawns: Option<u32>,
}

pub fn side_facts(pos: &Chess, color: Color) -> SideFacts {
    let board = pos.board();
    let posts = outposts(pos, color);
    let minors = board.by_color(color) & (board.by_role(Role::Knight) | board.by_role(Role::Bishop));
    let open = open_files(pos);
    let half = half_open_files(pos, color);
    let rooks = board.by_piece(Piece { color, role: Role::Rook });
    SideFacts {
        color: if color == Color::White { "white" } else { "black" },
        pawns: pawn_facts(pos, color),
        outposts: posts.into_iter().map(|s| s.to_string()).collect(),
        pieces_on_outposts: (posts & minors).into_iter().map(|s| describe_at(pos, s)).collect(),
        half_open_files: half.iter().map(|f| file_name(*f)).collect(),
        rooks_on_open_files: rooks
            .into_iter()
            .filter(|r| open.contains(&r.file()) || half.contains(&r.file()))
            .map(|s| s.to_string())
            .collect(),
        rooks_on_seventh: rooks.into_iter().filter(|r| rel_rank(*r, color) == 6).map(|s| s.to_string()).collect(),
        bishop_pair: bishop_pair(pos, color),
        bad_bishops: bad_bishops(pos, color).into_iter().map(|s| s.to_string()).collect(),
        worst_piece: worst_piece(pos, color).map(|(s, r, _)| format!("{} on {s}", role_name(r))),
        space: space(pos, color),
        king_shelter_pawns: king_shelter(pos, color),
    }
}

fn describe_at(pos: &Chess, sq: Square) -> String {
    pos.board().piece_at(sq).map(|p| format!("{} on {sq}", role_name(p.role))).unwrap_or_else(|| sq.to_string())
}

/// Both sides' positional pictures, for the narration's facts.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Picture {
    pub white: SideFacts,
    pub black: SideFacts,
    pub open_files: Vec<String>,
}

pub fn picture(pos: &Chess) -> Picture {
    Picture {
        white: side_facts(pos, Color::White),
        black: side_facts(pos, Color::Black),
        open_files: open_files(pos).into_iter().map(file_name).collect(),
    }
}

// ---- what a move changes ----

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Weakness {
    Isolated,
    Doubled,
    Backward,
}

impl Weakness {
    fn words(self) -> &'static str {
        match self {
            Weakness::Isolated => "an isolated pawn",
            Weakness::Doubled => "doubled pawns",
            Weakness::Backward => "a backward pawn",
        }
    }
}

/// A positional change a move makes, from the mover's point of view.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Change {
    /// The mover's own pawns got weaker.
    #[serde(rename_all = "camelCase")]
    CreatedWeakness {
        weakness: Weakness,
        square: String,
    },
    /// The opponent's pawns got weaker.
    #[serde(rename_all = "camelCase")]
    InflictedWeakness {
        weakness: Weakness,
        square: String,
    },
    #[serde(rename_all = "camelCase")]
    OutpostTaken {
        role: &'static str,
        square: String,
    },
    /// A pawn move left a square the opponent can use for good.
    #[serde(rename_all = "camelCase")]
    OutpostConceded {
        square: String,
    },
    BishopPairGiven,
    BishopPairWon,
    #[serde(rename_all = "camelCase")]
    BadBishopTraded {
        square: String,
    },
    #[serde(rename_all = "camelCase")]
    BishopHemmedIn {
        square: String,
    },
    #[serde(rename_all = "camelCase")]
    RookOpenFile {
        square: String,
        file: String,
    },
    #[serde(rename_all = "camelCase")]
    RookSeventh {
        square: String,
    },
    #[serde(rename_all = "camelCase")]
    PieceImproved {
        role: &'static str,
        from: String,
        to: String,
        before: u32,
        after: u32,
    },
    #[serde(rename_all = "camelCase")]
    PassedPawn {
        square: String,
    },
    #[serde(rename_all = "camelCase")]
    KingShelterLoosened {
        square: String,
    },
    #[serde(rename_all = "camelCase")]
    SpaceGained {
        before: u32,
        after: u32,
    },
}

impl Change {
    /// Good for the mover.
    pub fn good(&self) -> bool {
        !matches!(
            self,
            Change::CreatedWeakness { .. }
                | Change::OutpostConceded { .. }
                | Change::BishopPairGiven
                | Change::BishopHemmedIn { .. }
                | Change::KingShelterLoosened { .. }
        )
    }

    /// How much it matters, 1 (worth a word) to 3 (the point of the move).
    pub fn weight(&self) -> u8 {
        match self {
            Change::OutpostTaken { role: "knight", .. } => 3,
            Change::OutpostTaken { .. } | Change::OutpostConceded { .. } | Change::RookSeventh { .. } | Change::PassedPawn { .. } => 2,
            Change::CreatedWeakness { weakness: Weakness::Isolated | Weakness::Backward, .. } | Change::InflictedWeakness { .. } => 2,
            Change::RookOpenFile { .. } | Change::PieceImproved { .. } | Change::BadBishopTraded { .. } => 2,
            _ => 1,
        }
    }

    /// The change in words. `who` is "You" for the learner's own move, or a
    /// name such as "Karpov" or "White".
    pub fn sentence(&self, who: &str) -> String {
        let you = who == "You";
        let your = if you { "your".to_string() } else { format!("{who}'s") };
        let cap = |s: &str| {
            let mut c = s.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        };
        let opp = if you { "your opponent" } else { "the opponent" };
        match self {
            Change::CreatedWeakness { weakness, square } => {
                format!("This leaves {} on {square}: a long-term target for {opp}.", weakness.words())
            }
            Change::InflictedWeakness { weakness, square } => {
                format!("{} {opp} now has {} on {square} to aim at.", if you { "Good:" } else { "Now" }, weakness.words())
            }
            Change::OutpostTaken { role, square } => {
                format!("{} {role} takes the outpost on {square}: no pawn can ever chase it away.", cap(&your))
            }
            Change::OutpostConceded { square } => {
                format!("That pawn move gives up {square} for good: no pawn can guard it now, and {opp}'s pieces can settle there.")
            }
            Change::BishopPairGiven => {
                format!("{} gives up the bishop pair, a lasting edge in open positions.", if you { "This" } else { "That" })
            }
            Change::BishopPairWon => format!(
                "{} the bishop pair now: a long-term plus as the position opens.",
                if you { "You have".to_string() } else { format!("{who} has") }
            ),
            Change::BadBishopTraded { square } => format!("A good trade: the bishop on {square} was hemmed in by its own pawns."),
            Change::BishopHemmedIn { square } => {
                format!("Careful: the pawns now sit on the same colour as the bishop on {square}, which makes it a bad bishop.")
            }
            Change::RookOpenFile { square, file } => {
                format!("{} rook goes to the open {file} on {square}: rooks belong on open files.", cap(&your))
            }
            Change::RookSeventh { square } => {
                format!("{} rook reaches the seventh rank on {square}, where it attacks pawns and hems in the king.", cap(&your))
            }
            Change::PieceImproved { role, from, to, before, after } => {
                format!("{} {role} goes from {from}, where it had {before} good squares, to {to}, where it has {after}: that's improving your worst piece.", cap(&your))
            }
            Change::PassedPawn { square } => format!(
                "{} a passed pawn on {square}: nothing can stop it but pieces.",
                if you { "You get".to_string() } else { format!("{who} gets") }
            ),
            Change::KingShelterLoosened { square } => {
                format!("The pawn on {square} was guarding the king; pushing it loosens the shelter for good.")
            }
            Change::SpaceGained { before, after } => format!(
                "More space: {} pawns now control {after} squares in the other half, up from {before}.",
                if you { "your" } else { "the" }
            ),
        }
    }

    /// Board shapes that show the change.
    pub fn shapes(&self) -> Vec<CoachShape> {
        match self {
            Change::CreatedWeakness { square, .. }
            | Change::OutpostConceded { square }
            | Change::BishopHemmedIn { square }
            | Change::KingShelterLoosened { square } => {
                vec![CoachShape::circle(square, "red")]
            }
            Change::InflictedWeakness { square, .. }
            | Change::PassedPawn { square }
            | Change::RookSeventh { square }
            | Change::BadBishopTraded { square } => {
                vec![CoachShape::circle(square, "green")]
            }
            Change::OutpostTaken { square, .. } => vec![CoachShape::circle(square, "green")],
            Change::RookOpenFile { square, .. } => vec![CoachShape::circle(square, "green")],
            Change::PieceImproved { from, to, .. } => CoachShape::arrow(&format!("{from}{to}"), "green").into_iter().collect(),
            _ => vec![],
        }
    }
}

fn weaknesses(f: &PawnFacts) -> Vec<(Weakness, Square)> {
    let mut v: Vec<(Weakness, Square)> = f.isolated.iter().map(|s| (Weakness::Isolated, *s)).collect();
    v.extend(f.doubled.iter().map(|s| (Weakness::Doubled, *s)));
    v.extend(f.backward.iter().map(|s| (Weakness::Backward, *s)));
    v
}

/// A kind of pawn weakness there is more of after than before, and a
/// square where it is new.
fn new_weakness(before: &PawnFacts, after: &PawnFacts) -> Option<(Weakness, Square)> {
    let (b, a) = (weaknesses(before), weaknesses(after));
    for w in [Weakness::Isolated, Weakness::Backward, Weakness::Doubled] {
        let count = |v: &[(Weakness, Square)]| v.iter().filter(|(x, _)| *x == w).count();
        if count(&a) > count(&b) {
            if let Some((_, sq)) = a.iter().find(|(x, s)| *x == w && !b.contains(&(w, *s))) {
                return Some((w, *sq));
            }
        }
    }
    None
}

/// What `m`, played in `before`, changes positionally for the side that
/// plays it, most important first.
pub fn diff(before: &Chess, m: Move) -> Vec<Change> {
    let mover = before.turn();
    let mut after = before.clone();
    after.play_unchecked(m);
    let mut out = Vec::new();
    let to = m.to();
    let from = m.from();
    let role = m.role();

    // Pawn weaknesses, by square: new ones for the mover (from its own pawn
    // moves or captures) and for the opponent (from the mover's captures).
    if let Some((w, sq)) = new_weakness(&pawn_facts(before, mover), &pawn_facts(&after, mover)) {
        out.push(Change::CreatedWeakness { weakness: w, square: sq.to_string() });
    }
    if let Some((w, sq)) = new_weakness(&pawn_facts(before, !mover), &pawn_facts(&after, !mover)) {
        out.push(Change::InflictedWeakness { weakness: w, square: sq.to_string() });
    }

    // Outposts.
    if matches!(role, Role::Knight | Role::Bishop)
        && outposts(&after, mover).contains(to)
        && !from.is_some_and(|f| outposts(before, mover).contains(f))
    {
        out.push(Change::OutpostTaken { role: role_name(role), square: to.to_string() });
    }
    if role == Role::Pawn {
        let central = file_bb(File::C) | file_bb(File::D) | file_bb(File::E) | file_bb(File::F);
        let new = outposts(&after, !mover) & !outposts(before, !mover) & central;
        if let Some(sq) = new.first() {
            out.push(Change::OutpostConceded { square: sq.to_string() });
        }
    }

    // Bishops.
    if bishop_pair(before, mover) && !bishop_pair(&after, mover) {
        out.push(Change::BishopPairGiven);
    }
    if bishop_pair(before, !mover) && !bishop_pair(&after, !mover) && bishop_pair(&after, mover) {
        out.push(Change::BishopPairWon);
    }
    let bad_before = bad_bishops(before, mover);
    let bad_after = bad_bishops(&after, mover);
    if role == Role::Bishop && m.is_capture() && from.is_some_and(|f| bad_before.contains(&f)) {
        if let Some(f) = from {
            out.push(Change::BadBishopTraded { square: f.to_string() });
        }
    }
    if role == Role::Pawn {
        if let Some(b) = bad_after.iter().find(|b| !bad_before.contains(b)) {
            out.push(Change::BishopHemmedIn { square: b.to_string() });
        }
    }

    // Rooks.
    if role == Role::Rook {
        let open = |p: &Chess, f: File| open_files(p).contains(&f) || half_open_files(p, mover).contains(&f);
        if open(&after, to.file()) && !from.is_some_and(|f| open(before, f.file())) {
            out.push(Change::RookOpenFile { square: to.to_string(), file: file_name(to.file()) });
        }
        if rel_rank(to, mover) == 6 && !from.is_some_and(|f| rel_rank(f, mover) == 6) {
            out.push(Change::RookSeventh { square: to.to_string() });
        }
    }

    // Piece activity.
    if matches!(role, Role::Knight | Role::Bishop | Role::Rook) && !m.is_capture() {
        if let Some(f) = from {
            let (b, a) = (mobility(before, f), mobility(&after, to));
            if b <= 3 && a >= b + 3 && !out.iter().any(|c| matches!(c, Change::OutpostTaken { .. } | Change::RookOpenFile { .. })) {
                out.push(Change::PieceImproved { role: role_name(role), from: f.to_string(), to: to.to_string(), before: b, after: a });
            }
        }
    }

    // Pawns: passed pawns, the king's shelter, space.
    let passed_before = pawn_facts(before, mover).passed;
    if let Some(p) = pawn_facts(&after, mover)
        .passed
        .into_iter()
        .find(|p| !passed_before.contains(p) && !(role == Role::Pawn && from.is_some_and(|f| passed_before.contains(&f))))
    {
        out.push(Change::PassedPawn { square: p.to_string() });
    }
    if role == Role::Pawn {
        if let (Some(king), Some(f)) = (before.board().king_of(mover), from) {
            let files = file_bb(king.file()) | adjacent_files(king.file());
            if king_shelter(before, mover).is_some() && files.contains(f) && rel_rank(f, mover) <= 2 && !m.is_capture() {
                out.push(Change::KingShelterLoosened { square: f.to_string() });
            }
        }
        let (sb, sa) = (space(before, mover), space(&after, mover));
        if sa >= sb + 2 {
            out.push(Change::SpaceGained { before: sb, after: sa });
        }
    }

    out.sort_by_key(|c| std::cmp::Reverse(c.weight()));
    out
}

/// What the coach says about the learner's own move's positional changes:
/// up to two notable ones (weight 2 or more), each with its shapes. When
/// the engine still rates the move well, a concession is called one rather
/// than a mistake.
pub fn comment(changes: &[Change], engine_happy: bool) -> Vec<(Vec<CoachShape>, String)> {
    changes
        .iter()
        .filter(|c| c.weight() >= 2)
        .take(2)
        .map(|c| {
            let mut text = c.sentence("You");
            if !c.good() && engine_happy {
                text.push_str(" It's a concession, but the engine still likes the move here.");
            }
            (c.shapes(), text)
        })
        .collect()
}

// ---- ideas for a plan ----

/// One idea for the side to move, with shapes to show it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Idea {
    pub text: String,
    #[serde(skip)]
    pub shapes: Vec<CoachShape>,
}

/// Squares a knight on `from` reaches in at most two moves.
fn knight_reach(from: Square) -> Bitboard {
    let mut bb = attacks::knight_attacks(from);
    for s in attacks::knight_attacks(from) {
        bb |= attacks::knight_attacks(s);
    }
    bb
}

/// The positional ideas for the side to move: outposts to occupy, pawns to
/// attack, files for the rooks, a bad bishop or a poor piece, and space.
pub fn ideas(pos: &Chess) -> Vec<Idea> {
    let me = pos.turn();
    let board = pos.board();
    let mut out = Vec::new();

    // An outpost a knight can reach soon.
    let posts = outposts(pos, me) & !board.occupied();
    let knights = board.by_piece(Piece { color: me, role: Role::Knight });
    let central = |s: &Square| matches!(s.file(), File::C | File::D | File::E | File::F);
    let mut best: Option<(Square, Square)> = None;
    for k in knights {
        for p in knight_reach(k) & posts {
            if best.is_none() || (central(&p) && !best.is_some_and(|(_, b)| central(&b))) {
                best = Some((k, p));
            }
        }
    }
    if let Some((k, p)) = best {
        out.push(Idea {
            text: format!("{p} is an outpost: no enemy pawn can attack it. The knight on {k} can get there."),
            shapes: vec![CoachShape::circle(&p.to_string(), "green")],
        });
    } else if let Some(p) = posts.into_iter().find(central) {
        out.push(Idea {
            text: format!("{p} is an outpost for a knight: no enemy pawn can ever attack it."),
            shapes: vec![CoachShape::circle(&p.to_string(), "green")],
        });
    }

    // Weak enemy pawns, on files the rooks can use first.
    let theirs = pawn_facts(pos, !me);
    let half = half_open_files(pos, me);
    let mut targets: Vec<(Weakness, Square)> = weaknesses(&theirs);
    targets.sort_by_key(|(_, s)| !half.contains(&s.file()));
    if let Some((w, s)) = targets.first() {
        out.push(Idea {
            text: format!("The opponent has {} on {s}: aim your pieces at it.", w.words()),
            shapes: vec![CoachShape::circle(&s.to_string(), "red")],
        });
    }

    // An open file without a rook of ours.
    let rooks = board.by_piece(Piece { color: me, role: Role::Rook });
    let open = open_files(pos);
    if let Some(f) = open.iter().chain(half.iter()).find(|f| (rooks & file_bb(**f)).is_empty()) {
        if rooks.any() {
            let home = Square::from_coords(*f, if me == Color::White { Rank::First } else { Rank::Eighth });
            out.push(Idea {
                text: format!(
                    "The {} is {}: a rook belongs there.",
                    file_name(*f),
                    if open.contains(f) { "open" } else { "half-open for you" }
                ),
                shapes: vec![CoachShape::circle(&home.to_string(), "blue")],
            });
        }
    }

    if let Some(b) = bad_bishops(pos, me).first() {
        out.push(Idea {
            text: format!("Your bishop on {b} is hemmed in by your own pawns: trade it, or bring it outside the pawn chain."),
            shapes: vec![CoachShape::circle(&b.to_string(), "yellow")],
        });
    } else if let Some((sq, role, m)) = worst_piece(pos, me) {
        out.push(Idea {
            text: format!(
                "Your {} on {sq} has {} good square{}: find it a better post.",
                role_name(role),
                m,
                if m == 1 { "" } else { "s" }
            ),
            shapes: vec![CoachShape::circle(&sq.to_string(), "yellow")],
        });
    }

    let (mine, theirs_space) = (space(pos, me), space(pos, !me));
    if mine >= theirs_space + 3 {
        out.push(Idea { text: "You have more space: keep pieces on, the opponent is the one who is cramped.".into(), shapes: vec![] });
    } else if theirs_space >= mine + 3 {
        out.push(Idea { text: "The opponent has more space: free your game with exchanges or a pawn break.".into(), shapes: vec![] });
    }
    out
}

/// The side to move, as a name, for sentences about either side.
pub fn side_name(color: Color) -> &'static str {
    color_name(color)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::position::{parse_fen, parse_san};

    fn pos(fen: &str) -> Chess {
        parse_fen(fen).unwrap()
    }

    fn after_line(line: &str) -> Chess {
        let mut p = Chess::default();
        for san in line.split_whitespace() {
            let m = parse_san(&p, san).unwrap();
            p.play_unchecked(m);
        }
        p
    }

    fn sq(s: &str) -> Square {
        s.parse().unwrap()
    }

    #[test]
    fn pawn_weaknesses_are_found() {
        // Tarrasch-style IQP for Black on d5; White's pawns are whole.
        let p = after_line("d4 d5 c4 e6 Nc3 c5 cxd5 exd5 Nf3 Nc6 g3 Nf6 Bg2 Be7 O-O O-O dxc5 Bxc5");
        let black = pawn_facts(&p, Color::Black);
        assert_eq!(black.isolated, vec![sq("d5")]);
        assert_eq!(black.isolated_queen_pawn, Some(sq("d5")));
        assert_eq!(black.islands, 3);
        assert!(pawn_facts(&p, Color::White).isolated.is_empty());
        // Doubled c-pawns after a capture on c3.
        let p = pos("rnbqk2r/pppp1ppp/4pn2/8/2PP4/P1P5/4PPPP/R1BQKBNR b KQkq - 0 5");
        assert_eq!(pawn_facts(&p, Color::White).doubled, vec![sq("c4")]);
        // A passed pawn and hanging pawns.
        let p = pos("6k1/5ppp/8/2PP4/8/8/5PPP/6K1 w - - 0 1");
        let white = pawn_facts(&p, Color::White);
        assert_eq!(white.passed, vec![sq("c5"), sq("d5")]);
        assert_eq!(white.hanging, Some((sq("c5"), sq("d5"))));
    }

    #[test]
    fn backward_pawns_need_a_controlled_square_in_front() {
        // Sveshnikov structure: Black's d6 is backward (e5 and no c-pawn to support it; d5 is White's).
        let p = pos("r1bqkb1r/5ppp/p1np1n2/1p2p1B1/4P3/N1N5/PPP2PPP/R2QKB1R w KQkq - 0 9");
        assert_eq!(pawn_facts(&p, Color::Black).backward, vec![sq("d6")]);
    }

    #[test]
    fn outposts_are_squares_no_enemy_pawn_can_attack() {
        // The same Sveshnikov: d5 is White's outpost (e4 defends it; Black's c- and e-pawns are past it).
        let p = pos("r1bqkb1r/5ppp/p1np1n2/1p2p1B1/4P3/N1N5/PPP2PPP/R2QKB1R w KQkq - 0 9");
        assert!(outposts(&p, Color::White).contains(sq("d5")));
        // At the start there are none.
        assert!(outposts(&Chess::default(), Color::White).is_empty());
    }

    #[test]
    fn bishops_and_files() {
        // French Advance: Black's c8 bishop is bad (d5 and e6 fixed on light
        // squares), the f8 bishop isn't.
        let p = pos("rnbqkbnr/pp3ppp/4p3/2ppP3/3P4/2P5/PP3PPP/RNBQKBNR b KQkq - 0 4");
        assert!(bishop_pair(&p, Color::Black));
        assert_eq!(bad_bishops(&p, Color::Black), vec![sq("c8")]);
        assert!(bad_bishops(&Chess::default(), Color::Black).is_empty());
        let p = pos("r4rk1/pp3ppp/8/8/8/8/PP3PPP/2R2RK1 w - - 0 1");
        assert_eq!(open_files(&p), vec![File::C, File::D, File::E]);
    }

    #[test]
    fn a_knight_on_an_outpost_is_praised() {
        let before = pos("r1bqkb1r/5ppp/p1np1n2/1p2p1B1/4P3/N1N5/PPP2PPP/R2QKB1R w KQkq - 0 9");
        let m = parse_san(&before, "Nd5").unwrap();
        let changes = diff(&before, m);
        assert!(matches!(&changes[0], Change::OutpostTaken { role: "knight", square } if square == "d5"), "{changes:?}");
        assert!(changes[0].good());
        assert!(changes[0].sentence("You").starts_with("Your knight takes the outpost on d5"));
        assert!(changes[0].sentence("Karpov").starts_with("Karpov's knight takes the outpost on d5"));
    }

    #[test]
    fn a_rook_on_the_open_file_and_a_weakening_push() {
        let before = pos("r4rk1/pp3ppp/8/8/8/8/PP3PPP/R4RK1 w - - 0 1");
        let m = parse_san(&before, "Rad1").unwrap();
        assert!(diff(&before, m).iter().any(|c| matches!(c, Change::RookOpenFile { file, .. } if file == "d-file")));
        let m = parse_san(&before, "g4").unwrap();
        let changes = diff(&before, m);
        assert!(changes.iter().any(|c| matches!(c, Change::KingShelterLoosened { square } if square == "g2")), "{changes:?}");
        assert!(changes.iter().all(|c| !c.sentence("You").is_empty()));
    }

    #[test]
    fn a_capture_that_isolates_the_opponents_pawn() {
        // QGD Tarrasch: dxc5 leaves Black with an isolated d-pawn.
        let before = after_line("d4 d5 c4 e6 Nc3 c5 cxd5 exd5 Nf3 Nc6 g3 Nf6 Bg2 Be7 O-O O-O");
        let m = parse_san(&before, "dxc5").unwrap();
        let changes = diff(&before, m);
        assert!(
            changes.iter().any(|c| matches!(c, Change::InflictedWeakness { weakness: Weakness::Isolated, square } if square == "d5")),
            "{changes:?}"
        );
    }

    #[test]
    fn ideas_point_at_outposts_and_targets() {
        let p = pos("r1bqkb1r/5ppp/p1np1n2/1p2p1B1/4P3/N1N5/PPP2PPP/R2QKB1R w KQkq - 0 9");
        let ideas = ideas(&p);
        assert!(ideas.iter().any(|i| i.text.starts_with("d5 is an outpost")), "{ideas:?}");
        assert!(ideas.iter().any(|i| i.text.contains("backward pawn on d6")), "{ideas:?}");
    }
}
