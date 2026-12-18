import type { DiffHunk } from "../../domain/diff";
import { applyKeepHunk, applyReversePatch } from "../../utils/diff-engine";

/** Monaco `ILineChange` 里按钮要对齐的那几行。 */
export type LineChangeRange = {
  originalStartLineNumber: number;
  originalEndLineNumber: number;
  modifiedStartLineNumber: number;
  modifiedEndLineNumber: number;
};

/**
 * 把 Monaco 的行范围收成 `DiffHunk`。
 * 纯插入时 originalEnd 为 0，锚点是插入位置的前一行。
 * 纯删除时 modifiedEnd 为 0，锚点是删除后的下一行。
 */
export function hunkFromLineChange(
  change: LineChangeRange,
  originalLines: readonly string[],
  modifiedLines: readonly string[],
): DiffHunk {
  const inserted = change.originalEndLineNumber === 0;
  const deleted = change.modifiedEndLineNumber === 0;
  const oldLines = inserted
    ? []
    : originalLines.slice(change.originalStartLineNumber - 1, change.originalEndLineNumber);
  const newLines = deleted
    ? []
    : modifiedLines.slice(change.modifiedStartLineNumber - 1, change.modifiedEndLineNumber);
  const oldStart = inserted ? change.originalStartLineNumber + 1 : change.originalStartLineNumber;
  const newStart = change.modifiedStartLineNumber === 0 ? 1 : change.modifiedStartLineNumber;
  return {
    oldStart: Math.max(oldStart, 0),
    oldLines,
    newStart,
    newLines,
  };
}

/** 同 VS Code `git.diff.stageHunk`：只把这一块写进原来的一侧。 */
export function stageHunkText(original: string, hunk: DiffHunk) {
  return applyKeepHunk(original, hunk);
}

/** 同 VS Code `diffEditor.revert`：从当前一侧拿掉这一块。 */
export function revertHunkText(modified: string, hunk: DiffHunk) {
  return applyReversePatch(modified, hunk);
}
