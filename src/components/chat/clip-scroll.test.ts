// @vitest-environment happy-dom
import { describe, expect, test } from "vitest";
import { nestedScrollHasRoom } from "./clip-scroll";

describe("nestedScrollHasRoom", () => {
  test.each([
    ["user-prompt is-expanded", "composer-field"],
    ["shell-body", "clip-scroll-view"],
  ])("keeps wheel scrolling inside %s until it reaches either end", (parentClass, scrollClass) => {
    const parent = document.createElement("div");
    parent.className = parentClass;
    const scroll = document.createElement("div");
    scroll.className = scrollClass;
    const content = document.createElement("span");
    scroll.append(content);
    parent.append(scroll);
    Object.defineProperties(scroll, { clientHeight: { value: 100 }, scrollHeight: { value: 400 } });

    expect(nestedScrollHasRoom(content, 30)).toBe(true);
    expect(nestedScrollHasRoom(content, -30)).toBe(false);
    scroll.scrollTop = 120;
    expect(nestedScrollHasRoom(content, 30)).toBe(true);
    expect(nestedScrollHasRoom(content, -30)).toBe(true);
    scroll.scrollTop = 300;
    expect(nestedScrollHasRoom(content, 30)).toBe(false);
    expect(nestedScrollHasRoom(content, -30)).toBe(true);
  });
});
