import { describe, expect, test } from "vitest";
import { diskChangedUnderEdits } from "./disk-under-edits";

const conflict = ["<<<<<<< HEAD", "ours", "=======", "theirs", ">>>>>>>"].join("\n");

describe("diskChangedUnderEdits", () => {
  test("does not treat an unchanged disk as an external edit", () => {
    expect(diskChangedUnderEdits(conflict, "ours", conflict)).toBe(false);
  });

  test("reports a change when the disk matches neither the saved text nor the buffer", () => {
    expect(diskChangedUnderEdits(conflict, "ours", "someone else")).toBe(true);
  });

  test("does not report a change when the disk already matches the editor buffer", () => {
    expect(diskChangedUnderEdits(conflict, "ours", "ours")).toBe(false);
  });
});
