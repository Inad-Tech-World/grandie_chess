// Where the user is in Study mode. Kept outside the screen so leaving the
// section and coming back returns to the same place.

import { create } from "zustand";
import type { Side } from "../lib/api";

/** A position to play out towards a goal (an endgame, the end of a lesson,
 *  an imported practice chapter). */
export interface PracticeTarget {
  /** For the results: "endgame" or "position". */
  kind: "endgame" | "position";
  /** The endgame's id, or "course:<id>:<title>". */
  item: string;
  title: string;
  fen: string;
  goal: string;
  side: Side;
  intro: string | null;
  hints: string[];
  par: number | null;
}

export type StudyView =
  | { kind: "home" }
  | { kind: "openings" }
  | { kind: "course"; courseId: number }
  | { kind: "lesson"; courseId: number; index: number; watch: boolean }
  | { kind: "test"; courseId: number | null }
  | { kind: "endgames" }
  | { kind: "practice"; target: PracticeTarget; back: StudyView }
  | { kind: "tactics"; track: "middlegame" | "endgame" }
  | { kind: "tacticsLesson"; theme: string | null; title: string; openingTags: string[] | null; back: StudyView };

interface StudyStore {
  view: StudyView;
  go: (view: StudyView) => void;
}

export const useStudy = create<StudyStore>()((set) => ({
  view: { kind: "home" },
  go: (view) => set({ view }),
}));
