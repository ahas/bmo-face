import { measureAnchor, mirrorParts } from "#core";
import { checkFaceDocument, FALLBACK_FACE, LIMITS, PAIR_ELEMENTS, REST_MOST } from "#faces";

import { within } from "./part";

import type { Anchor, Element, EyeVoice, Face, FaceDocument, FaceName, IdleStages, Pair, PairElement, Part, Point, Refusal, Side, Tuning } from "#faces";

// The editor's own logic for the document, kept apart from its screen (docs/face.md, 「The editor」):
// which parts are being edited, the talking set, the rest and the save, every change as a new
// document. What changes one part stands in `part.ts`.

/** What is being edited: one side of a face's paired element or its other element, or one anchor of the talking set. */
export type EditTarget = { tab: "faces"; face: FaceName; element: Element; side: Side } | { tab: "talk"; anchor: number };

export const isPair = (element: Element): element is PairElement => PAIR_ELEMENTS.includes(element);

/** The face a target edits, made from the fallback face where the document lacks it. */
function faceOf(document: FaceDocument, name: FaceName): Face {
  return document.faces[name] ?? structuredClone(document.faces[FALLBACK_FACE] as Face);
}

/** Whether the target is a right side drawn as the left reflected, which is not edited on its own. */
export function isMirrored(document: FaceDocument, target: EditTarget): boolean {
  if (target.tab !== "faces" || !isPair(target.element)) {
    return false;
  }

  return faceOf(document, target.face)[target.element].right === null;
}

export function partsOf(document: FaceDocument, target: EditTarget): Part[] {
  if (target.tab === "talk") {
    return document.talk.anchors[target.anchor]?.parts ?? [];
  }

  const face = document.faces[target.face];

  if (face === undefined) {
    return [];
  }

  if (!isPair(target.element)) {
    return face[target.element as "mouth" | "marks"];
  }

  const pair: Pair = face[target.element];

  return target.side === "left" ? pair.left : (pair.right ?? mirrorParts(pair.left));
}

/** The document with the target's parts replaced. A face the document lacks is made from the fallback first. */
export function withParts(document: FaceDocument, target: EditTarget, parts: Part[]): FaceDocument {
  if (target.tab === "talk") {
    return withAnchor(document, target.anchor, (anchor) => ({ ...anchor, parts }));
  }

  const face = faceOf(document, target.face);
  const element = isPair(target.element) ? { ...face[target.element], [target.side]: parts } : parts;

  return { ...document, faces: { ...document.faces, [target.face]: { ...face, [target.element]: element } } };
}

/** The document with a face's paired element mirrored, the right dropped; or drawn apart, the right the left reflected to edit on its own. */
export function setMirrored(document: FaceDocument, name: FaceName, element: PairElement, mirrored: boolean): FaceDocument {
  const face = faceOf(document, name);
  const pair = face[element];
  const right = mirrored ? null : (pair.right ?? mirrorParts(pair.left));

  return { ...document, faces: { ...document.faces, [name]: { ...face, [element]: { ...pair, right } } } };
}

/** The document with how far a face's eyes move with the gaze set, each way held to the limit. */
export function setReach(document: FaceDocument, name: FaceName, reach: Point): FaceDocument {
  const face = faceOf(document, name);
  const held = reach.map((value) => within(value, 0, LIMITS.maxReach)) as Point;

  return { ...document, faces: { ...document.faces, [name]: { ...face, eyes: { ...face.eyes, reach: held } } } };
}

/** The document with how far a face's eyes answer the voice set, each held between nought and the most an eye may. */
export function setEyeVoice(document: FaceDocument, name: FaceName, voice: EyeVoice): FaceDocument {
  const face = faceOf(document, name);
  const held = Object.fromEntries(Object.entries(voice).map(([key, value]) => [key, within(value, 0, LIMITS.maxEyeVoice)])) as EyeVoice;

  return { ...document, faces: { ...document.faces, [name]: { ...face, eyes: { ...face.eyes, voice: held } } } };
}

