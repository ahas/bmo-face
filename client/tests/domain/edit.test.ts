import { describe, expect, test } from "bun:test";

import { DEFAULT_FACES, EMOTIONS, FACE_NAMES, FALLBACK_FACE, LIMITS } from "#faces";

import {
  addAnchor,
  changed,
  faceParts,
  isMirrored,
  partsOf,
  placeMeasured,
  refusalOf,
  refusalWords,
  removeAnchor,
  restMinutes,
  saveBody,
  setAnchorPlace,
  setAnchorTeeth,
  setCorners,
  setEyeVoice,
  setMirrored,
  setReach,
  setRestMinutes,
  setTuning,
  withParts,
} from "../../app/domain/edit";
import { calm, doc, dot, joy, line, mouth, sad } from "../support/parts";

import type { FaceDocument } from "#faces";

// The editor's logic (docs/face.md, 「The editor」).
describe("what is being edited", () => {
  test("one side of a face's paired element, another element and an anchor are read and replaced apart", () => {
    const brows = { tab: "faces", face: sad, element: "brows", side: "left" } as const;
    const marks = { tab: "faces", face: sad, element: "marks", side: "left" } as const;
    const talk = { tab: "talk", anchor: 2 } as const;
    const edited = withParts(withParts(withParts(doc(), brows, [line]), marks, [dot]), talk, [mouth]);

    expect(partsOf(edited, brows)).toEqual([line]);
    expect(partsOf(edited, marks)).toEqual([dot]);
    expect(partsOf(edited, talk)).toEqual([mouth]);
    expect(edited.talk.anchors[1]).toEqual(DEFAULT_FACES.talk.anchors[1]!);
    expect(edited.talk.anchors[2]!.at).toEqual(DEFAULT_FACES.talk.anchors[2]!.at);
    expect(partsOf(edited, { ...brows, element: "eyes" })).toEqual(DEFAULT_FACES.faces[sad]!.eyes.left);
  });

  test("a right side mirrors the left until it is drawn apart, then is edited on its own", () => {
    const right = { tab: "faces", face: calm, element: "eyes", side: "right" } as const;

    expect(isMirrored(doc(), right)).toBe(true);
    expect(partsOf(doc(), right)[0]!.nodes[0]!.anchor[0]).toBeCloseTo(100 - DEFAULT_FACES.faces[calm]!.eyes.left[0]!.nodes[0]!.anchor[0]);

    const apart = setMirrored(doc(), calm, "eyes", false);

    expect(isMirrored(apart, right)).toBe(false);
    expect(partsOf(apart, right)).toEqual(partsOf(doc(), right));
    expect(partsOf(withParts(apart, right, [dot]), right)).toEqual([dot]);
    expect(setMirrored(withParts(apart, right, [dot]), calm, "eyes", true).faces[calm]!.eyes.right).toBeNull();
  });

  test("how far the eyes look is held to its limit", () => {
    expect(setReach(doc(), calm, [7, -1]).faces[calm]!.eyes.reach).toEqual([LIMITS.maxReach, 0]);
  });

  test("a face the document lacks is made from the fallback when it is first edited", () => {
    const { [EMOTIONS[4]]: _gone, ...faces } = doc().faces;
    const edited = withParts({ ...doc(), faces }, { tab: "faces", face: EMOTIONS[4], element: "marks", side: "left" }, [line]);

    expect(edited.faces[EMOTIONS[4]]).toEqual({ ...DEFAULT_FACES.faces[FALLBACK_FACE]!, marks: [line] });
  });

  test("the rest of a face is every other element and side, in drawing order", () => {
    const face = DEFAULT_FACES.faces[joy]!;

    expect(faceParts(face, { element: "mouth", side: null })).toHaveLength(2);
    expect(faceParts(face, { element: "eyes", side: "left" })).toHaveLength(2);
    expect(faceParts(face)).toHaveLength(3);
  });
});

