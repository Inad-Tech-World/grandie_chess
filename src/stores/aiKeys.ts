import { create } from "zustand";
import { commands, type AiKeyStatus } from "../lib/api";

/** Which AI keys this copy of the app has: one built in (the AI coach works
 *  without setup) and/or the user's own. Screens use it to decide whether
 *  "open Settings" is something the user can act on. */
interface AiKeys extends AiKeyStatus {
  refresh: () => Promise<AiKeyStatus>;
}

const NONE: AiKeyStatus = { own: false, builtIn: false };

export const useAiKeys = create<AiKeys>()((set) => ({
  ...NONE,
  refresh: async () => {
    const r = await commands.aiKeyStatus().catch(() => null);
    const status = r?.status === "ok" ? r.data : NONE;
    set(status);
    return status;
  },
}));

/** True when an AI failure can be fixed in Settings: the user has their own
 *  key (or none at all). With only the built-in key there is nothing to fix. */
export function useCanFixAiKey(): boolean {
  return useAiKeys((s) => s.own || !s.builtIn);
}
