// The coach's voice. Three ways to speak, chosen in Settings:
// - system: the computer's own voices (Web Speech API), free and offline;
// - cloud: a neural voice from OpenRouter, synthesised in Rust;
// - off: captions only (the coach waits as long as reading would take).
// Every speaker resolves when the line is finished, so the coach can move
// the pieces in step with its words.

import { commands } from "../bindings";
import { useSettings } from "../stores/settings";
import { speakable } from "./speakable";
import { findVoice } from "./voices";

export { sanToSpeech, speakable } from "./speakable";

export interface Speaker {
  /**
   * Speak a line; resolves when it has finished (or was cancelled).
   * `onStart` is called when the sound begins, with how long the line will
   * take (an estimate for system voices), so the board can move in step.
   */
  speak(text: string, signal: AbortSignal, onStart?: (durationMs: number) => void): Promise<void>;
  /** Get a line ready ahead of time (the cloud voice fetches its audio). */
  prepare?(text: string): void;
  cancel(): void;
}

/** Test hook: e2e tests set this so scripts don't wait for real speech. */
function fastMode(): boolean {
  return typeof window !== "undefined" && (window as unknown as { __GRANDIE_COACH_FAST__?: boolean }).__GRANDIE_COACH_FAST__ === true;
}

/** How long reading a line takes, at the user's speech rate. */
export function readingMs(text: string, rate = 1): number {
  if (fastMode()) return 30;
  const words = text.trim().split(/\s+/).filter(Boolean).length;
  return Math.min(12_000, Math.max(1_200, (words * 360) / Math.max(0.5, rate)));
}

/** Roughly how long a voice takes to say a line (about 15 characters a second). */
export function speechMs(text: string, rate = 1): number {
  if (fastMode()) return 30;
  return (text.trim().length * 68) / Math.max(0.5, rate);
}

