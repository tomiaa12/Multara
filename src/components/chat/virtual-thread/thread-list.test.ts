import { beforeEach, describe, expect, it } from "vitest";
import { ThreadListLayout, clearRowHeightCache } from "./thread-list";

function layout(ids: string[], height = 400, width = 600) {
  const list = new ThreadListLayout({ smoothDuration: 0, defaultRowHeight: 100 });
  list.layout(height, width);
  list.setItems(ids);
  return list;
}

describe("ThreadListLayout", () => {
  beforeEach(() => clearRowHeightCache());

  it("renders only the visible range with no overscan", () => {
    const list = layout(["a", "b", "c", "d", "e", "f", "g", "h"]);
    list.anchorAtBottom = false;
    list.setScrollTop(0);
    expect(list.renderRange()).toEqual({ start: 0, end: 4 });
    list.setScrollTop(150);
    expect(list.renderRange()).toEqual({ start: 1, end: 6 });
  });

  it("sticks to the bottom while anchored", () => {
    const list = layout(["a", "b", "c", "d", "e"]);
    expect(list.scrollTop).toBe(100);
    list.updateElementHeight("e", 300);
    expect(list.scrollTop).toBe(300);
    list.setItems(["a", "b", "c", "d", "e", "f"]);
    expect(list.isAtBottom()).toBe(true);
  });

  it("keeps visible content still when a row above the viewport grows", () => {
    const list = layout(["a", "b", "c", "d", "e", "f", "g", "h"]);
    list.anchorAtBottom = false;
    list.setScrollTop(300);
    const anchorTop = list.elementTop(3) - list.scrollTop;
    list.updateElementHeight("a", 250);
    expect(list.scrollTop).toBe(450);
    expect(list.elementTop(3) - list.scrollTop).toBe(anchorTop);
  });

  it("lets content below move when a visible row grows", () => {
    const list = layout(["a", "b", "c", "d", "e", "f", "g", "h"]);
    list.anchorAtBottom = false;
    list.setScrollTop(300);
    list.updateElementHeight("e", 400);
    expect(list.scrollTop).toBe(300);
    expect(list.elementTop(5)).toBe(800);
  });

  it("keeps the anchor when rows are prepended", () => {
    const list = layout(["c", "d", "e", "f", "g"]);
    list.anchorAtBottom = false;
    list.setScrollTop(100);
    list.setItems(["a", "b", "c", "d", "e", "f", "g"]);
    expect(list.scrollTop).toBe(300);
  });

  it("invalidates measurements when width changes and reuses the cache per width", () => {
    const list = layout(["a", "b", "c"]);
    list.updateElementHeight("a", 180);
    expect(list.needsMeasure(0)).toBe(false);
    list.layout(400, 300);
    expect(list.needsMeasure(0)).toBe(true);
    list.layout(400, 600);
    expect(list.needsMeasure(0)).toBe(false);
    expect(list.elementHeight(0)).toBe(180);
  });

  it("reveals rows top- or bottom-aligned", () => {
    const list = layout(["a", "b", "c", "d", "e", "f"]);
    expect(list.reveal(2, 0)).toBe(200);
    expect(list.reveal(2, 1)).toBe(200 + 100 - 400);
  });
});
