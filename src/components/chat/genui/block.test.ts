// @vitest-environment node
import { describe, expect, test } from "vitest";
import { isCanvasEnabled, isGenUiEnabled, isMcpAppsEnabled } from "./block";

describe("shipped feature gates", () => {
  test("always on regardless of settings payload", () => {
    for (const settings of [null, undefined, {}, { genuiEnabled: "false", canvasesEnabled: "false", mcpAppsEnabled: "false" }]) {
      expect(isGenUiEnabled(settings)).toBe(true);
      expect(isCanvasEnabled(settings)).toBe(true);
      expect(isMcpAppsEnabled(settings)).toBe(true);
    }
  });
});
