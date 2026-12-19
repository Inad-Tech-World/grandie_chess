// "Play it out": a game from move 1 against Maia at the learner's level that
// follows the course while it can, with the coach watching for mistakes.

import { commands, unwrap, type OpponentLevel, type Side } from "../lib/api";
import { newId, useApp } from "../stores/app";
import { usePlay } from "../stores/play";

/** A Maia level a little above the learner's estimated strength. */
export async function opponentFor(): Promise<OpponentLevel> {
  const levels = (await commands.levelsList()).filter((l) => l.kind === "maia");
  const summary = await commands.progressSummary();
  const strength = summary.status === "ok" ? summary.data.strength[summary.data.strength.length - 1]?.rating : undefined;
  const target = (strength ?? 1500) + 100;
  const best = levels.reduce<OpponentLevel | null>((b, l) => (!b || Math.abs((l.elo ?? 0) - target) < Math.abs((b.elo ?? 0) - target) ? l : b), null);
  if (!best) throw new Error("No Maia opponent is available.");
  return best;
}

export async function playOut(courseId: number, courseName: string, side: Side): Promise<void> {
  const [book, opponent] = await Promise.all([unwrap(commands.studyBook(courseId)), opponentFor()]);
  const missing = await unwrap(commands.playMissingNetworks(opponent.id));
  if (missing.length) throw new Error(`${opponent.name} isn't downloaded yet. Start a game against it once from Play to download it.`);
  const snap = await unwrap(commands.playStart({ opponent: opponent.id, userSide: side, timeControl: null, startFen: null, allowTakebacks: true, book }));
  usePlay.getState().setSnapshot(snap);
  usePlay.getState().setCoachMode(snap.sessionId, "mistakes");
  useApp.getState().openTab({ id: newId("tab"), kind: "play", sessionId: snap.sessionId, title: `${courseName} vs ${opponent.name}` });
}

/** A game from one of the style track's structures, with the positional
 *  coach watching (and its Plan button). */
export async function playStructure(fen: string, title: string, side: Side, opponent: OpponentLevel): Promise<void> {
  const missing = await unwrap(commands.playMissingNetworks(opponent.id));
  if (missing.length) throw new Error(`${opponent.name} isn't downloaded yet. Start a game against it once from Play to download it.`);
  const snap = await unwrap(commands.playStart({ opponent: opponent.id, userSide: side, timeControl: null, startFen: fen, allowTakebacks: true, book: null }));
  usePlay.getState().setSnapshot(snap);
  usePlay.getState().setCoachMode(snap.sessionId, "positional");
  useApp.getState().openTab({ id: newId("tab"), kind: "play", sessionId: snap.sessionId, title: `${title} vs ${opponent.name}` });
}
