import { describe, expect, test } from "bun:test";

import { newInside, newPart, partsDrawing } from "#core";
import { DEFAULT_FACES, LIMITS } from "#faces";

import { refusalOf, withParts } from "../../app/domain/edit";
import { addInside, addNode, handlesOf, moveHandle, onScreen, reachOf, removeNode, setClosed, setSmooth } from "../../app/domain/part";
import { doc, dot, joy, line, mouth, node, oval, smooth } from "../support/parts";

import type { Part, Point } from "#faces";

/** Points along a part as the core draws it. */
const samples = (part: Part): Point[] =>
  partsDrawing([part], DEFAULT_FACES.colors).paint[0]!.path.curves.flatMap(([, , , , x, y]) => [[x, y] as Point]);

// One part's changes (docs/face.md, 「The editor」).
describe("the handles", () => {
  test("every anchor has one; the chosen node also shows the ends of its handles, but none of no length", () => {
    expect(handlesOf(smooth).map(({ node: at, kind }) => `${at}${kind}`)).toEqual(["0anchor", "1anchor", "2anchor"]);
    expect(handlesOf(smooth, 1).slice(3)).toEqual([
      { node: 1, kind: "coming", at: [25, 40] },
      { node: 1, kind: "leaving", at: [35, 40] },
    ]);
    expect(handlesOf(smooth, 0)).toHaveLength(3);
  });

  test("dragging an anchor carries its handles, stopping where one would leave the screen", () => {
    expect(moveHandle(smooth, { node: 1, kind: "anchor" }, [32.34, 45])).toMatchObject({ nodes: [{}, { anchor: [32.3, 45], coming: [-5, 0], leaving: [5, 0] }, {}] });
    expect(moveHandle(smooth, { node: 1, kind: "anchor" }, [99, 80]).nodes[1]!.anchor).toEqual([95, 75]);
  });

  test("dragging a handle's end on a smooth node turns the other to stay on its line, keeping its length", () => {
    const moved = moveHandle(smooth, { node: 1, kind: "leaving" }, [30, 50]).nodes[1]!;

    expect(moved.leaving).toEqual([0, 10]);
    expect(moved.coming).toEqual([0, -5]);
  });

  test("on a corner, a handle moves alone", () => {
    const cornered = setSmooth(smooth, 1, false);

    expect(moveHandle(cornered, { node: 1, kind: "leaving" }, [30, 50]).nodes[1]).toMatchObject({ leaving: [0, 10], coming: [-5, 0] });
  });

  test("a handle's end never leaves the screen, and the other is shortened to its edge", () => {
    const edge: Part = { ...smooth, nodes: [node([10, 40]), node([2, 40], [-1, 0], [1, 0], "smooth"), node([50, 40])] };
    const moved = moveHandle(edge, { node: 1, kind: "leaving" }, [20, 40]).nodes[1]!;

    expect(moved.leaving).toEqual([18, 0]);
    expect(moved.coming).toEqual([-1, 0]);
    expect(moveHandle(edge, { node: 1, kind: "coming" }, [-8, 40]).nodes[1]).toMatchObject({ coming: [-2, 0], leaving: [1, 0] });
  });

  test("what moves lands on a tenth", () => {
    expect(onScreen([-3, 33.333])).toEqual([0, 33.3]);
    expect(moveHandle(smooth, { node: 1, kind: "coming" }, [21.26, 43.33]).nodes[1]!.coming).toEqual([-8.7, 3.3]);
  });

  test("handles close together are each reached where they stand; apart, a finger's width", () => {
    const small = handlesOf({ ...dot, nodes: oval(30, 30, 1.6, 1.6) });
    const tiny = handlesOf({ ...dot, nodes: oval(30, 30, 0.5, 0.5) });

    expect(reachOf(small, 0)).toBeCloseTo((1.6 * Math.SQRT2) / 2);
    expect(reachOf(tiny, 0)).toBeCloseTo(0.8);
    expect(reachOf(handlesOf(line), 1)).toBe(3.5);
    expect(reachOf(handlesOf(line), 1, 6)).toBeCloseTo(6);
  });
});

describe("smooth and corner", () => {
  test("made smooth, the coming handle turns opposite the leaving one and keeps its own length", () => {
    const bent: Part = { ...smooth, nodes: [node([10, 40]), node([30, 40], [0, -3], [4, 0]), node([50, 40])] };

    expect(setSmooth(bent, 1, true).nodes[1]).toEqual({ anchor: [30, 40], coming: [-3, 0], leaving: [4, 0], kind: "smooth" });
  });

  test("a coming handle of no length takes the leaving one's", () => {
    const half: Part = { ...smooth, nodes: [node([10, 40]), node([30, 40], [0, 0], [4, 3]), node([50, 40])] };

    expect(setSmooth(half, 1, true).nodes[1]).toMatchObject({ coming: [-4, -3], leaving: [4, 3] });
  });

  test("a sharp corner is pulled out to the handles of the smooth run through its part's anchors", () => {
    const sharp: Part = { ...smooth, nodes: [node([10, 40]), node([30, 46]), node([50, 40])] };

    expect(setSmooth(sharp, 1, true).nodes[1]).toEqual({ anchor: [30, 46], coming: [-6.7, 0], leaving: [6.7, 0], kind: "smooth" });
    // The end of an open run leaves along the parabola its three points make: an arc, not a bend.
    expect(setSmooth(sharp, 0, true).nodes[0]).toMatchObject({ coming: [-6.7, -4], leaving: [6.7, 4] });
  });

  test("made a corner, the handles stay where they are", () => {
    expect(setSmooth(smooth, 1, false).nodes[1]).toEqual({ ...smooth.nodes[1]!, kind: "corner" });
  });
});

