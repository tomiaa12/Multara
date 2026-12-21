import { describe, expect, it } from "vitest";
import {
  applyStoredOrder,
  mergeVisibleOrder,
  nextShownTabCount,
  reorderIds,
  shownTabCount,
} from "./requirement-run-menu";

describe("requirement run menu", () => {
  it("keeps original order until a custom order exists", () => {
    const rows = [{ id: "a" }, { id: "b" }, { id: "c" }];
    expect(applyStoredOrder(rows, [])).toEqual(rows);
  });

  it("puts unknown items first and then follows the stored order", () => {
    const rows = [{ id: "new" }, { id: "b" }, { id: "a" }];
    expect(applyStoredOrder(rows, ["a", "b"]).map((row) => row.id)).toEqual(["new", "a", "b"]);
  });

  it("reorders ids before or after the drop target", () => {
    expect(reorderIds(["a", "b", "c"], "a", "c", true)).toEqual(["b", "c", "a"]);
    expect(reorderIds(["a", "b", "c"], "c", "a", false)).toEqual(["c", "a", "b"]);
    expect(reorderIds(["a", "b"], "a", "a", true)).toEqual(["a", "b"]);
  });

  it("reorders only the visible slice", () => {
    expect(mergeVisibleOrder(["a", "hidden", "b", "c"], ["a", "b", "c"], ["c", "a", "b"]))
      .toEqual(["c", "hidden", "a", "b"]);
  });

  it("shows one page of tabs and keeps the active tab visible", () => {
    expect(shownTabCount(3, 6, 0)).toBe(3);
    expect(shownTabCount(10, 6, 1)).toBe(6);
    expect(shownTabCount(10, 6, 8)).toBe(9);
    expect(shownTabCount(10, 12, 1)).toBe(10);
    expect(nextShownTabCount(6, 10)).toBe(10);
    expect(nextShownTabCount(6, 20)).toBe(12);
  });
});
