import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";

import { FaceScene, FACTS, hear, poses, sampleVoice } from "../src/core";
import { checkFaceDocument, DEFAULT_FACES, EMOTIONS, EYE_VOICE, FACE_NAMES, faceFor, FALLBACK_FACE, PAINTS, STATES } from "../src/faces";

import type { Heard } from "../src/core";
import { lockedForCore, sourceHash } from "../scripts/core";

// The expression document as the screen holds it, and the core it hands on (docs/face.md, 「The face's
// core」). What the core answers is held by the core's own tests; these hold the screen's statement of the
// document to the core's, the core's WebAssembly build to the sources it was made from, and its hearing to
// the native build's (「Hearing the sound」).

describe("the core's WebAssembly build", () => {
  test("is made from the core's sources as they stand", () => {
    const standing = readFileSync(join(import.meta.dir, "..", "src", "wasm", "sources.sha256"), "utf8").trim();

    expect(standing === sourceHash(), "src/wasm/ is not built from the core as it stands; run bun scripts/core.ts").toBe(true);
  });

  test("is due for a change of what the core takes from the lockfile, and for no other", () => {
    const lock = (libm: string, other: string) =>
      [
        `[[package]]\nname = "bmo-face-core"\nversion = "0.0.0"\ndependencies = ["libm"]`,
        `[[package]]\nname = "libm"\nversion = "${libm}"`,
        `[[package]]\nname = "bmo-face-server"\nversion = "0.0.0"\ndependencies = ["bmo-face-core", "other"]`,
        `[[package]]\nname = "other"\nversion = "${other}"`
      ].join("\n\n");

    expect(lockedForCore(lock("1.0.0", "2.0.0"))).toEqual(lockedForCore(lock("1.0.0", "1.0.0")));
    expect(lockedForCore(lock("1.0.1", "1.0.0"))).not.toEqual(lockedForCore(lock("1.0.0", "1.0.0")));
  });
});

describe("the document's names", () => {
  test("are the core's: the faces, the fallback, the paints and the eyes' answer to the voice", () => {
    expect<string[]>([...EMOTIONS]).toEqual(FACTS.emotions);
    expect<string[]>([...STATES]).toEqual(FACTS.states);
    expect<string>(FALLBACK_FACE).toBe(FACTS.fallback);
    expect<string[]>([...PAINTS]).toEqual(FACTS.paints);
    expect<string[]>([...EYE_VOICE]).toEqual(FACTS.eyeVoice);
  });
});

describe("the default document", () => {
  test("holds a face for every name, passes the check as it stands and starts unsaved", () => {
    expect(Object.keys(DEFAULT_FACES.faces)).toEqual([...FACE_NAMES]);
    expect(DEFAULT_FACES.savedAt).toBe(0);

    const { savedAt: _version, ...unversioned } = DEFAULT_FACES;

    expect(checkFaceDocument(DEFAULT_FACES)).toEqual({ ok: unversioned });
  });

  test("falls back to the fallback face for a face it lacks", () => {
    const { idle: _gone, ...rest } = DEFAULT_FACES.faces;

    expect(faceFor({ ...DEFAULT_FACES, faces: rest }, "idle")).toBe(DEFAULT_FACES.faces[FALLBACK_FACE]!);
  });
});

describe("a refusal", () => {
  test("comes back as a code and the place it was met at", () => {
    const document = structuredClone(DEFAULT_FACES);

    document.faces[FALLBACK_FACE]!.mouth[0]!.line!.width = 20;

    expect(checkFaceDocument(document)).toEqual({
      refusal: { code: "line-width", at: [{ face: FALLBACK_FACE }, { element: "mouth" }, { part: 1 }], least: 0.2, most: 10 },
    });
  });
});

describe("the hearing", () => {
  test("of the fixture is the native build's within a thousandth of a decibel", () => {
    const fixture = JSON.parse(readFileSync(join(import.meta.dir, "..", "core", "tests", "fixtures", "heard.json"), "utf8")) as {
      rate: number;
      samples: number[];
      heard: Heard[];
    };
    const heard = hear(Float32Array.from(fixture.samples, (sample) => sample / 32_768), fixture.rate);
    const apart = (one: Heard, other: Heard) =>
      Math.max(Math.abs(one.level - other.level), Math.abs(one.flux - other.flux), ...one.bands.map((band, index) => Math.abs(band - other.bands[index]!)));

    expect(heard).toHaveLength(fixture.heard.length);
    expect(heard.map((frame) => frame.voiced)).toEqual(fixture.heard.map((frame) => frame.voiced));
    expect(Math.max(...heard.map((frame, index) => apart(frame, fixture.heard[index]!)))).toBeLessThanOrEqual(0.001);
  });
});

describe("the scene", () => {
  test("hands the same drawings to the same seed and events, held between the frames it names", () => {
    const run = () => {
      const scene = new FaceScene(DEFAULT_FACES, 5, 0);

      scene.speak({ heard: hear(sampleVoice(16_000), 16_000) }, EMOTIONS[1], 10);

      return Array.from({ length: 140 }, (_, frame) => scene.drawingText(frame));
    };
    const drawings = run();

    expect(run()).toEqual(drawings);
    expect(new Set(drawings).size).toBeGreaterThan(10);
    expect(JSON.parse(drawings[50]!).paint.length).toBeGreaterThan(0);
  });

  test("refuses a sound whose frames do not read, naming the frame, and one that is no list", () => {
    const scene = new FaceScene(DEFAULT_FACES, 5, 0);
    const frames: unknown[] = [...hear(sampleVoice(16_000), 16_000).slice(0, 2), { level: -20 }];

    expect(() => scene.speak({ heard: frames as Heard[] }, EMOTIONS[1], 10)).toThrow("heard[2]");
    expect(() => scene.speak({} as { heard: Heard[] }, EMOTIONS[1], 10)).toThrow("heard is not a list");
    expect(() => poses(frames as Heard[], DEFAULT_FACES.talk.tuning)).toThrow("heard[2]");
  });
});
