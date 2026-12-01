// @vitest-environment node
import { describe, expect, test } from "vitest";
import { isCanvasEnabled, isGenUiEnabled, isMcpAppsEnabled } from "./block";

describe("shipped feature gates", () => {
  test("always on regardless of settings payload", () => {
    const cases: Array<Record<string, string> | null | undefined> = [
      null,
      undefined,
      {},
      { genuiEnabled: "false", canvasesEnabled: "false", mcpAppsEnabled: "false" },
    ];
    for (const settings of cases) {
      expect(isGenUiEnabled(settings)).toBe(true);
      expect(isCanvasEnabled(settings)).toBe(true);
      expect(isMcpAppsEnabled(settings)).toBe(true);
    }
  });
});
