import { describe, expect, it } from "vitest";
import { Scrollable, easeOutCubic, smoothPosition } from "./scrollable";

function manualClock() {
  let time = 0;
  const frames: Array<() => void> = [];
  return {
    now: () => time,
    schedule: (cb: () => void) => {
      frames.push(cb);
      return frames.length;
    },
    cancel: () => {
      frames.length = 0;
    },
    advance(ms: number) {
      time += ms;
      const due = frames.splice(0);
      due.forEach((cb) => cb());
    },
  };
}

describe("Scrollable", () => {
  it("clamps scrollTop to dimensions", () => {
    const scrollable = new Scrollable(0);
    scrollable.setScrollDimensions({ scrollHeight: 1000, height: 300 });
    scrollable.setScrollTopNow(5000);
    expect(scrollable.scrollTop).toBe(700);
    scrollable.setScrollDimensions({ scrollHeight: 500 });
    expect(scrollable.scrollTop).toBe(200);
    scrollable.setScrollTopNow(-10);
    expect(scrollable.scrollTop).toBe(0);
  });

  it("animates with easeOutCubic and finishes on target", () => {
    const clock = manualClock();
    const scrollable = new Scrollable(125, clock.now, clock.schedule, clock.cancel);
    scrollable.setScrollDimensions({ scrollHeight: 2000, height: 400 });
    scrollable.setScrollTopSmooth(300);
    expect(scrollable.futureScrollTop).toBe(300);
    clock.advance(50);
    expect(scrollable.scrollTop).toBeGreaterThan(0);
    expect(scrollable.scrollTop).toBeLessThan(300);
    clock.advance(200);
    expect(scrollable.scrollTop).toBe(300);
    expect(scrollable.isSmoothScrolling).toBe(false);
  });

  it("retargets an in-flight animation when reusing it", () => {
    const clock = manualClock();
    const scrollable = new Scrollable(125, clock.now, clock.schedule, clock.cancel);
    scrollable.setScrollDimensions({ scrollHeight: 2000, height: 400 });
    scrollable.setScrollTopSmooth(300);
    scrollable.setScrollTopSmooth(600, true);
    expect(scrollable.futureScrollTop).toBe(600);
    clock.advance(500);
    expect(scrollable.scrollTop).toBe(600);
  });

  it("cancels animation on immediate scroll and clamps the target on shrink", () => {
    const clock = manualClock();
    const scrollable = new Scrollable(125, clock.now, clock.schedule, clock.cancel);
    scrollable.setScrollDimensions({ scrollHeight: 2000, height: 400 });
    scrollable.setScrollTopSmooth(1500);
    scrollable.setScrollDimensions({ scrollHeight: 1000 });
    expect(scrollable.futureScrollTop).toBe(600);
    scrollable.setScrollTopNow(100);
    expect(scrollable.isSmoothScrolling).toBe(false);
    clock.advance(500);
    expect(scrollable.scrollTop).toBe(100);
  });

  it("emits scroll events with the smooth flag", () => {
    const clock = manualClock();
    const scrollable = new Scrollable(125, clock.now, clock.schedule, clock.cancel);
    scrollable.setScrollDimensions({ scrollHeight: 2000, height: 400 });
    const flags: boolean[] = [];
    scrollable.onScroll((event) => flags.push(event.smooth));
    scrollable.setScrollTopNow(10);
    scrollable.setScrollTopSmooth(200);
    clock.advance(300);
    expect(flags[0]).toBe(false);
    expect(flags.at(-1)).toBe(true);
  });
});

describe("smoothPosition", () => {
  it("follows easeOutCubic for short jumps", () => {
    expect(smoothPosition(0, 100, 400, 0.5)).toBeCloseTo(100 * easeOutCubic(0.5));
    expect(smoothPosition(0, 100, 400, 1)).toBe(100);
  });

  it("skips the middle of very long jumps", () => {
    const viewport = 100;
    expect(smoothPosition(0, 1000, viewport, 0.33)).toBeCloseTo(925);
    expect(smoothPosition(0, 1000, viewport, 0.2)).toBeLessThanOrEqual(75);
    expect(smoothPosition(0, 1000, viewport, 1)).toBe(1000);
  });
});
