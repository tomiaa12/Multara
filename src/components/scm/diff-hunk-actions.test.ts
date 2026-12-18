import { describe, expect, test } from "vitest";
import { hunkFromLineChange, revertHunkText, stageHunkText } from "./diff-hunk-actions";

const original = [".szhzm-input {", "  margin-left: 8px;", "}"];
const modified = [".szhzm-input {", "  flex-shrink: 0;", "  margin-left: 8px;", "}"];

describe("hunkFromLineChange", () => {
  test("an inserted line stages onto the line below the anchor", () => {
    const hunk = hunkFromLineChange(
      {
        originalStartLineNumber: 1,
        originalEndLineNumber: 0,
        modifiedStartLineNumber: 2,
        modifiedEndLineNumber: 2,
      },
      original,
      modified,
    );
    expect(hunk).toEqual({
      oldStart: 2,
      oldLines: [],
      newStart: 2,
      newLines: ["  flex-shrink: 0;"],
    });
    expect(stageHunkText(original.join("\n"), hunk)).toBe(modified.join("\n"));
    expect(revertHunkText(modified.join("\n"), hunk)).toBe(original.join("\n"));
  });

  test("a deleted line is restored at the anchor", () => {
    const hunk = hunkFromLineChange(
      {
        originalStartLineNumber: 2,
        originalEndLineNumber: 2,
        modifiedStartLineNumber: 2,
        modifiedEndLineNumber: 0,
      },
      original,
      [".szhzm-input {", "}"],
    );
    expect(hunk.oldLines).toEqual(["  margin-left: 8px;"]);
    expect(hunk.newLines).toEqual([]);
    expect(revertHunkText(".szhzm-input {\n}", hunk)).toBe(original.join("\n"));
  });
});
