import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { chromium } from "playwright-core";

import { FALLBACK_FACE } from "#faces";

import { BROWSER_HOOK_MS, browserReady } from "../support/browser";
import { CLIENT, run, startServer } from "../support/server";

import type { Browser, Page } from "playwright-core";

import type { FaceDocument } from "#faces";
import type { FaceServer } from "../support/server";

// The editor's save on the generated screen in a real browser (docs/face.md, 「The editor」): signed in,
// a part added and saved is in the document the server answers. Skipped where the browser build is not
// on the machine.

const SETUP_MS = 600_000;
const EDITOR = { name: "tester", password: "test-password" };

interface Words {
  face: {
    signin: Record<string, string>;
    edit: { action: Record<string, string> };
  };
}

const words = Bun.YAML.parse(await Bun.file(join(CLIENT, "i18n/locales/ko.yaml")).text()) as Words;
const ready = browserReady();
const scratch = mkdtempSync(join(tmpdir(), "bmo-face-save-"));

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
}, SETUP_MS);

afterAll(async () => {
  await browser?.close();
  await server?.stop();
  rmSync(scratch, { recursive: true, force: true });
}, BROWSER_HOOK_MS);

async function served(): Promise<FaceDocument & { savedAt: number }> {
  return (await (await fetch(`${server!.base}/api/faces`)).json()) as FaceDocument & { savedAt: number };
}

// The parts of the target the editor opens first.
const opened = (document: FaceDocument) => document.faces[FALLBACK_FACE]!.eyes.left;

describe.skipIf(!ready)("the editor", () => {
  test("signs in, and saves a part it adds", async () => {
    const before = await served();
    const button = (name: string) => page.getByRole("button", { name, exact: true });

    await page.goto(`${server!.base}/edit`);
    await page.getByLabel(words.face.signin.name!).fill(EDITOR.name);
    await page.getByLabel(words.face.signin.password!).fill(EDITOR.password);
    await button(words.face.signin.submit!).click();

    await button(words.face.edit.action.add_part!).click();
    await page.getByRole("menuitem", { name: words.face.edit.action.add_oval!, exact: true }).click();

    const answered = page.waitForResponse((response) => response.request().method() === "PUT" && response.url().endsWith("/api/faces"));

    await button(words.face.edit.action.save!).click();
    expect((await answered).status()).toBe(200);

    const after = await served();

    expect(after.savedAt).toBeGreaterThan(0);
    expect(opened(after).length).toBe(opened(before).length + 1);
  }, 60_000);
});
