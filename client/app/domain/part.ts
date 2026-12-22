import { addNode as coreAddNode, newInside, smoothHandles } from "#core";
import { LIMITS, SCREEN } from "#faces";

import type { NewInside } from "#core";
import type { Part, PathNode, Point } from "#faces";

// One part as the editor changes it (docs/face.md, 「The editor」): the handles it is dragged by, and
// every change to it as a new part. The geometry of a change — a node added, a smooth node's handles,
// a part inside — is the face's core's.

/** A handle on a part: a node's anchor, or the end of one of its two handles. */
export interface Handle {
  node: number;
  kind: "anchor" | "coming" | "leaving";
}

/** A handle and where it stands on the screen. */
export interface HandleAt extends Handle {
  at: Point;
}

export function within(value: number, least: number, most: number): number {
  return Math.min(most, Math.max(least, value));
}

const round = (value: number) => Math.round(value * 10) / 10;
const add = ([ax, ay]: Point, [bx, by]: Point): Point => [ax + bx, ay + by];
const length = ([x, y]: Point) => Math.hypot(x, y);
const isNothing = (offset: Point) => length(offset) === 0;

/** A point held inside the screen, to a tenth. */
export function onScreen([x, y]: Point): Point {
  return [round(within(x, 0, SCREEN.width)), round(within(y, 0, SCREEN.height))];
}

/** The offset from an anchor to the point a handle's end lands on, to a tenth, and on the screen. */
function offsetTo(anchor: Point, to: Point): Point {
  const end = onScreen(to);
  // An anchor on a tenth gives an offset on a tenth; one that is not (a converted document's) keeps
  // the exact difference, so the end still lands on the screen. Adding zero turns −0 into 0.
  const step = (axis: 0 | 1) => {
    const difference = end[axis] - anchor[axis];

    return (round(anchor[axis]) === anchor[axis] ? round(difference) : difference) + 0;
  };

  return [step(0), step(1)];
}

/** A handle turned to point along `direction`, `size` long, its end shortened to the screen's edge. */
function along(anchor: Point, direction: Point, size: number): Point {
  const unit = length(direction);

  if (unit === 0 || size === 0) {
    return [0, 0];
  }

  const [dx, dy] = [(direction[0] / unit) * size, (direction[1] / unit) * size];
  const room = (at: number, step: number, most: number) => (step < 0 ? at / -step : step > 0 ? (most - at) / step : Infinity);
  const share = Math.max(0, Math.min(1, room(anchor[0], dx, SCREEN.width), room(anchor[1], dy, SCREEN.height)));

  return offsetTo(anchor, [anchor[0] + dx * share, anchor[1] + dy * share]);
}

/**
 * The handles a part is dragged by: every node's anchor, and for the chosen node the ends of its two
 * handles — a handle of no length shows none.
 */
export function handlesOf(part: Part, chosen: number | null = null): HandleAt[] {
  const handles: HandleAt[] = part.nodes.map((node, index) => ({ node: index, kind: "anchor", at: node.anchor }));
  const node = chosen === null ? undefined : part.nodes[chosen];

  if (chosen !== null && node !== undefined) {
    for (const kind of ["coming", "leaving"] as const) {
      if (!isNothing(node[kind])) {
        handles.push({ node: chosen, kind, at: add(node.anchor, node[kind]) });
      }
    }
  }

  return handles;
}

// How far a handle can be taken hold of from, in the screen's units: a finger's width where there is
// room — the canvas says how many units that is at the size it is drawn — and never past halfway to
// the part's nearest other handle, so two handles close together are each still reached where they
// stand.
const REACH = 3.5;
const LEAST_REACH = 0.8;

export function reachOf(handles: HandleAt[], index: number, most: number = REACH): number {
  const own = handles[index];

  if (own === undefined) {
    return REACH;
  }

  let nearest = Number.POSITIVE_INFINITY;

  for (const other of handles) {
    if (other !== own) {
      nearest = Math.min(nearest, Math.hypot(other.at[0] - own.at[0], other.at[1] - own.at[1]));
    }
  }

  return Math.max(LEAST_REACH, Math.min(most, nearest / 2));
}

