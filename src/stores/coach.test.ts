import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { CoachScript } from "../bindings";
import { speechScript, useCoach } from "./coach";
import { useSettings } from "./settings";

vi.mock("../lib/sounds", () => ({ playSound: () => {}, soundForSan: () => "move" }));

const START = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
const AFTER_E4 = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";

function script(): CoachScript {
  return {
    id: "t1",
    coachId: "stockfish",
    title: "Test",
    startFen: START,
    startLastMove: null,
    returnFen: START,
    returnLastMove: null,
    steps: [
      { type: "say", id: "s1", role: "intro", text: "Watch the centre." },
      { type: "move", uci: "e2e4", san: "e4", fen: AFTER_E4 },
      { type: "say", id: "s2", role: "summary", text: "That's the idea." },
      { type: "back", fen: START, lastMove: null },
    ],
    aiNarrated: false,
    notice: null,
  };
}

describe("coach runner", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    useSettings.setState((s) => ({ settings: { ...s.settings, animationMs: 0, coach: { ...s.settings.coach, voiceOutput: "off", speechRate: 1 } } }));
    useCoach.getState().release("a");
    useCoach.getState().release("b");
  });
  afterEach(() => {
    useCoach.getState().stop();
    vi.useRealTimers();
  });

  it("plays steps in order and gives the board back at the end", async () => {
    const coach = useCoach.getState();
    coach.play(script(), "a");
    expect(useCoach.getState().fen).toBe(START);
    await vi.advanceTimersByTimeAsync(0);
    expect(useCoach.getState().caption).toBe("Watch the centre.");
    await vi.advanceTimersByTimeAsync(1300);
    expect(useCoach.getState().fen).toBe(AFTER_E4);
    expect(useCoach.getState().lastMove).toBe("e2e4");
    await vi.advanceTimersByTimeAsync(5000);
    expect(useCoach.getState().status).toBe("done");
    expect(useCoach.getState().fen).toBeNull();
    expect(useCoach.getState().transcripts["a"][0].text).toBe("Watch the centre. That's the idea.");
  });

  it("pauses, resumes and stops with the position restored", async () => {
    const coach = useCoach.getState();
    coach.play(script(), "a");
    await vi.advanceTimersByTimeAsync(10);
    coach.pause();
    expect(useCoach.getState().status).toBe("paused");
    await vi.advanceTimersByTimeAsync(10_000);
    expect(useCoach.getState().fen).toBe(START);
    coach.resume();
    await vi.advanceTimersByTimeAsync(300);
    expect(useCoach.getState().fen).toBe(AFTER_E4);
    coach.stop();
    expect(useCoach.getState().fen).toBeNull();
    expect(useCoach.getState().status).toBe("idle");
  });

  it("queues speech behind a running demonstration without moving the board", async () => {
    const coach = useCoach.getState();
    coach.play(script(), "a");
    coach.speak("a", "And one more thing.");
    await vi.advanceTimersByTimeAsync(8000);
    expect(useCoach.getState().caption).toBe("And one more thing.");
    await vi.advanceTimersByTimeAsync(3000);
    expect(useCoach.getState().fen).toBeNull();
    expect(speechScript("x").startFen).toBe("");
  });

  it("only the owning screen sees the coach", () => {
    useCoach.getState().play(script(), "a");
    expect(useCoach.getState().owner).toBe("a");
    useCoach.getState().release("b");
    expect(useCoach.getState().owner).toBe("a");
    useCoach.getState().release("a");
    expect(useCoach.getState().owner).toBeNull();
  });
});

describe("reading a book aloud", () => {
  const AFTER_E5 = "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2";
  const reading = (): CoachScript => ({
    id: "read-1-0-0",
    coachId: "",
    title: "Chapter",
    startFen: START,
    startLastMove: null,
    returnFen: START,
    returnLastMove: null,
    steps: [
      {
        type: "read",
        id: "b2s0",
        text: "1.e4 e5",
        block: 2,
        sentence: 0,
        cues: [
          { offset: 0, kind: "move", fen: AFTER_E4, lastMove: "e2e4", san: "e4", node: { game: 0, node: 1 } },
          { offset: 5, kind: "move", fen: AFTER_E5, lastMove: "e7e5", san: "e5", node: { game: 0, node: 2 } },
        ],
      },
      { type: "read", id: "b3s0", text: "A classical start.", block: 3, sentence: 0, cues: [] },
    ],
    aiNarrated: false,
    notice: null,
  });

  beforeEach(() => {
    vi.useFakeTimers();
    useSettings.setState((s) => ({ settings: { ...s.settings, animationMs: 0, coach: { ...s.settings.coach, voiceOutput: "off", speechRate: 1 } } }));
    useCoach.getState().release("books");
  });
  afterEach(() => {
    useCoach.getState().stop();
    vi.useRealTimers();
  });

  it("moves the board as each move is spoken and says where it is", async () => {
    useCoach.getState().play(reading(), "books");
    await vi.advanceTimersByTimeAsync(20);
    // "1, e4, e5" takes 1.2 s: the first move comes at once, the second
    // when the voice reaches it.
    expect(useCoach.getState().reading).toEqual({ block: 2, sentence: 0 });
    expect(useCoach.getState().fen).toBe(AFTER_E4);
    expect(useCoach.getState().readNode).toEqual({ game: 0, node: 1 });
    await vi.advanceTimersByTimeAsync(400);
    expect(useCoach.getState().fen).toBe(AFTER_E4);
    await vi.advanceTimersByTimeAsync(400);
    expect(useCoach.getState().fen).toBe(AFTER_E5);
    expect(useCoach.getState().readNode).toEqual({ game: 0, node: 2 });
    await vi.advanceTimersByTimeAsync(500);
    expect(useCoach.getState().reading).toEqual({ block: 3, sentence: 0 });
    await vi.advanceTimersByTimeAsync(3000);
    expect(useCoach.getState().status).toBe("done");
    expect(useCoach.getState().reading).toBeNull();
    expect(useCoach.getState().fen).toBeNull();
    // Book text isn't the coach talking: it stays out of the conversation.
    expect(useCoach.getState().transcripts["books"] ?? []).toEqual([]);
    expect(useCoach.getState().caption).toBeNull();
  });

  it("leaves the board right when a line is cut short", async () => {
    useCoach.getState().play(reading(), "books");
    await vi.advanceTimersByTimeAsync(20);
    useCoach.getState().skip();
    await vi.advanceTimersByTimeAsync(20);
    // The second move hadn't been reached, but the sentence is over.
    expect(useCoach.getState().fen).toBe(AFTER_E5);
    expect(useCoach.getState().reading).toEqual({ block: 3, sentence: 0 });
  });

  it("goes straight on to a stretch queued behind it", async () => {
    const second: CoachScript = { ...reading(), id: "read-1-4-0", startFen: AFTER_E5, steps: [{ type: "read", id: "b4s0", text: "Next.", block: 4, sentence: 0, cues: [] }] };
    useCoach.getState().play(reading(), "books");
    useCoach.getState().enqueue(second, "books");
    await vi.advanceTimersByTimeAsync(2500);
    expect(useCoach.getState().script?.id).toBe("read-1-4-0");
    expect(useCoach.getState().reading).toEqual({ block: 4, sentence: 0 });
    expect(useCoach.getState().fen).toBe(AFTER_E5);
  });
});