/** The document with how far a face's talking mouth lifts its corners set, held from −1 to 1. */
export function setCorners(document: FaceDocument, name: FaceName, corners: number): FaceDocument {
  return { ...document, faces: { ...document.faces, [name]: { ...faceOf(document, name), corners: within(corners, -1, 1) } } };
}

/** A face's parts in the order they are drawn, both sides of a pair drawn out, leaving out one element's side or a whole element. */
export function faceParts(face: Face, except: { element: Element; side: Side | null } | null = null): Part[] {
  const order: Element[] = ["blush", "eyes", "brows", "mouth", "marks"];

  return order.flatMap((element) => {
    if (!isPair(element)) {
      return except?.element === element ? [] : face[element as "mouth" | "marks"];
    }

    const pair: Pair = face[element];
    const sides: [Side, Part[]][] = [
      ["left", pair.left],
      ["right", pair.right ?? mirrorParts(pair.left)],
    ];

    return sides.flatMap(([side, parts]) => (except?.element === element && (except.side === null || except.side === side) ? [] : parts));
  });
}

// ---------------------------------------------------------------------------------------------
// The talking mouth set and saving.

/** The document with one anchor of the talking set changed. */
function withAnchor(document: FaceDocument, index: number, change: (anchor: Anchor) => Anchor): FaceDocument {
  return { ...document, talk: { ...document.talk, anchors: document.talk.anchors.map((anchor, place) => (place === index ? change(anchor) : anchor)) } };
}

/** How much more open a copy of an anchor stands than the anchor it copies. */
const COPY_STEP = 0.05;

/** A place on the talking set's plane held to its square and to a thousandth. */
function placeOf(at: Point): Point {
  return at.map((value) => Math.round(within(value, 0, 1) * 1000) / 1000) as Point;
}

/**
 * The talking set with an anchor added after the given one: a copy of it standing a twentieth more open,
 * or less where that would pass the top (docs/face.md, 「The editor」); none past the limit.
 */
export function addAnchor(document: FaceDocument, after: number): FaceDocument {
  const { anchors } = document.talk;
  const copied = anchors[after];

  if (copied === undefined || anchors.length >= LIMITS.anchors) {
    return document;
  }

  const open = copied.at[0] + COPY_STEP > 1 ? copied.at[0] - COPY_STEP : copied.at[0] + COPY_STEP;
  const added: Anchor = { ...structuredClone(copied), at: placeOf([open, copied.at[1]]) };

  return { ...document, talk: { ...document.talk, anchors: anchors.toSpliced(after + 1, 0, added) } };
}

/** The talking set with an anchor removed; never its last. */
export function removeAnchor(document: FaceDocument, index: number): FaceDocument {
  const { anchors } = document.talk;

  return anchors.length <= 1 ? document : { ...document, talk: { ...document.talk, anchors: anchors.filter((_, place) => place !== index) } };
}

/** The talking set with where an anchor stands set, how open and how wide, each held from nought to one. */
export function setAnchorPlace(document: FaceDocument, index: number, at: Point): FaceDocument {
  return withAnchor(document, index, (anchor) => ({ ...anchor, at: placeOf(at) }));
}

/** The talking set with whether an anchor's teeth stand together set. */
export function setAnchorTeeth(document: FaceDocument, index: number, teeth: boolean): FaceDocument {
  return withAnchor(document, index, (anchor) => ({ ...anchor, teeth }));
}

/** The talking set with an anchor placed where its drawing measures (docs/face.md, 「The talking set」); unchanged for a drawing of nothing. */
export function placeMeasured(document: FaceDocument, index: number): FaceDocument {
  const measured = measureAnchor(document.talk.anchors[index]?.parts ?? []);

  return measured === null ? document : withAnchor(document, index, (anchor) => ({ ...anchor, at: measured.at, teeth: measured.teeth }));
}

