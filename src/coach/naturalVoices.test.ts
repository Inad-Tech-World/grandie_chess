import { describe, expect, it } from "vitest";
import { choiceValue, currentChoice, naturalLabel, NATURAL_VOICES, parseChoice, type VoiceChoice } from "./naturalVoices";

describe("the voice setting", () => {
  it("turns each kind of choice into a drop-down value and back", () => {
    const choices: VoiceChoice[] = [
      { kind: "natural", model: "mistralai/voxtral-mini-tts-3-0", voice: "gb_jane_confident" },
      { kind: "system", voice: "com.apple.voice.compact.en-GB.Daniel" },
      { kind: "system", voice: null },
      { kind: "off" },
    ];
    for (const c of choices) expect(parseChoice(choiceValue(c))).toEqual(c);
    expect(parseChoice("nonsense")).toBeNull();
    expect(parseChoice("natural:model-without-voice")).toBeNull();
  });

  it("reads the choice from the settings as they are saved", () => {
    expect(currentChoice("cloud", null, "m/tts", "v1")).toEqual({ kind: "natural", model: "m/tts", voice: "v1" });
    expect(currentChoice("system", "Daniel", "m/tts", "v1")).toEqual({ kind: "system", voice: "Daniel" });
    expect(currentChoice(undefined, undefined, "m/tts", "v1")).toEqual({ kind: "system", voice: null });
    expect(currentChoice("off", "Daniel", "m/tts", "v1")).toEqual({ kind: "off" });
  });

  it("names the listed voices, and any other by the voice alone (never the model behind it)", () => {
    const jane = NATURAL_VOICES.find((v) => v.voice === "gb_jane_confident")!;
    expect(naturalLabel(jane.model, jane.voice)).toBe("Jane · British woman");
    expect(naturalLabel("elevenlabs/eleven-v4", "rachel")).toBe("rachel");
    // No two entries look alike or stand for the same voice.
    expect(new Set(NATURAL_VOICES.map((v) => v.label)).size).toBe(NATURAL_VOICES.length);
    expect(new Set(NATURAL_VOICES.map((v) => `${v.model}|${v.voice}`)).size).toBe(NATURAL_VOICES.length);
  });
});