function wait(ms: number, signal: AbortSignal): Promise<void> {
  return new Promise((resolve) => {
    if (signal.aborted) return resolve();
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
}

class SilentSpeaker implements Speaker {
  constructor(private rate: number) {}
  speak(text: string, signal: AbortSignal, onStart?: (durationMs: number) => void) {
    const ms = readingMs(text, this.rate);
    onStart?.(ms);
    return wait(ms, signal);
  }
  cancel() {}
}

export function systemSpeechAvailable(): boolean {
  return typeof window !== "undefined" && "speechSynthesis" in window && typeof SpeechSynthesisUtterance !== "undefined";
}

class SystemSpeaker implements Speaker {
  constructor(
    private voiceName: string | null,
    private rate: number,
  ) {}

  speak(text: string, signal: AbortSignal, onStart?: (durationMs: number) => void): Promise<void> {
    if (fastMode()) return wait(30, signal);
    return new Promise((resolve) => {
      if (signal.aborted) return resolve();
      const synth = window.speechSynthesis;
      const u = new SpeechSynthesisUtterance(text);
      const voice = findVoice(synth.getVoices(), this.voiceName);
      if (voice) u.voice = voice;
      u.rate = this.rate;
      u.onstart = () => onStart?.(speechMs(text, this.rate));
      let done = false;
      const finish = () => {
        if (done) return;
        done = true;
        clearTimeout(guard);
        resolve();
      };
      u.onend = finish;
      u.onerror = finish;
      // Some web views never fire `end`; don't let the coach hang.
      const guard = setTimeout(finish, readingMs(text, this.rate) * 2 + 3000);
      signal.addEventListener(
        "abort",
        () => {
          synth.cancel();
          finish();
        },
        { once: true },
      );
      synth.speak(u);
    });
  }

  cancel() {
    if (systemSpeechAvailable()) window.speechSynthesis.cancel();
  }
}

/** The speaking speed for recorded (natural) voices: the audio is played
 *  faster or slower, keeping its pitch. */
export function playbackRate(): number {
  const rate = useSettings.getState().settings.coach.speechRate ?? 1;
  return Math.min(2, Math.max(0.5, rate || 1));
}

/** Cloud audio by voice and text, so replays cost nothing. Requests in
 *  flight are kept too: a line fetched ahead isn't fetched again. */
const audioCache = new Map<string, Promise<string>>();

function cloudAudioUrl(text: string): Promise<string> {
  const { ai } = useSettings.getState().settings;
  // The speed is applied when playing, so one recording serves every speed.
  const key = `${ai.ttsModel}|${ai.ttsVoice}|${text}`;
  const hit = audioCache.get(key);
  if (hit) return hit;
  const fetched = commands.voiceSpeak(text).then((r) => {
    if (r.status === "error") throw new Error(r.error.message);
    const bytes = Uint8Array.from(atob(r.data), (c) => c.charCodeAt(0));
    return URL.createObjectURL(new Blob([bytes], { type: "audio/mpeg" }));
  });
  audioCache.set(key, fetched);
  // A failed request isn't remembered: the next try asks again.
  fetched.catch(() => audioCache.delete(key));
  if (audioCache.size > 80) {
    const first = audioCache.keys().next().value as string;
    void audioCache.get(first)?.then((url) => URL.revokeObjectURL(url)).catch(() => {});
    audioCache.delete(first);
  }
  return fetched;
}

class CloudSpeaker implements Speaker {
  private audio: HTMLAudioElement | null = null;
  constructor(
    private fallback: Speaker,
    private onFallback: (reason: string) => void,
  ) {}

  prepare(text: string) {
    if (!fastMode()) void cloudAudioUrl(text).catch(() => {});
  }

  async speak(text: string, signal: AbortSignal, onStart?: (durationMs: number) => void): Promise<void> {
    if (fastMode()) return wait(30, signal);
    let url: string;
    try {
      url = await cloudAudioUrl(text);
    } catch (e) {
      this.onFallback(e instanceof Error ? e.message : String(e));
      return this.fallback.speak(text, signal, onStart);
    }
    if (signal.aborted) return;
    await new Promise<void>((resolve) => {
      const audio = new Audio(url);
      const rate = playbackRate();
      audio.playbackRate = rate;
      this.audio = audio;
      audio.onplaying = () => {
        audio.onplaying = null;
        onStart?.(Number.isFinite(audio.duration) ? (audio.duration * 1000) / rate : speechMs(text, rate));
      };
      const finish = () => {
        audio.onended = null;
        audio.onerror = null;
        resolve();
      };
      audio.onended = finish;
      audio.onerror = finish;
      signal.addEventListener(
        "abort",
        () => {
          audio.pause();
          finish();
        },
        { once: true },
      );
      audio.play().catch(() => finish());
    });
  }

  cancel() {
    this.audio?.pause();
    this.fallback.cancel();
  }
}

let fallbackNotified = false;

/** The speaker for the current settings. */
export function currentSpeaker(onNotice?: (message: string) => void): Speaker {
  const { coach } = useSettings.getState().settings;
  const rate = coach.speechRate ?? 1;
  const system = systemSpeechAvailable() ? new SystemSpeaker(coach.systemVoice ?? null, rate) : new SilentSpeaker(rate);
  switch (coach.voiceOutput) {
    case "off":
      return new SilentSpeaker(rate);
    case "cloud":
      return new CloudSpeaker(system, (reason) => {
        if (!fallbackNotified) {
          fallbackNotified = true;
          console.warn("natural voice failed:", reason);
          onNotice?.("The natural voice isn't available right now, so the computer's voice is speaking.");
        }
      });
    default:
      return system;
  }
}

/** A one-off announcement (e.g. the opponent's move), interrupting the last. */
let announcement: AbortController | null = null;
export function announce(text: string) {
  announcement?.abort();
  const ctrl = new AbortController();
  announcement = ctrl;
  void currentSpeaker().speak(spoken(text), ctrl.signal);
}

/** `text` as the voice should say it, in the coach's language: notation in
 *  words ("Nxb4" -> "knight takes b4"). Everything spoken goes through this. */
export function spoken(text: string): string {
  return speakable(text, useSettings.getState().settings.coach.language);
}
