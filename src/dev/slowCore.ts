// Development builds only (see vite.config.ts): `@tauri-apps/api/core` with
// an `invoke` that can be slowed down, to see every loading state as a user
// on a slow machine would. Set `window.__GRANDIE_SLOW_MS__ = 2000` in the
// web inspector (or through the dev driver) and every backend command waits
// that long first; 0 or unset turns it off. Events are unaffected.

import { invoke as realInvoke } from "../../node_modules/@tauri-apps/api/core.js";

export * from "../../node_modules/@tauri-apps/api/core.js";

declare global {
  interface Window {
    __GRANDIE_SLOW_MS__?: number;
  }
}

export async function invoke<T>(cmd: string, args?: Parameters<typeof realInvoke>[1], options?: Parameters<typeof realInvoke>[2]): Promise<T> {
  const ms = window.__GRANDIE_SLOW_MS__ ?? 0;
  if (ms > 0 && !cmd.startsWith("plugin:")) await new Promise((r) => setTimeout(r, ms));
  return realInvoke<T>(cmd, args, options);
}
