import { describe, expect, it } from "vitest";
import { forSide, seconds } from "./patterns";

describe("forSide", () => {
  it("tells White's squares from Black's side", () => {
    expect(forSide("Bishop aimed at h7, king castled on g8", "black")).toBe("Bishop aimed at h2, king castled on g1");
    expect(forSide("The d4–e5 chain against d5–e6.", "black")).toBe("The d5–e4 chain against d4–e3.");
    expect(forSide("Bishop aimed at h7", "white")).toBe("Bishop aimed at h7");
  });

  it("leaves words that only look like squares", () => {
    expect(forSide("Mate in 2, the a-file, Nd5, b6x", "black")).toBe("Mate in 2, the a-file, Nd5, b6x");
  });
});

describe("seconds", () => {
  it("reads times in words", () => {
    expect(seconds(7400)).toBe("7.4 s");
    expect(seconds(42_000)).toBe("42 s");
    expect(seconds(95_000)).toBe("1 min 35 s");
  });
});
