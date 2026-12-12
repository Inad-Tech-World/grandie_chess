// Turns chess notation inside a sentence into words a voice can say:
// "12...Nxb4+" becomes "12, knight takes b4, check". Voices spell notation
// out letter by letter ("N x b4"), so everything spoken goes through here
// first. Captions and transcripts keep the notation.

interface Words {
  pieces: Record<"K" | "Q" | "R" | "B" | "N", string>;
  takes: string;
  to: string;
  /** "knight from b to d7": which of two pieces moves. */
  from: string;
  check: string;
  mate: string;
  short: string;
  long: string;
  promotes: string;
  enPassant: string;
  whiteWinning: string;
  blackWinning: string;
  whiteBetter: string;
  blackBetter: string;
  whiteSlightly: string;
  blackSlightly: string;
  equal: string;
  unclear: string;
  whiteWins: string;
  blackWins: string;
  draw: string;
}

const EN: Words = {
  pieces: { K: "king", Q: "queen", R: "rook", B: "bishop", N: "knight" },
  takes: "takes",
  to: "to",
  from: "from",
  check: "check",
  mate: "checkmate",
  short: "castles kingside",
  long: "castles queenside",
  promotes: "promotes to",
  enPassant: "en passant",
  whiteWinning: "White is winning",
  blackWinning: "Black is winning",
  whiteBetter: "White is better",
  blackBetter: "Black is better",
  whiteSlightly: "White is slightly better",
  blackSlightly: "Black is slightly better",
  equal: "equal",
  unclear: "unclear",
  whiteWins: "White wins",
  blackWins: "Black wins",
  draw: "draw",
};

