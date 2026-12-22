import { FACTS } from "#core";

import type { HeldClock } from "~/composables/useFaceScene";

// Starting and stopping a sound the face's mouth moves with (docs/face.md, 「The mouth while speaking」).

/** The rate the page's audio is opened at: the voice's Opus is coded at it, so every display hears the same samples. */
export const AUDIO_RATE = 48_000;
/** How many frames the first drawing waits after a sound is ready, so its own frame is not already past. */
const SETTLE_FRAMES = 1;

/** The frame a sound that starts now is first heard at, the core's lead after its first drawing, and the seconds until then. */
export function soundStart(clock: HeldClock): { frame: number; heardIn: number } {
  const frame = clock.frame() + SETTLE_FRAMES + FACTS.lead;

  return { frame, heardIn: (clock.timeOf(frame) - performance.now()) / 1000 };
}

/** Plays a sound to be heard `heardIn` seconds from now, what the browser says its output path delays it by taken off. */
export function startSound(context: AudioContext, buffer: AudioBuffer, heardIn: number, ended: () => void): AudioBufferSourceNode {
  const latency = context.outputLatency || context.baseLatency || 0;
  const source = context.createBufferSource();

  source.buffer = buffer;
  source.connect(context.destination);
  source.onended = ended;
  source.start(context.currentTime + Math.max(0, heardIn - latency));

  return source;
}

/** Stops a sound, whether or not it has already ended. */
export function stopSound(source: AudioBufferSourceNode | null): void {
  try {
    source?.stop();
  } catch {
    // It had already ended.
  }
}