/** The talking set with one tuning value set: a number, a span of two, or the switch. */
export function setTuning(document: FaceDocument, key: string, value: Tuning[string]): FaceDocument {
  return { ...document, talk: { ...document.talk, tuning: { ...document.talk.tuning, [key]: value } } };
}

/** A rest stage the editor sets, by its key in the document's `idle`. */
export type RestStage = keyof IdleStages;

/** The longest a rest stage may wait, in the minutes the editor shows. */
export const REST_MOST_MINUTES = REST_MOST / 60;

/** A rest stage as the editor shows it, in minutes. */
export function restMinutes(document: FaceDocument, stage: RestStage): number {
  return document.idle[stage] / 60;
}

/**
 * The document with one rest stage set from minutes, kept as the whole second nearest them within the
 * core's bounds: the blank face from nought, sleep from the blank face on. A blank face set past sleep
 * carries sleep up with it.
 */
export function setRestMinutes(document: FaceDocument, stage: RestStage, minutes: number): FaceDocument {
  const { blank, asleep } = document.idle;

  if (stage === "asleep") {
    return { ...document, idle: { blank, asleep: within(Math.round(minutes * 60), blank, REST_MOST) } };
  }

  const held = within(Math.round(minutes * 60), 0, REST_MOST);

  return { ...document, idle: { blank: held, asleep: Math.max(asleep, held) } };
}

/** What a save sends: the document without its version, and the version it was edited from. */
export function saveBody(document: FaceDocument, basedOn: number): { document: Omit<FaceDocument, "savedAt">; basedOn: number } {
  const { savedAt: _version, ...rest } = document;

  return { document: rest, basedOn };
}

/**
 * A value with every object's keys in one order, so two documents written by different hands are
 * compared by what they hold. The server hands a saved document back with its keys in the order
 * its check writes them, which is not always the order a screen built one in.
 */
function ordered(value: unknown): unknown {
  if (Array.isArray(value)) {
    return value.map(ordered);
  }

  if (value !== null && typeof value === "object") {
    return Object.fromEntries(
      Object.keys(value as Record<string, unknown>)
        .sort()
        .map((key) => [key, ordered((value as Record<string, unknown>)[key])]),
    );
  }

  return value;
}

/** Whether the edited document differs from the one saved. */
export function changed(edited: FaceDocument, saved: FaceDocument): boolean {
  return JSON.stringify(ordered(saveBody(edited, 0).document)) !== JSON.stringify(ordered(saveBody(saved, 0).document));
}

/** Why the edited document would be refused, checked here before it is sent; null for one that passes. */
export function refusalOf(document: FaceDocument): Refusal | null {
  const checked = checkFaceDocument(saveBody(document, 0).document);

  return "refusal" in checked ? checked.refusal : null;
}

/** The words of a refusal: where it was met, from the outside in, and why, each from the language pack. */
export function refusalWords(refusal: Refusal, t: (key: string, values?: Record<string, unknown>) => string): string {
  const place = (at: Refusal["at"][number]): string => {
    if ("face" in at) return t(`face.name.${at.face}`);
    if ("element" in at) return t(`face.edit.element.${at.element}`);
    if ("side" in at) return t(`face.edit.side.${at.side}`);
    if ("color" in at) return t("face.edit.place.color", { name: at.color });
    if ("tuning" in at) return t(`face.edit.tuning.key.${at.tuning}`);
    if ("idle" in at) return t(`face.edit.place.idle.${at.idle}`);

    const [kind, n] = Object.entries(at)[0] as [string, number];

    return t(`face.edit.place.${kind}`, { n });
  };
  const why = t(`face.edit.refusal.${refusal.code}`, { least: refusal.least, most: refusal.most, name: refusal.name });

  return refusal.at.length === 0 ? why : `${refusal.at.map(place).join(" · ")}: ${why}`;
}