/** Words by the coach's language (as named in Settings). Others use English. */
const WORDS: Record<string, Words> = {
  english: EN,
  french: {
    pieces: { K: "roi", Q: "dame", R: "tour", B: "fou", N: "cavalier" },
    takes: "prend",
    to: "en",
    from: "de",
    check: "échec",
    mate: "échec et mat",
    short: "petit roque",
    long: "grand roque",
    promotes: "promotion en",
    enPassant: "en passant",
    whiteWinning: "les Blancs gagnent",
    blackWinning: "les Noirs gagnent",
    whiteBetter: "les Blancs sont mieux",
    blackBetter: "les Noirs sont mieux",
    whiteSlightly: "les Blancs sont un peu mieux",
    blackSlightly: "les Noirs sont un peu mieux",
    equal: "égalité",
    unclear: "position peu claire",
    whiteWins: "victoire des Blancs",
    blackWins: "victoire des Noirs",
    draw: "partie nulle",
  },
  german: {
    pieces: { K: "König", Q: "Dame", R: "Turm", B: "Läufer", N: "Springer" },
    takes: "schlägt",
    to: "nach",
    from: "von",
    check: "Schach",
    mate: "Schachmatt",
    short: "kurze Rochade",
    long: "lange Rochade",
    promotes: "Umwandlung in",
    enPassant: "en passant",
    whiteWinning: "Weiß steht auf Gewinn",
    blackWinning: "Schwarz steht auf Gewinn",
    whiteBetter: "Weiß steht besser",
    blackBetter: "Schwarz steht besser",
    whiteSlightly: "Weiß steht etwas besser",
    blackSlightly: "Schwarz steht etwas besser",
    equal: "ausgeglichen",
    unclear: "unklar",
    whiteWins: "Weiß gewinnt",
    blackWins: "Schwarz gewinnt",
    draw: "Remis",
  },
  spanish: {
    pieces: { K: "rey", Q: "dama", R: "torre", B: "alfil", N: "caballo" },
    takes: "por",
    to: "a",
    from: "de",
    check: "jaque",
    mate: "jaque mate",
    short: "enroque corto",
    long: "enroque largo",
    promotes: "corona",
    enPassant: "al paso",
    whiteWinning: "las blancas ganan",
    blackWinning: "las negras ganan",
    whiteBetter: "las blancas están mejor",
    blackBetter: "las negras están mejor",
    whiteSlightly: "las blancas están algo mejor",
    blackSlightly: "las negras están algo mejor",
    equal: "igualdad",
    unclear: "posición poco clara",
    whiteWins: "ganan las blancas",
    blackWins: "ganan las negras",
    draw: "tablas",
  },
  italian: {
    pieces: { K: "re", Q: "donna", R: "torre", B: "alfiere", N: "cavallo" },
    takes: "prende",
    to: "in",
    from: "da",
    check: "scacco",
    mate: "scacco matto",
    short: "arrocco corto",
    long: "arrocco lungo",
    promotes: "promuove a",
    enPassant: "en passant",
    whiteWinning: "il Bianco è vincente",
    blackWinning: "il Nero è vincente",
    whiteBetter: "il Bianco sta meglio",
    blackBetter: "il Nero sta meglio",
    whiteSlightly: "il Bianco sta leggermente meglio",
    blackSlightly: "il Nero sta leggermente meglio",
    equal: "parità",
    unclear: "posizione poco chiara",
    whiteWins: "vince il Bianco",
    blackWins: "vince il Nero",
    draw: "patta",
  },
  portuguese: {
    pieces: { K: "rei", Q: "dama", R: "torre", B: "bispo", N: "cavalo" },
    takes: "toma",
    to: "para",
    from: "de",
    check: "xeque",
    mate: "xeque-mate",
    short: "roque pequeno",
    long: "roque grande",
    promotes: "promove a",
    enPassant: "en passant",
    whiteWinning: "as brancas estão ganhando",
    blackWinning: "as pretas estão ganhando",
    whiteBetter: "as brancas estão melhor",
    blackBetter: "as pretas estão melhor",
    whiteSlightly: "as brancas estão um pouco melhor",
    blackSlightly: "as pretas estão um pouco melhor",
    equal: "igualdade",
    unclear: "posição pouco clara",
    whiteWins: "vitória das brancas",
    blackWins: "vitória das pretas",
    draw: "empate",
  },
  dutch: {
    pieces: { K: "koning", Q: "dame", R: "toren", B: "loper", N: "paard" },
    takes: "slaat",
    to: "naar",
    from: "van",
    check: "schaak",
    mate: "schaakmat",
    short: "korte rokade",
    long: "lange rokade",
    promotes: "promoveert tot",
    enPassant: "en passant",
    whiteWinning: "wit staat gewonnen",
    blackWinning: "zwart staat gewonnen",
    whiteBetter: "wit staat beter",
    blackBetter: "zwart staat beter",
    whiteSlightly: "wit staat iets beter",
    blackSlightly: "zwart staat iets beter",
    equal: "gelijk",
    unclear: "onduidelijk",
    whiteWins: "wit wint",
    blackWins: "zwart wint",
    draw: "remise",
  },
};

const ALIASES: Record<string, string> = {
  français: "french",
  deutsch: "german",
  español: "spanish",
  italiano: "italian",
  português: "portuguese",
  nederlands: "dutch",
};

function wordsFor(language?: string | null): Words {
  const key = (language ?? "english").trim().toLowerCase();
  return WORDS[ALIASES[key] ?? key] ?? EN;
}

const FIGURINES: Record<string, string> = {
  "♔": "K",
  "♚": "K",
  "♕": "Q",
  "♛": "Q",
  "♖": "R",
  "♜": "R",
  "♗": "B",
  "♝": "B",
  "♘": "N",
  "♞": "N",
  "♙": "",
  "♟": "",
};

