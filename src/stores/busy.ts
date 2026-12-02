import { create } from "zustand";

/** App-wide work started from a menu, shortcut or list (opening a file or a
 *  game, saving): shown by `BusyIndicator` so a slow one isn't mistaken for
 *  nothing happening. Screens show their own loading for their own data. */
interface BusyTask {
  id: number;
  label: string;
}

export const useBusy = create<{ tasks: BusyTask[] }>(() => ({ tasks: [] }));

let nextId = 0;

/** Run `fn`, showing `label` while it runs. */
export async function withBusy<T>(label: string, fn: () => Promise<T>): Promise<T> {
  const id = ++nextId;
  useBusy.setState((s) => ({ tasks: [...s.tasks, { id, label }] }));
  try {
    return await fn();
  } finally {
    useBusy.setState((s) => ({ tasks: s.tasks.filter((t) => t.id !== id) }));
  }
}
