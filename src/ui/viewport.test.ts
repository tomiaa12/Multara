// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  EXPANDED_MIN_WIDTH,
  KEYBOARD_INSET_MIN_PX,
  LARGE_MIN_WIDTH,
  MEDIUM_MIN_WIDTH,
  SHORT_MAX_HEIGHT,
  appHeightFor,
  installViewport,
  sizeClassFor,
  useViewport,
} from "./viewport";

function setViewport(width: number, height: number) {
  Object.defineProperty(window, "innerWidth", { configurable: true, value: width });
  Object.defineProperty(window, "innerHeight", { configurable: true, value: height });
}

function mockMatchMedia(matching: string[]) {
  vi.spyOn(window, "matchMedia").mockImplementation(
    (query: string) =>
      ({
        matches: matching.includes(query),
        media: query,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }) as unknown as MediaQueryList,
  );
}

let stop: (() => void) | null = null;

afterEach(() => {
  stop?.();
  stop = null;
  vi.restoreAllMocks();
  const root = document.documentElement;
  ["data-size", "data-short", "data-touch", "data-hover", "data-segments"].forEach((name) => root.removeAttribute(name));
  root.style.removeProperty("--app-height");
});

describe("appHeightFor", () => {
  it("非触屏或差距不够大时不写，避免拖窗口与 visualViewport 互相触发", () => {
    expect(appHeightFor(false, 900, 500)).toBeNull();
    expect(appHeightFor(true, 900, 900 - KEYBOARD_INSET_MIN_PX + 1)).toBeNull();
    expect(appHeightFor(true, 900, undefined)).toBeNull();
  });

  it("触屏且可见高度明显变矮时写入圆整后的像素值", () => {
    expect(appHeightFor(true, 900, 900 - KEYBOARD_INSET_MIN_PX)).toBe("820px");
    expect(appHeightFor(true, 844, 500.6)).toBe("501px");
  });
});

describe("sizeClassFor", () => {
  it("按断点分四级，边界值归入更大一级", () => {
    expect(sizeClassFor(MEDIUM_MIN_WIDTH - 1)).toBe("compact");
    expect(sizeClassFor(MEDIUM_MIN_WIDTH)).toBe("medium");
    expect(sizeClassFor(EXPANDED_MIN_WIDTH - 1)).toBe("medium");
    expect(sizeClassFor(EXPANDED_MIN_WIDTH)).toBe("expanded");
    expect(sizeClassFor(LARGE_MIN_WIDTH - 1)).toBe("expanded");
    expect(sizeClassFor(LARGE_MIN_WIDTH)).toBe("large");
  });
});

describe("installViewport", () => {
  it("同步写入 <html> 属性", () => {
    setViewport(390, 844);
    mockMatchMedia(["(pointer: coarse)"]);
    stop = installViewport();
    const root = document.documentElement;
    expect(root.dataset.size).toBe("compact");
    expect(root.hasAttribute("data-touch")).toBe(true);
    expect(root.hasAttribute("data-hover")).toBe(false);
    expect(root.hasAttribute("data-short")).toBe(false);
    expect(root.dataset.segments).toBe("1");
    expect(useViewport().isCompact.value).toBe(true);
  });

  it("手机横屏标记为矮屏", () => {
    setViewport(844, SHORT_MAX_HEIGHT - 89);
    mockMatchMedia(["(pointer: coarse)"]);
    stop = installViewport();
    expect(document.documentElement.dataset.size).toBe("expanded");
    expect(document.documentElement.hasAttribute("data-short")).toBe(true);
  });

  it("折叠屏左右分段", () => {
    setViewport(1600, 900);
    mockMatchMedia(["(horizontal-viewport-segments: 2)", "(hover: hover)"]);
    stop = installViewport();
    expect(document.documentElement.dataset.segments).toBe("2h");
    expect(useViewport().isDualSegment.value).toBe(true);
  });

  it("resize 合并到下一帧再更新", () => {
    setViewport(1400, 900);
    mockMatchMedia(["(hover: hover)"]);
    const frames: FrameRequestCallback[] = [];
    vi.spyOn(window, "requestAnimationFrame").mockImplementation((callback) => {
      frames.push(callback);
      return frames.length;
    });
    stop = installViewport();
    setViewport(700, 900);
    window.dispatchEvent(new Event("resize"));
    window.dispatchEvent(new Event("resize"));
    expect(frames).toHaveLength(1);
    expect(document.documentElement.dataset.size).toBe("large");
    frames[0](0);
    expect(document.documentElement.dataset.size).toBe("medium");
  });
});
