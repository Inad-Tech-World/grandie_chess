// Where the user is in Study mode. Kept outside the screen so leaving the
// section and coming back returns to the same place.

import { create } from "zustand";
import { useApp } from "../stores/app";
import type { Family, OpeningStyle, Side } from "../lib/api";

/** A position to play out towards a goal (an endgame, the end of a lesson,
 *  an imported practice chapter). */
export interface PracticeTarget {
  /** For the results: "endgame", "position" or "positional". */
  kind: "endgame" | "position" | "positional";
  /** The endgame's id, "course:<id>:<title>" or "<style>:<unit>:<practice>". */
  item: string;
  title: string;
  fen: string;
  goal: string;
  side: Side;
  intro: string | null;
  hints: string[];
  par: number | null;
  /** The goal in words, when the backend wrote it ("Get a knight to d5…"). */
  goalText?: string | null;
}

export type StudyView =
  | { kind: "home" }
  | { kind: "openings"; style?: OpeningStyle }
  | { kind: "course"; courseId: number }
  | { kind: "lesson"; courseId: number; index: number; watch: boolean }
  | { kind: "test"; courseId: number | null }
  | { kind: "endgames" }
  | { kind: "practice"; target: PracticeTarget; back: StudyView }
  | { kind: "patterns"; family: Family }
  /** Puzzles of a pattern (or, with `pattern` null, from an opening's games). */
  | { kind: "patternLesson"; pattern: string | null; title: string; openingTags: string[] | null; back: StudyView }
  | { kind: "patternReview" }
  | { kind: "woodpecker"; setId: number | null }
  | { kind: "flash" }
  | { kind: "structures"; focus: string | null }
  | { kind: "style"; styleId: string }
  | { kind: "styleUnit"; styleId: string; unitId: string }
  | { kind: "styleLesson"; styleId: string; unitId: string; lessonId: string; title: string }
  | { kind: "findPlan"; styleId: string };

interface StudyStore {
  view: StudyView;
  go: (view: StudyView) => void;
}

export const useStudy = create<StudyStore>()((set) => ({
  view: { kind: "home" },
  go: (view) => set({ view }),
}));

/** Open the Study section on `view`, from anywhere in the app. */
export function openStudyView(view: StudyView) {
  useStudy.getState().go(view);
  useApp.getState().setSection("study");
}
