import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { chromium } from "playwright-core";

import { BROWSER_HOOK_MS, browserReady } from "../support/browser";
import { CLIENT, run, startServer } from "../support/server";

import type { Browser, Page } from "playwright-core";

import type { FaceServer } from "../support/server";

// The line between the editor's canvas and its side panel as the generated screen draws it in a real
// browser (docs/face.md, 「The editor」 and 「The screens' shared style」): one 1px line in the border
// colour on the boundary, laid over the canvas's own border, keeping its colour under the pointer; a
// drag that follows the pointer over the canvas and ends on the release; an arrow key that steps it;
// and no line at all on a phone. Every length is read from the page. Skipped where the browser build
// is not on the machine.

const HANDLE = "[data-split-handle]";
const SETUP_MS = 600_000;
const EDITOR = { name: "tester", password: "test-password" };
const STEP = 16;

interface Words {
  face: { signin: Record<string, string> };
}

interface Boundary {
  handle: { left: number; right: number; width: number; display: string; line: string };
  canvas: { right: number; width: number; border: string; borderWidth: string };
  side: { left: number; borderWidth: string };
  state: string | null;
}

const words = Bun.YAML.parse(await Bun.file(join(CLIENT, "i18n/locales/ko.yaml")).text()) as Words;
const ready = browserReady();
const scratch = mkdtempSync(join(tmpdir(), "bmo-face-edit-split-"));

let server: FaceServer | null = null;
let browser: Browser | null = null;
let page: Page;

beforeAll(async () => {
  if (!ready) return;

  // The screen, generated into the scratch folder as a deployment generates it into the release.
  run(["bun", "x", "nuxi", "generate"], CLIENT, { BMO_FACE_OUTPUT_DIR: scratch });
  server = await startServer({ scratch, screen: join(scratch, "public"), accounts: [EDITOR] });
  browser = await chromium.launch();
  page = await browser.newPage({ viewport: { width: 1280, height: 900 } });

  await page.goto(`${server.base}/edit`);
  await page.getByLabel(words.face.signin.name!).fill(EDITOR.name);
  await page.getByLabel(words.face.signin.password!).fill(EDITOR.password);
  await page.getByRole("button", { name: words.face.signin.submit! }).click();
  await page.locator(HANDLE).waitFor({ state: "attached" });
}, SETUP_MS);

afterAll(async () => {
  await browser?.close();
  await server?.stop();
  rmSync(scratch, { recursive: true, force: true });
}, BROWSER_HOOK_MS);

// The handle, the canvas panel before it and the side panel after it, as the page lays them out.
function boundary(): Promise<Boundary> {
  return page.evaluate((selector) => {
    const handle = document.querySelector(selector) as HTMLElement;
    const canvas = handle.previousElementSibling as HTMLElement;
    const side = handle.nextElementSibling as HTMLElement;
    const at = handle.getBoundingClientRect();
    const canvasAt = canvas.getBoundingClientRect();
    const canvasStyle = getComputedStyle(canvas);

    return {
      handle: {
        left: at.left,
        right: at.right,
        width: at.width,
        display: getComputedStyle(handle).display,
        line: getComputedStyle(handle, "::before").backgroundColor,
      },
      canvas: { right: canvasAt.right, width: canvasAt.width, border: canvasStyle.borderRightColor, borderWidth: canvasStyle.borderRightWidth },
      side: { left: side.getBoundingClientRect().left, borderWidth: getComputedStyle(side).borderLeftWidth },
      state: handle.getAttribute("data-state"),
    };
  }, HANDLE);
}

async function handleCentre(): Promise<{ x: number; y: number }> {
  const box = (await page.locator(HANDLE).boundingBox())!;

  return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
}

describe.skipIf(!ready)("the editor's splitter at a desk's width", () => {
  test("is one 1px line in the border colour, laid over the canvas's own border", async () => {
    const at = await boundary();

    expect(at.handle.width).toBe(1);
    expect(at.handle.line).toBe(at.canvas.border);
    expect(at.canvas.borderWidth).toBe("1px");
    expect(at.handle.left).toBe(at.canvas.right - 1);
    expect(at.handle.right).toBe(at.canvas.right);
    expect(at.side.left).toBe(at.canvas.right);
    expect(at.side.borderWidth).toBe("0px");
  });

  test("keeps its colour under the pointer", async () => {
    const before = (await boundary()).handle.line;
    const { x, y } = await handleCentre();

    await page.mouse.move(x, y);

    expect((await boundary()).handle.line).toBe(before);
  });

  test("follows the pointer over the canvas and ends on the release", async () => {
    const start = (await boundary()).canvas.width;
    const { x, y } = await handleCentre();

    await page.mouse.move(x, y);
    await page.mouse.down();
    await page.mouse.move(x - 60, y, { steps: 4 });
    await page.mouse.move(x - 120, y, { steps: 4 });

    const dragged = await boundary();

    expect(dragged.state).toBe("drag");
    expect(Math.abs(dragged.canvas.width - (start - 120))).toBeLessThan(1);

    await page.mouse.up();
    await page.mouse.move(x - 200, y, { steps: 4 });

    const released = await boundary();

    expect(released.state).toBe("inactive");
    expect(Math.abs(released.canvas.width - (start - 120))).toBeLessThan(1);
    expect(released.handle.width).toBe(1);
    expect(released.handle.right).toBe(released.canvas.right);
  });

  test("steps by the arrow keys", async () => {
    await page.locator(HANDLE).focus();

    const start = (await boundary()).canvas.width;

    await page.keyboard.press("ArrowRight");

    expect(Math.abs((await boundary()).canvas.width - (start + STEP))).toBeLessThan(1);

    await page.keyboard.press("ArrowLeft");

    expect(Math.abs((await boundary()).canvas.width - start)).toBeLessThan(1);
  });
});

describe.skipIf(!ready)("the editor's splitter on a phone", () => {
  test("is not drawn, the canvas taking the screen", async () => {
    await page.setViewportSize({ width: 360, height: 800 });

    const at = await boundary();

    expect(at.handle.display).toBe("none");
    expect(at.handle.width).toBe(0);
    expect(at.canvas.width).toBe(360);
  });
});
