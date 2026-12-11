import { afterEach, beforeEach, describe, expect, spyOn, test } from "bun:test";

import { emotionOf } from "../../app/domain/expression";

// The emotion a briefing names (docs/face.md, 「What BMO sends, and by which road」); which face shows
// from moment to moment is held by the core's own tests.
describe("an emotion a briefing names", () => {
  let warn: ReturnType<typeof spyOn<Console, "warn">>;

  beforeEach(() => {
    warn = spyOn(console, "warn").mockImplementation(() => undefined);
  });
  afterEach(() => warn.mockRestore());

  test("is read as it stands, and none as neutral", () => {
    expect(emotionOf("angry")).toBe("angry");
    expect(emotionOf(undefined)).toBe("neutral");
    expect(emotionOf(null)).toBe("neutral");
    expect(warn).not.toHaveBeenCalled();
  });

  test("is no emotion where it is a word this display does not know, which is logged", () => {
    expect(emotionOf("신남")).toBeNull();
    expect(warn).toHaveBeenCalledTimes(1);
    expect(String(warn.mock.calls[0]?.[0])).toContain("신남");
  });
});
