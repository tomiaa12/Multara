// @vitest-environment node
import { describe, expect, it } from "vitest";
import {
  cascadeShowsAll,
  matchesCascadeQuery,
  navigateCascade,
  nextCascadeVisibleCount,
  scrollTopToReveal,
  type CascadeNavigationState,
} from "./composer-cascade";

const initial: CascadeNavigationState = {
  pane: "categories",
  categoryIndex: 0,
  resultIndex: 0,
};

describe("composer cascade", () => {
  it("uses up/down in the current pane and left/right to switch panes", () => {
    const category = navigateCascade(initial, "ArrowDown", 4, 8);
    expect(category.state).toEqual({ pane: "categories", categoryIndex: 1, resultIndex: 0 });

    const results = navigateCascade(category.state, "ArrowRight", 4, 8);
    expect(results.state).toEqual({ pane: "results", categoryIndex: 1, resultIndex: 0 });
    expect(navigateCascade(results.state, "ArrowDown", 4, 8).state.resultIndex).toBe(1);
    expect(navigateCascade(results.state, "ArrowLeft", 4, 8).state.pane).toBe("categories");
  });

  it("enters results before activating the highlighted result", () => {
    const enter = navigateCascade(initial, "Enter", 4, 2);
    expect(enter.intent).toBe("enter-results");
    expect(navigateCascade(enter.state, "Enter", 4, 2).intent).toBe("activate-result");
  });

  it("lets Enter submit when the result list is empty", () => {
    const results: CascadeNavigationState = {
      pane: "results",
      categoryIndex: 0,
      resultIndex: 0,
    };
    const empty = navigateCascade(results, "Enter", 4, 0);
    expect(empty.intent).toBe("close");
    expect(empty.handled).toBe(false);
  });

  it("filters labels and descriptions without case sensitivity", () => {
    expect(matchesCascadeQuery("Miku", "Auto agent", "mIK")).toBe(true);
    expect(matchesCascadeQuery("产品开发小队", "把需求拆给界面和实现", "界面")).toBe(true);
    expect(matchesCascadeQuery("Miku", undefined, "Claude")).toBe(false);
  });

  it("scrolls a highlighted row back into the visible range", () => {
    expect(scrollTopToReveal(80, 100, 300, 40, 80)).toBe(16);
    expect(scrollTopToReveal(0, 100, 300, 280, 340)).toBe(44);
    expect(scrollTopToReveal(20, 100, 300, 120, 180)).toBe(20);
  });

  it("loads one bounded page at a time", () => {
    expect(nextCascadeVisibleCount(undefined, 13, 5)).toBe(10);
    expect(nextCascadeVisibleCount(10, 13, 5)).toBe(13);
  });

  it("lists every fetched person in the body @ menu", () => {
    expect(cascadeShowsAll("agent", "agents")).toBe(true);
    expect(cascadeShowsAll("agent", "squads")).toBe(true);
    expect(cascadeShowsAll("integration", "bot")).toBe(true);
    expect(cascadeShowsAll("integration", "bot:people")).toBe(true);
    expect(cascadeShowsAll("integration", "bot:groups")).toBe(false);
    expect(cascadeShowsAll("file", "workspace")).toBe(false);
    expect(cascadeShowsAll("task", "tasks")).toBe(false);
  });
});

it("returns horizontal movement to the editor at either edge", () => {
  for (const result of [
    navigateCascade(initial, "ArrowLeft", 4, 8),
    navigateCascade({ ...initial, pane: "results" }, "ArrowRight", 4, 8),
  ]) {
    expect(result.handled).toBe(false);
    expect(result.intent).toBe("close");
  }
});
