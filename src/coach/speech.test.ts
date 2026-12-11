import { describe, expect, it } from "vitest";
import { readingMs } from "./speech";

describe("readingMs", () => {
  it("waits longer for longer lines, within limits", () => {
    expect(readingMs("Nf3")).toBe(1200);
    expect(readingMs("one two three four five six seven eight nine ten")).toBe(3600);
    expect(readingMs("word ".repeat(200))).toBe(12000);
    expect(readingMs("one two three four five six seven eight nine ten", 2)).toBe(1800);
  });
});
