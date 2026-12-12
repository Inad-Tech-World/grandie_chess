import { describe, expect, it } from "vitest";
import { sanToSpeech, speakable } from "./speakable";

describe("speakable", () => {
  it("says moves in words inside a sentence", () => {
    expect(speakable("Nxb4 wins a pawn.")).toBe("Knight takes b4 wins a pawn.");
    expect(speakable("The engine expects Nxb4 next.")).toBe("The engine expects knight takes b4 next.");
    expect(speakable("4. Nxe5 is a blunder. Let's see why.")).toBe("4, knight takes e5 is a blunder. Let's see why.");
    expect(speakable("Black answers 12...Qxd5+ and wins.")).toBe("Black answers 12, queen takes d5, check and wins.");
    expect(speakable("After ...Nf6 White is fine.")).toBe("After knight to f6 White is fine.");
  });

  it("handles disambiguation, castling, promotion and en passant", () => {
    expect(speakable("Nbd7")).toBe("Knight from b to d7");
    expect(speakable("R1e2")).toBe("Rook from 1 to e2");
    expect(speakable("Rad1")).toBe("Rook from A to d1");
    expect(speakable("exd5")).toBe("E takes d5");
    expect(speakable("axb5")).toBe("A takes b5");
    expect(speakable("O-O is safest")).toBe("Castles kingside is safest");
    expect(speakable("then 0-0-0 or 0–0")).toBe("then castles queenside or castles kingside");
    expect(speakable("e8=Q#")).toBe("E8, promotes to queen, checkmate");
    expect(speakable("gxh1N+")).toBe("G takes h1, promotes to knight, check");
    expect(speakable("exd6 e.p.")).toBe("E takes d6 en passant");
    expect(speakable("Qxf7#!")).toBe("Queen takes f7, checkmate");
    expect(speakable("Ng1-f3 and e2-e4")).toBe("Knight g1 to f3 and e2 to e4");
  });

  it("reads a run of moves with pauses between them", () => {
    expect(speakable("12.Nxb4 Rc8 13.Qd2 a6")).toBe("12, knight takes b4, rook to c8, 13, queen to d2, A6");
    expect(speakable("1.e4 e5 2.Nf3")).toBe("1, e4, e5, 2, knight to f3");
    expect(speakable("(12...Nf6 13.e5!)")).toBe("(12, knight to f6, 13, e5)");
  });

  it("reads figurines, marks, evaluations and results", () => {
    expect(speakable("♘xb4! is strong")).toBe("Knight takes b4 is strong");
    expect(speakable("Bxh7+!? Kxh7 +-")).toBe("Bishop takes h7, check, king takes h7 White is winning");
    expect(speakable("with ⩲ or =")).toBe("with White is slightly better or equal");
    expect(speakable("The position is ∞.")).toBe("The position is unclear.");
    expect(speakable("and Black resigned, 1-0")).toBe("and Black resigned, White wins");
    expect(speakable("½-½ after 0-1 was near")).toBe("draw after Black wins was near");
    expect(speakable("Rb1N is new")).toBe("Rook to b1 is new");
    expect(speakable("See the diagram (D) now")).toBe("See the diagram now");
  });

  it("reads the signs books stick to their moves", () => {
    expect(speakable("16...Bg6 17.h4+–")).toBe("16, bishop to g6, 17, h4, White is winning");
    expect(speakable("9.Bb5++– winning the queen")).toBe("9, bishop to b5, check, White is winning winning the queen");
    expect(speakable("8.cxd5 Bf5–+ with an attack")).toBe("8, c takes d5, bishop to f5, Black is winning with an attack");
    expect(speakable("11.Be3± with a clear advantage.")).toBe("11, bishop to e3, White is better with a clear advantage.");
    expect(speakable("7.Kd2 exd4µ")).toBe("7, king to d2, e takes d4, Black is better");
    expect(speakable("2 Ke6 Ka6!=")).toBe("2 king to e6, king to A6, equal");
    expect(speakable("13.Ng5!N A strong novelty.")).toBe("13, knight to g5 A strong novelty.");
    expect(speakable("17.Rhg1!‚ and 15...Qe7„ with counterplay")).toBe("17, rook from h to g1 and 15, queen to e7 with counterplay");
    expect(speakable("8 Kb5○ Kc7")).toBe("8 king to b5, king to c7");
    expect(speakable("White prepares h4−h5.")).toBe("White prepares h4 to h5.");
  });

  it("removes Markdown from AI answers", () => {
    expect(speakable("**Nf3** is _best_.\n- It develops.\n# Plan")).toBe("Knight to f3 is best.\nIt develops.\nPlan");
    expect(speakable("Play `Bb5` now")).toBe("Play bishop to b5 now");
  });

  it("leaves ordinary words alone", () => {
    for (const plain of [
      "Be careful with the king.",
      "Black's knight is better than the bishop.",
      "A good plan is to castle early.",
      "White has 3.5 points from 4 games in 2024.",
      "Round 12. The game began quietly.",
      "Which one: the b-pawn or the d-file?",
      "N95 masks, B12 vitamins and a K2 summit are not chess.",
    ]) {
      expect(speakable(plain)).toBe(plain);
    }
    expect(speakable("the a4 square and the e5 square")).toBe("the A4 square and the e5 square");
  });

  it("uses the coach's language where it has the words", () => {
    expect(speakable("Nxb4+", "French")).toBe("Cavalier prend b4, échec");
    expect(speakable("Nxb4+", "Deutsch")).toBe("Springer schlägt b4, Schach");
    expect(speakable("O-O", "Spanish")).toBe("Enroque corto");
    expect(speakable("Nxb4+", "Swahili")).toBe("Knight takes b4, check");
  });
});

describe("sanToSpeech", () => {
  it("reads one move as a sentence", () => {
    expect(sanToSpeech("e4")).toBe("E4");
    expect(sanToSpeech("Nf3")).toBe("Knight to f3");
    expect(sanToSpeech("Nxe5+")).toBe("Knight takes e5, check");
    expect(sanToSpeech("O-O-O+")).toBe("Castles queenside, check");
    expect(sanToSpeech("Qxf7#")).toBe("Queen takes f7, checkmate");
  });
});
