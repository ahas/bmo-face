import { DEFAULT_FACES, EMOTIONS } from "#faces";

import type { FaceDocument, Part, PathNode, Point } from "#faces";

// The parts the editor's tests are written over.

const K = 0.5523;
export const oval = (cx: number, cy: number, rx: number, ry: number): PathNode[] => [
  { anchor: [cx + rx, cy], coming: [0, -ry * K], leaving: [0, ry * K], kind: "smooth" },
  { anchor: [cx, cy + ry], coming: [rx * K, 0], leaving: [-rx * K, 0], kind: "smooth" },
  { anchor: [cx - rx, cy], coming: [0, ry * K], leaving: [0, -ry * K], kind: "smooth" },
  { anchor: [cx, cy - ry], coming: [-rx * K, 0], leaving: [rx * K, 0], kind: "smooth" },
];
export const doc = (): FaceDocument => structuredClone(DEFAULT_FACES);
export const node = (anchor: Point, coming: Point = [0, 0], leaving: Point = [0, 0], kind: PathNode["kind"] = "corner"): PathNode => ({ anchor, coming, leaving, kind });
export const dot: Part = { nodes: oval(30, 30, 4, 3), closed: true, fill: "ink", line: null };
export const line: Part = { nodes: [node([10, 10], [-3, -4], [3, 4], "smooth"), node([20, 20], [-3, 0], [3, 0], "smooth"), node([30, 10], [-3, 4], [3, -4], "smooth")], closed: false, fill: null, line: { paint: "ink", width: 0.8 } };
export const smooth: Part = { nodes: [node([10, 40]), node([30, 40], [-5, 0], [5, 0], "smooth"), node([50, 40])], closed: false, fill: null, line: { paint: "ink", width: 2 } };
export const mouth: Part = { nodes: oval(50, 52, 7, 4), closed: true, fill: "mouth", line: { paint: "ink", width: 0.8 } };
export const [calm, joy, sad] = [EMOTIONS[0], EMOTIONS[1], EMOTIONS[2]];
