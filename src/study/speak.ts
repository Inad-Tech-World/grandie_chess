// The coach says a line (voice and caption) and the lesson waits for it.

import { speechScript, useCoach } from "../stores/coach";

export function sayAndWait(owner: string, text: string, signal: AbortSignal): Promise<void> {
  return new Promise((resolve) => {
    if (signal.aborted || !text.trim()) return resolve();
    let un = () => {};
    const finish = () => {
      un();
      resolve();
    };
    useCoach.getState().play(speechScript(text), owner);
    un = useCoach.subscribe((s) => {
      if (s.owner !== owner || s.status === "done" || s.status === "idle") finish();
    });
    const now = useCoach.getState();
    if (now.owner !== owner || now.status === "done" || now.status === "idle") finish();
    signal.addEventListener("abort", finish, { once: true });
  });
}

export const pause = (ms: number, signal: AbortSignal) =>
  new Promise<void>((resolve) => {
    const t = setTimeout(resolve, ms);
    signal.addEventListener(
      "abort",
      () => {
        clearTimeout(t);
        resolve();
      },
      { once: true },
    );
  });
