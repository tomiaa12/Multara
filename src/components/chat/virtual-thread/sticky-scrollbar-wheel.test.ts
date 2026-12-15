import { describe, expect, it } from "vitest";
import { stickyTurnState } from "./sticky-turn";
import { scrollTopForSliderDrag, scrollTopForTrackClick, scrollbarGeometry } from "./scrollbar-state";
import { MouseWheelClassifier, wheelTarget } from "./wheel";

describe("stickyTurnState", () => {
  const base = { viewportHeight: 600, index: 2, rowTop: 1000, rowHeight: 800, prompt: { offset: 0, height: 60 } };

  it("is empty until the prompt scrolls past the top", () => {
    expect(stickyTurnState({ ...base, scrollTop: 900 })).toBeNull();
    expect(stickyTurnState({ ...base, scrollTop: 1000 })).toBeNull();
    expect(stickyTurnState({ ...base, scrollTop: 1100 })).toMatchObject({ index: 2, position: 0, height: 60 });
  });

  it("is pushed up by the bottom of its turn", () => {
    expect(stickyTurnState({ ...base, scrollTop: 1770 })?.position).toBe(-30);
    expect(stickyTurnState({ ...base, scrollTop: 1800 })).toBeNull();
  });

  it("caps height at 150px and hides above 40% of the viewport", () => {
    expect(stickyTurnState({ ...base, scrollTop: 1300, prompt: { offset: 0, height: 400 } })?.height).toBe(150);
    expect(stickyTurnState({ ...base, viewportHeight: 300, scrollTop: 1300, prompt: { offset: 0, height: 400 } })).toBeNull();
  });

  it("reports when the real prompt is still partly visible", () => {
    expect(stickyTurnState({ ...base, scrollTop: 1030 })?.sourcePartiallyVisible).toBe(true);
    expect(stickyTurnState({ ...base, scrollTop: 1100 })?.sourcePartiallyVisible).toBe(false);
  });
});

describe("scrollbar geometry", () => {
  it("sizes and positions the slider", () => {
    const geometry = scrollbarGeometry(400, 4000, 1800);
    expect(geometry.needed).toBe(true);
    expect(geometry.sliderSize).toBe(40);
    expect(geometry.sliderPosition).toBe(Math.round(1800 * (360 / 3600)));
  });

  it("enforces the minimum slider size", () => {
    expect(scrollbarGeometry(100, 100000, 0).sliderSize).toBe(20);
  });

  it("is not needed when content fits", () => {
    expect(scrollbarGeometry(400, 400, 0).needed).toBe(false);
  });

  it("centres the slider on a track click and maps drags back", () => {
    const geometry = scrollbarGeometry(400, 4000, 0);
    expect(scrollTopForTrackClick(220, geometry)).toBe(2000);
    expect(scrollTopForSliderDrag(100, 36, geometry)).toBe(1360);
  });
});

describe("wheel", () => {
  it("accumulates from the future scroll position", () => {
    expect(wheelTarget(300, { deltaX: 0, deltaY: 40, deltaMode: 0, altKey: false })).toBe(350);
    expect(wheelTarget(300, { deltaX: 0, deltaY: 40, deltaMode: 0, altKey: true })).toBe(550);
    expect(wheelTarget(300, { deltaX: 0, deltaY: 0, deltaMode: 0, altKey: false, wheelDeltaY: -120, wheelDeltaX: 0 })).toBe(350);
  });

  it("ignores predominantly horizontal wheels", () => {
    expect(wheelTarget(0, { deltaX: 80, deltaY: 4, deltaMode: 0, altKey: false })).toBeNull();
  });

  it("classifies integer, non-accelerating steps as a physical wheel", () => {
    const wheel = new MouseWheelClassifier();
    for (let i = 0; i < 5; i += 1) wheel.accept(i * 50, 0, -1);
    expect(wheel.isPhysicalMouseWheel()).toBe(true);
    const pad = new MouseWheelClassifier();
    [0.13, 0.47, 0.91, 1.37, 0.71].forEach((delta, i) => pad.accept(i * 16, 0, delta));
    expect(pad.isPhysicalMouseWheel()).toBe(false);
  });
});
