// @vitest-environment node
import { describe, expect, test } from "vitest";
import { clampWindowZoom, windowZoomFactor } from "./window-zoom";

describe("window zoom", () => {
  test("matches VS Code steps and stays inside -8 to 8", () => {
    expect(clampWindowZoom(0)).toBe(0);
    expect(clampWindowZoom(1.6)).toBe(2);
    expect(clampWindowZoom(20)).toBe(8);
    expect(clampWindowZoom(-20)).toBe(-8);
    expect(clampWindowZoom(Number.NaN)).toBe(0);
    expect(windowZoomFactor(0)).toBe(1);
    expect(windowZoomFactor(1)).toBeCloseTo(1.2);
    expect(windowZoomFactor(-1)).toBeCloseTo(1 / 1.2);
  });
});