/** The node's anchor moved to a point; its handles come along, and it stops where one would leave the screen. */
function movedAnchor(node: PathNode, to: Point): Point {
  const offsets = [[0, 0], node.coming, node.leaving];
  const tenthUp = (value: number) => Math.ceil(value * 10 - 1e-9) / 10;
  const tenthDown = (value: number) => Math.floor(value * 10 + 1e-9) / 10;
  const bound = (axis: 0 | 1, most: number, value: number) => {
    const low = tenthUp(Math.max(...offsets.map((offset) => -offset[axis]!)));
    const high = tenthDown(most - Math.max(...offsets.map((offset) => offset[axis]!)));

    return within(round(value), low, high);
  };

  return [bound(0, SCREEN.width, to[0]), bound(1, SCREEN.height, to[1])];
}

/**
 * The part with one handle dragged to a point. An anchor carries its handles; a handle's end moves
 * that handle, and on a smooth node the other handle turns to stay on the same line, keeping its
 * own length. Nothing leaves the screen, and what moves lands on a tenth.
 */
export function moveHandle(part: Part, handle: Handle, to: Point): Part {
  const node = part.nodes[handle.node];

  if (node === undefined) {
    return part;
  }

  let moved: PathNode;

  if (handle.kind === "anchor") {
    moved = { ...node, anchor: movedAnchor(node, to) };
  } else {
    const offset = offsetTo(node.anchor, to);
    const other = handle.kind === "coming" ? "leaving" : "coming";

    moved = { ...node, [handle.kind]: offset };

    if (node.kind === "smooth" && !isNothing(offset)) {
      moved[other] = along(node.anchor, [-offset[0], -offset[1]], length(node[other]));
    }
  }

  return { ...part, nodes: part.nodes.map((own, index) => (index === handle.node ? moved : own)) };
}

/**
 * The part with a node made smooth or a corner. Made smooth, its coming handle turns to stand
 * opposite its leaving one, keeping its length or taking the leaving one's where it had none; a node
 * with both handles at nothing takes the handles of the smooth run through its part's anchors.
 */
export function setSmooth(part: Part, index: number, smooth: boolean): Part {
  const node = part.nodes[index];

  if (node === undefined) {
    return part;
  }

  let changedNode: PathNode = { ...node, kind: smooth ? "smooth" : "corner" };

  if (smooth) {
    const { anchor, coming, leaving } = node;

    if (!isNothing(leaving)) {
      changedNode = { ...changedNode, coming: along(anchor, [-leaving[0], -leaving[1]], length(isNothing(coming) ? leaving : coming)) };
    } else if (!isNothing(coming)) {
      changedNode = { ...changedNode, leaving: along(anchor, [-coming[0], -coming[1]], length(coming)) };
    } else {
      const [coming, leaving] = smoothHandles(part, index) ?? [
        [0, 0],
        [0, 0],
      ];

      changedNode = { ...changedNode, coming: along(anchor, coming, length(coming)), leaving: along(anchor, leaving, length(leaving)) };
    }
  }

  return { ...part, nodes: part.nodes.map((own, place) => (place === index ? changedNode : own)) };
}

/**
 * The part with a node added after the chosen one by cutting the segment it leaves by at its middle
 * — at the end of an open path, the segment coming into it — which leaves the drawing as it was.
 * `chosen` is the new node. A part at its limit is left as it stands.
 */
export function addNode(part: Part, index: number): { part: Part; chosen: number } {
  if (part.nodes.length >= LIMITS.maxNodes || index < 0 || index >= part.nodes.length) {
    return { part, chosen: index };
  }

  return coreAddNode(part, index);
}

/** The part with a node taken out, down to two. */
export function removeNode(part: Part, index: number): Part {
  if (part.nodes.length <= LIMITS.minNodes) {
    return part;
  }

  return { ...part, nodes: part.nodes.filter((_, place) => place !== index) };
}

/**
 * The part opened or closed. Opening drops the fill, a part with no line taking its fill's paint as
 * one; a part with anything inside it is not opened, and null says so.
 */
export function setClosed(part: Part, closed: boolean): Part | null {
  if (closed) {
    return { ...part, closed: true };
  }

  if ((part.inside ?? []).length > 0) {
    return null;
  }

  const line = part.line ?? (part.fill === null ? null : { paint: part.fill, width: 1 });

  return { ...part, closed: false, fill: null, line };
}

/** The part with a new part inside it; an open part, or one holding as many as it may, is left as it stands. */
export function addInside(part: Part, kind: NewInside): Part {
  const inside = part.inside ?? [];

  if (!part.closed || inside.length >= LIMITS.inside) {
    return part;
  }

  return { ...part, inside: [...inside, newInside(kind, part)] };
}