describe("nodes added and removed", () => {
  const onDrawing = (before: Part, after: Part) => {
    const was = partsDrawing([before], DEFAULT_FACES.colors).paint[0]!.path;
    const fine = Array.from({ length: was.curves.length * 50 + 1 }, (_, step) => step / 50).map((at) => {
      const index = Math.min(was.curves.length - 1, Math.floor(at));
      const [c1x, c1y, c2x, c2y, x, y] = was.curves[index]!;
      const [sx, sy] = index === 0 ? was.start : was.curves[index - 1]!.slice(4);
      const t = at - index;
      const u = 1 - t;

      return [u * u * u * sx! + 3 * u * u * t * c1x + 3 * u * t * t * c2x + t * t * t * x, u * u * u * sy! + 3 * u * u * t * c1y + 3 * u * t * t * c2y + t * t * t * y];
    });

    for (const point of samples(after)) {
      expect(Math.min(...fine.map(([x, y]) => Math.hypot(x! - point[0], y! - point[1])))).toBeLessThan(0.05);
    }
  };

  test("a node is added after the chosen one at the middle of the segment it leaves by, the drawing unchanged", () => {
    const { part, chosen } = addNode(line, 0);

    expect(part.nodes).toHaveLength(4);
    expect(chosen).toBe(1);
    expect(part.nodes[1]!.kind).toBe("smooth");
    onDrawing(line, part);
  });

  test("at the end of an open path, the segment coming into it is cut", () => {
    const { part, chosen } = addNode(line, 2);

    expect(chosen).toBe(2);
    expect(part.nodes[3]!.anchor).toEqual([30, 10]);
    onDrawing(line, part);
  });

  test("on a closed path, the last node's segment runs back to the first", () => {
    const { part, chosen } = addNode(dot, 3);

    expect(chosen).toBe(4);
    expect(part.nodes).toHaveLength(5);
    onDrawing(dot, part);
  });

  test("none is added past the limit, and nodes are removed down to two", () => {
    const full: Part = { ...line, nodes: Array.from({ length: LIMITS.maxNodes }, (_, at) => node([at, 10])) };

    expect(addNode(full, 3).part).toBe(full);
    expect(removeNode(line, 1).nodes.map((own) => own.anchor)).toEqual([[10, 10], [30, 10]]);
    expect(removeNode(removeNode(line, 1), 0).nodes).toHaveLength(2);
  });
});

describe("open and closed", () => {
  test("opening drops the fill, and a part with no line takes its fill's paint as one", () => {
    expect(setClosed(dot, false)).toMatchObject({ closed: false, fill: null, line: { paint: "ink", width: 1 } });
    expect(setClosed(mouth, false)).toMatchObject({ closed: false, fill: null, line: { paint: "ink", width: 0.8 } });
  });

  test("a part with anything inside it is not opened", () => {
    expect(setClosed(addInside(mouth, "teeth"), false)).toBeNull();
  });

  test("closing keeps the part's paints", () => {
    expect(setClosed(line, true)).toEqual({ ...line, closed: true });
  });
});

describe("new parts", () => {
  test("an oval and a line bring their own paints, whatever element they go in", () => {
    expect(newPart("oval")).toMatchObject({ closed: true, fill: "ink", line: null });
    expect(newPart("line")).toMatchObject({ closed: false, fill: null, line: { paint: "ink", width: 0.8 } });
  });

  test("inside an opening, each part comes in its own paint, the teeth along its top and the tongue from its bottom", () => {
    const top = (part: Part) => Math.min(...part.nodes.map((own) => own.anchor[1]));

    expect(newInside("teeth", mouth)).toMatchObject({ closed: true, fill: "light", line: null });
    expect(top(newInside("teeth", mouth))).toBeLessThan(48);
    expect(newInside("lowerTeeth", mouth).fill).toBe("light");
    expect(top(newInside("lowerTeeth", mouth))).toBeGreaterThan(50);
    expect(newInside("tongue", mouth).fill).toBe("tongue");
    expect(newInside("tongueLight", mouth).fill).toBe("tongueLight");
    expect(newInside("shine", dot).fill).toBe("light");
  });

  test("every new part is one the check takes, in any element or anchor", () => {
    const opening = (["teeth", "lowerTeeth", "tongueLight", "tongue"] as const).reduce(addInside, mouth);

    for (const target of [{ tab: "talk", anchor: 1 }, { tab: "faces", face: joy, element: "blush", side: "left" }] as const) {
      expect(refusalOf(withParts(doc(), target, [newPart("oval"), newPart("line"), opening]))).toBeNull();
    }
  });

  test("parts go inside a closed part only, up to its limit", () => {
    let full = mouth;

    for (let i = 0; i < 10; i++) full = addInside(full, "tongue");
    expect(full.inside).toHaveLength(LIMITS.inside);
    expect(addInside(line, "teeth")).toBe(line);
  });
});
