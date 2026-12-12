import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { chromium } from "playwright-core";

import { checkFaceDocument } from "#faces";

import { BROWSER_HOOK_MS, browserReady } from "../support/browser";
import { CLIENT, run, startServer } from "../support/server";

import type { Browser, Page } from "playwright-core";

import type { FaceServer } from "../support/server";

// The display as the generated screen draws it in a real browser (docs/face.md, 「Showing on any
// screen」): a document its own check refuses leaves the face drawn standing, and the notice at the top
// of the screen says why the check refused it. Which document is kept is the served module's own test;
// this file holds what only the page shows. Skipped where the browser build is not on the machine.

const SETUP_MS = 600_000;
const NOTICE = "[role=status]";
const TOKEN_KEY = "bmo-face.token";

interface Words {
  face: { refused: string; edit: { refusal: Record<string, string> } };
}

const words = Bun.YAML.parse(await Bun.file(join(CLIENT, "i18n/locales/ko.yaml")).text()) as Words;
const ready = browserReady();
const scratch = mkdtempSync(join(tmpdir(), "bmo-face-display-refusal-"));

let server: FaceServer | null = null;
let browser: Browser | null = null;
let page: Page;
let refusing = false;

beforeAll(async () => {
  if (!ready) return;

  // The screen, generated into the scratch folder as a deployment generates it into the release.
  run(["bun", "x", "nuxi", "generate"], CLIENT, { BMO_FACE_OUTPUT_DIR: scratch });
  server = await startServer({ scratch, screen: join(scratch, "public") });
  browser = await chromium.launch();
  page = await browser.newPage({ viewport: { width: 1280, height: 720 } });

  // A screen already signed in, whose saves stream says nothing until the test makes it say a save.
  await page.addInitScript((key) => localStorage.setItem(key, "tester-token"), TOKEN_KEY);
  await page.route("**/api/faces/events", (route) =>
    route.fulfill({
      status: 200,
      contentType: "text/event-stream",
      body: refusing ? 'retry: 100\nevent: faces\ndata: {"savedAt": 4102444800000}\n\n' : "retry: 100\nevent: keep\ndata: {}\n\n",
    }),
  );
  await page.route("**/api/faces", async (route) => {
    if (!refusing) return route.fallback();

    const served = await (await route.fetch()).json();

    // A colour that is no colour: the check the display runs refuses it, whatever the server holds.
    return route.fulfill({ json: { ...served, colors: { ...served.colors, body: "red" }, savedAt: 4102444800000 } });
  });
  await page.goto(`${server.base}/`);
  await page.locator("main[data-face]:not([data-face=''])").waitFor();
}, SETUP_MS);

afterAll(async () => {
  // The event stream keeps answering, so a read of the faces may still be under way as the page goes.
  if (browser) await page.unrouteAll({ behavior: "ignoreErrors" });
  await browser?.close();
  await server?.stop();
  rmSync(scratch, { recursive: true, force: true });
}, BROWSER_HOOK_MS);

describe.skipIf(!ready)("the display", () => {
  test("keeps the face it draws and says why the check refused the document that arrived", async () => {
    const served = await (await fetch(`${server!.base}/api/faces`)).json();
    const refusal = checkFaceDocument({ ...served, colors: { ...served.colors, body: "red" } });

    expect("refusal" in refusal).toBe(true);

    refusing = true;

    const notice = page.locator(NOTICE);

    await notice.waitFor();

    const said = await notice.innerText();
    const code = "refusal" in refusal ? refusal.refusal.code : "";

    expect(said).toContain(words.face.refused);
    expect(said).toContain(words.face.edit.refusal[code]!);
    expect(await page.locator("main svg[role=img]").count()).toBe(1);
    expect(await page.locator("main").getAttribute("data-face")).not.toBe("");
  });
});