describe("the talking set", () => {
  test("an anchor is added after the one chosen as a copy standing a twentieth more open, less at the top, and removed down to one", () => {
    const count = DEFAULT_FACES.talk.anchors.length;
    const added = addAnchor(doc(), 0);
    const first = DEFAULT_FACES.talk.anchors[0]!;

    expect(added.talk.anchors).toHaveLength(count + 1);
    expect(added.talk.anchors[1]).toEqual({ ...first, at: [Math.round((first.at[0] + 0.05) * 1000) / 1000, first.at[1]] });
    expect(refusalOf(added)).toBeNull();

    const top = setAnchorPlace(doc(), 0, [0.98, 0.2]);

    expect(addAnchor(top, 0).talk.anchors[1]!.at).toEqual([0.93, 0.2]);

    let fewer = doc();

    for (let i = 0; i < count + 5; i++) fewer = removeAnchor(fewer, 0);
    expect(fewer.talk.anchors).toHaveLength(1);

    let full = doc();

    for (let i = 0; i < 20; i++) full = addAnchor(full, full.talk.anchors.length - 1);
    expect(full.talk.anchors).toHaveLength(LIMITS.anchors);
  });

  test("an anchor's place is held to the plane, its teeth set, and placed where its drawing measures", () => {
    expect(setAnchorPlace(doc(), 3, [1.4, -0.2]).talk.anchors[3]!.at).toEqual([1, 0]);
    expect(setAnchorTeeth(doc(), 3, true).talk.anchors[3]!.teeth).toBe(true);

    const moved = setAnchorTeeth(setAnchorPlace(doc(), 5, [0.1, 0.9]), 5, true);

    expect(placeMeasured(moved, 5).talk.anchors[5]).toEqual(DEFAULT_FACES.talk.anchors[5]!);
    expect(placeMeasured(withParts(doc(), { tab: "talk", anchor: 5 }, []), 5).talk.anchors[5]!.at).toEqual(DEFAULT_FACES.talk.anchors[5]!.at);
  });

  test("a tuning value is set by its key, and one past its bounds is refused at its key", () => {
    expect(setTuning(doc(), "onTwos", true).talk.tuning.onTwos).toBe(true);
    expect(setTuning(doc(), "lowHz", [200, 900]).talk.tuning.lowHz).toEqual([200, 900]);
    expect(refusalOf(setTuning(doc(), "open", 9))).toEqual({ code: "tuning", at: [{ tuning: "open" }], least: 0, most: 2 });

    const t = (key: string) => key;

    expect(refusalWords({ code: "tuning", at: [{ tuning: "open" }], least: 0, most: 2 }, t)).toBe("face.edit.tuning.key.open: face.edit.refusal.tuning");
  });

  test("a face's eyes answer the voice and its corners lift within their bounds", () => {
    const voiced = setEyeVoice(doc(), joy, { grow: 0.9, squint: -1, shine: 0.2 });

    expect(voiced.faces[joy]!.eyes.voice).toEqual({ grow: LIMITS.maxEyeVoice, squint: 0, shine: 0.2 });
    expect(setCorners(doc(), joy, -3).faces[joy]!.corners).toBe(-1);
    expect(refusalOf(setCorners(voiced, joy, 0.5))).toBeNull();
  });
});

describe("the rest", () => {
  test("each stage is shown and set in minutes, kept as the nearest whole second", () => {
    expect(restMinutes(doc(), "blank")).toBe(10);
    expect(restMinutes(doc(), "asleep")).toBe(30);

    const set = setRestMinutes(setRestMinutes(doc(), "blank", 12.5), "asleep", 45.01);

    expect(set.idle).toEqual({ blank: 750, asleep: 2701 });
    expect(refusalOf(set)).toBeNull();
  });

  test("each stage stays within the core's bounds and sleep never comes before the blank face", () => {
    expect(setRestMinutes(doc(), "blank", -3).idle.blank).toBe(0);
    expect(setRestMinutes(doc(), "asleep", 5).idle.asleep).toBe(600);
    expect(setRestMinutes(doc(), "asleep", 99_999).idle.asleep).toBe(86_400);

    const pushed = setRestMinutes(doc(), "blank", 40);

    expect(pushed.idle).toEqual({ blank: 2400, asleep: 2400 });
    expect(refusalOf(pushed)).toBeNull();
  });

  test("a rest value past its bounds is refused at its key, worded by its place", () => {
    const wrong = { ...doc(), idle: { blank: 600, asleep: 300 } };

    expect(refusalOf(wrong)).toEqual({ code: "idle", at: [{ idle: "asleep" }], least: 600, most: 86_400 });
    expect(refusalWords(refusalOf(wrong)!, (key) => key)).toBe("face.edit.place.idle.asleep: face.edit.refusal.idle");
  });
});

describe("saving", () => {
  test("sends the document without its version, with the version it was edited from", () => {
    const body = saveBody({ ...doc(), savedAt: 77 }, 77);

    expect(body.basedOn).toBe(77);
    expect(body.document).not.toHaveProperty("savedAt");
  });

  test("a document is changed only where what it draws differs, not its version", () => {
    expect(changed({ ...doc(), savedAt: 5 }, doc())).toBe(false);
    expect(changed(withParts(doc(), { tab: "talk", anchor: 0 }, [dot]), doc())).toBe(true);
  });

  test("a document is not changed by the order its keys were written in", () => {
    const saved = doc();
    const name = FACE_NAMES[0]!;
    const face = saved.faces[name]!;
    const reordered: FaceDocument = {
      ...saved,
      faces: { ...saved.faces, [name]: { corners: face.corners, mouth: face.mouth, marks: face.marks, blush: face.blush, eyes: face.eyes, brows: face.brows } },
    };

    expect(changed(reordered, saved)).toBe(false);
  });

  test("a document the server would refuse is refused here first, and worded from the language pack", () => {
    expect(refusalOf(doc())).toBeNull();

    const refusal = refusalOf(withParts(doc(), { tab: "faces", face: calm, element: "mouth", side: "left" }, [{ ...line, line: { paint: "ink", width: 20 } }]))!;

    expect(refusal).toEqual({ code: "line-width", at: [{ face: calm }, { element: "mouth" }, { part: 1 }], least: 0.2, most: 10 });

    const said: string[] = [];
    const t = (key: string, values?: Record<string, unknown>) => {
      said.push(key);

      return `${key}${values?.n ?? ""}`;
    };

    expect(refusalWords(refusal, t)).toBe(`face.name.${calm} · face.edit.element.mouth · face.edit.place.part1: face.edit.refusal.line-width`);
  });
});
