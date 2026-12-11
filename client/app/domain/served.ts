import { checkFaceDocument } from "#faces";

import type { FaceDocument, Refusal } from "#faces";

// What the server serves a display, taken only when this display can draw it (docs/face.md,
// 「Showing on any screen」): the expression document, and the build of the screen itself.

/**
 * Whether a display running build `runningId` stands behind the screen the server serves now, as
 * the served build manifest names it. A manifest that names no build reloads nothing.
 */
export function shouldReload(runningId: string, manifest: unknown): boolean {
  if (typeof manifest !== "object" || manifest === null) {
    return false;
  }

  const { id } = manifest as { id?: unknown };

  return typeof id === "string" && id !== "" && id !== runningId;
}

/** What a display draws after a document arrived, and why the arrived one was not taken, where it was not. */
export interface KeptDocument {
  document: FaceDocument | null;
  refusal: Refusal | null;
}

/** The document to draw: what arrived when this display's own check passes it, else the one drawn now and the check's refusal. */
export function keptDocument(drawn: FaceDocument | null, arrived: unknown): KeptDocument {
  const checked = checkFaceDocument(arrived);

  if ("refusal" in checked) {
    return { document: drawn, refusal: checked.refusal };
  }

  const savedAt = (arrived as { savedAt?: unknown } | null)?.savedAt;

  if (typeof savedAt !== "number") {
    return { document: drawn, refusal: { code: "no-version", at: [] } };
  }

  return { document: { ...checked.ok, savedAt }, refusal: null };
}
