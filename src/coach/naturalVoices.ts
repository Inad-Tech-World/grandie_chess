// The natural-sounding voices offered in Settings. They are made by an
// online voice service (through OpenRouter), so they need the AI coach and
// an internet connection; the computer's own voices are the fallback.

import type { VoiceOutput } from "../bindings";

export interface NaturalVoice {
  /** The speech model and its voice, as the service names them. */
  model: string;
  voice: string;
  /** The name shown in Settings. */
  label: string;
}

const VOXTRAL = "mistralai/voxtral-mini-tts-3-0";

/** A short list by name, instead of the service's own (dozens of voices
 *  called "voice_3150"). Any other voice can still be set under Advanced. */
export const NATURAL_VOICES: NaturalVoice[] = [
  { model: VOXTRAL, voice: "en_paul_confident", label: "Paul · American man" },
  { model: VOXTRAL, voice: "en_paul_cheerful", label: "Paul, cheerful · American man" },
  { model: VOXTRAL, voice: "gb_jane_confident", label: "Jane · British woman" },
  { model: VOXTRAL, voice: "gb_jane_neutral", label: "Jane, calm · British woman" },
  { model: VOXTRAL, voice: "gb_oliver_confident", label: "Oliver · British man" },
  { model: VOXTRAL, voice: "gb_oliver_neutral", label: "Oliver, calm · British man" },
  { model: VOXTRAL, voice: "fr_marie_neutral", label: "Marie · French woman" },
];

/** What the voice setting holds: which kind of voice, and which one. */
export type VoiceChoice =
  | { kind: "natural"; model: string; voice: string }
  | { kind: "system"; voice: string | null }
  | { kind: "off" };

const NATURAL = "natural:";
const SYSTEM = "system:";

/** A voice choice as one value for a drop-down. */
export function choiceValue(choice: VoiceChoice): string {
  switch (choice.kind) {
    case "natural":
      return `${NATURAL}${choice.model}|${choice.voice}`;
    case "system":
      return `${SYSTEM}${choice.voice ?? ""}`;
    case "off":
      return "off";
  }
}

export function parseChoice(value: string): VoiceChoice | null {
  if (value === "off") return { kind: "off" };
  if (value.startsWith(SYSTEM)) return { kind: "system", voice: value.slice(SYSTEM.length) || null };
  if (value.startsWith(NATURAL)) {
    const [model, voice] = value.slice(NATURAL.length).split("|");
    if (model && voice) return { kind: "natural", model, voice };
  }
  return null;
}

/** The choice the settings hold now. */
export function currentChoice(output: VoiceOutput | null | undefined, systemVoice: string | null | undefined, model: string, voice: string): VoiceChoice {
  if (output === "off") return { kind: "off" };
  if (output === "cloud") return { kind: "natural", model, voice };
  return { kind: "system", voice: systemVoice ?? null };
}

/** The name of a natural voice; one set under Advanced that isn't in the
 *  list is shown by the service's own name. */
export function naturalLabel(model: string, voice: string): string {
  return NATURAL_VOICES.find((v) => v.model === model && v.voice === voice)?.label ?? `${voice} (${model.split("/").pop() ?? model})`;
}