// One move as it's written in a sentence, with an optional number in front
// ("12." or "12...") and marks behind ("+", "#", "!?", "e.p.").
//   1: number   2: dots after it (a bare "..." before a Black move is dropped)
//   3: castling 4: long form (Ng1-f3, e2-e4)   5: piece move   6: pawn capture
//   7: pawn move or a square   8: promotion piece   9: e.p.
//   10: check or mate   11: !/? marks
const MOVE = new RegExp(
  "(?<![A-Za-z0-9])" +
    "(?:(\\d{1,3})\\s*(\\.{3}|\\.)\\s*|\\.{3}\\s*)?" +
    "(?:" +
    "(O-O-O|O-O)" +
    "|([KQRBN]?[a-h][1-8][-–−x:][a-h][1-8])" +
    "|([KQRBN][a-h]?[1-8]?[x:]?[a-h][1-8])" +
    "|([a-h][x:][a-h][1-8])" +
    "|([a-h][1-8])" +
    ")" +
    "(?:=?([QRBN])(?![a-z]))?" +
    "(\\s*e\\.p\\.)?" +
    // A check, unless the "+" starts an evaluation ("17.h4+–").
    "(\\+\\+(?![-–−/=])|\\+(?![-–−/=])|#)?" +
    "([!?]{1,2})?" +
    // N for a novelty ("13.Ng5!N"), not spoken.
    "(?:N(?![A-Za-z0-9]))?" +
    // An evaluation stuck to the move ("11.Be3±", "exd4µ": ChessBase fonts
    // print ∓ as µ, ⩲ and ⩱ as ² and ³).
    "(±|∓|µ|μ|⩲|⩱|²|³|∞|=(?![A-Za-z])|\\+\\s?[-–−]|[-–−]\\s?\\+|\\+\\/[-–−=]|[-–−=]\\/\\+)?" +
    // Zugzwang, initiative, attack, counterplay, compensation: not spoken.
    "[○⊙‚„↑→⇆⇄©]?" +
    "(?![A-Za-z0-9])",
  "g",
);

/** Lone file letters and squares on the a-file, written so a voice says the
 *  letter's name: "a" on its own is read as the article. */
const file = (f: string) => (f === "a" ? "A" : f);
const square = (sq: string) => file(sq[0]) + sq[1];

/** An evaluation sign in words. */
function evaluation(w: Words, sign: string): string {
  const s = sign.replace(/\s/g, "").replace(/[–−]/g, "-");
  if (s === "+-") return w.whiteWinning;
  if (s === "-+") return w.blackWinning;
  if (s === "±" || s === "+/-") return w.whiteBetter;
  if (s === "∓" || s === "µ" || s === "μ" || s === "-/+") return w.blackBetter;
  if (s === "⩲" || s === "²" || s === "+/=") return w.whiteSlightly;
  if (s === "⩱" || s === "³" || s === "=/+") return w.blackSlightly;
  if (s === "∞") return w.unclear;
  return w.equal;
}

function moveWords(w: Words, m: RegExpExecArray): string {
  const [, , , castle, long, piece, pawnCapture, pawn, promo, ep, checks, , judged] = m;
  let words: string;
  let target: string;
  if (castle) {
    words = castle.length > 3 ? w.long : w.short;
    target = "";
  } else if (long) {
    const name = w.pieces[long[0] as keyof Words["pieces"]];
    const body = name ? long.slice(1) : long;
    target = name ? "" : body.slice(3);
    words = `${name ? `${name} ` : ""}${square(body.slice(0, 2))} ${/[x:]/.test(body[2]) ? w.takes : w.to} ${square(body.slice(3))}`;
  } else if (piece) {
    const name = w.pieces[piece[0] as keyof Words["pieces"]];
    const rest = piece.slice(1);
    const from = rest.slice(0, -2).replace(/[x:]/, "");
    target = "";
    words = `${name}${from ? ` ${w.from} ${file(from)}` : ""} ${/[x:]/.test(rest) ? w.takes : w.to} ${square(rest.slice(-2))}`;
  } else if (pawnCapture) {
    target = pawnCapture.slice(2);
    words = `${file(pawnCapture[0])} ${w.takes} ${square(target)}`;
  } else {
    target = pawn;
    words = square(pawn);
  }
  if (ep) words += ` ${w.enPassant}`;
  // Only a pawn reaching the last rank promotes; a letter after any other
  // move is a mark such as N for "novelty", which isn't spoken.
  if (promo && (target[1] === "8" || target[1] === "1")) words += `, ${w.promotes} ${w.pieces[promo as keyof Words["pieces"]]}`;
  if (checks) words += `, ${checks === "+" ? w.check : w.mate}`;
  if (judged) words += `, ${evaluation(w, judged)}`;
  return words;
}

