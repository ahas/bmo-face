import { EMOTIONS } from "#faces";

import type { Emotion } from "#faces";

// The emotion a briefing names (docs/face.md, 「What BMO sends, and by which road」). Which face shows
// from moment to moment is the face's core's to decide (「The faces」).

/**
 * The emotion a briefing names: the fallback face where it names none, and null where it names one this
 * display does not know, its word written to the console, so the face is left as it stands.
 */
export function emotionOf(word: unknown): Emotion | null {
  if (word === undefined || word === null) {
    return EMOTIONS[0];
  }

  if (typeof word === "string" && (EMOTIONS as readonly string[]).includes(word)) {
    return word as Emotion;
  }

  console.warn(`a briefing names the emotion ${JSON.stringify(word)}, which no face answers; the face is left as it is`);

  return null;
}