function stripMarkdown(text: string): string {
  return text
    .replace(/```[\s\S]*?```/g, " ")
    .replace(/`([^`]*)`/g, "$1")
    .replace(/\*\*([^*]+)\*\*/g, "$1")
    .replace(/(?<![A-Za-z0-9*])\*([^*\n]+)\*(?![A-Za-z0-9*])/g, "$1")
    .replace(/(?<![A-Za-z0-9_])_([^_\n]+)_(?![A-Za-z0-9_])/g, "$1")
    .replace(/^\s{0,3}#{1,6}\s+/gm, "")
    .replace(/^\s*[-*•]\s+/gm, "")
    .replace(/\[([^\]]+)\]\((?:https?:)?[^)]*\)/g, "$1");
}

const capitalise = (s: string) => s.replace(/^(\s*)(\p{L})/u, (_, sp: string, c: string) => sp + c.toUpperCase());

/**
 * `text` as a voice should say it: notation in words, marks and Markdown
 * removed. Ordinary prose comes back unchanged.
 */
export function speakable(text: string, language?: string | null): string {
  const w = wordsFor(language);
  let s = stripMarkdown(text)
    .replace(/[♔-♟]/g, (c) => FIGURINES[c] ?? c)
    .replace(/…/g, "...")
    .replace(/[×✕]/g, "x")
    // Castling written with zeros or long dashes.
    .replace(/(?<![\w-])[O0]\s?[–—−-]\s?[O0](\s?[–—−-]\s?[O0])?(?![\w-])/g, (_, third?: string) => (third ? "O-O-O" : "O-O"))
    .replace(/\(D\)/g, " ")
    // Results, before their digits can be read as anything else.
    .replace(/(?<![\d-])1\s?[-–]\s?0(?![\d-])/g, w.whiteWins)
    .replace(/(?<![\d-])0\s?[-–]\s?1(?![\d-])/g, w.blackWins)
    .replace(/(?:½\s?[-–]\s?½|(?<!\d)1\/2\s?[-–]\s?1\/2(?!\d))/g, w.draw);

  // Moves. A run of them ("12.Nxb4 Rc8 13.Qd2") is spoken with commas between.
  let out = "";
  let last = 0;
  let previousEnd = -1;
  MOVE.lastIndex = 0;
  for (let m = MOVE.exec(s); m; m = MOVE.exec(s)) {
    const between = s.slice(last, m.index);
    out += previousEnd >= 0 && /^\s*$/.test(between) ? ", " : between;
    let words = (m[1] ? `${m[1]}, ` : "") + moveWords(w, m);
    if (!out.trim() || /[.!?]\s*$/.test(out)) words = capitalise(words);
    out += words;
    last = m.index + m[0].length;
    previousEnd = last;
  }
  s = out + s.slice(last);

  return (
    s
      // Evaluation signs.
      .replace(/(?<![\w+=/-])\+\s?[-–−](?![\w+=/-])/g, w.whiteWinning)
      .replace(/(?<![\w+=/-])[-–−]\s?\+(?![\w+=/-])/g, w.blackWinning)
      .replace(/±|(?<![\w+=/-])\+\/[-–−](?![\w+=/-])/g, w.whiteBetter)
      .replace(/∓|(?<![\w+=/-])[-–−]\/\+(?![\w+=/-])/g, w.blackBetter)
      .replace(/⩲|(?<![\w+=/-])\+\/?=(?![\w+=/-])/g, w.whiteSlightly)
      .replace(/⩱|(?<![\w+=/-])=\/?\+(?![\w+=/-])/g, w.blackSlightly)
      .replace(/∞/g, w.unclear)
      .replace(/(?<=\s)=(?=[\s.,;)]|$)/g, w.equal)
      // Marks left on their own, and squares on the a-file.
      .replace(/(?<=\s)[!?]{1,2}(?=\s|$)/g, "")
      .replace(/(?<![A-Za-z0-9])a([1-8])(?![A-Za-z0-9])/g, "A$1")
      .replace(/[ \t]{2,}/g, " ")
      .replace(/\s+([,.;:!?])/g, "$1")
      .trim()
  );
}

/** One move in words, as a sentence: "Nxe5+" -> "Knight takes e5, check". */
export function sanToSpeech(san: string, language?: string | null): string {
  return capitalise(speakable(san, language));
}
