// @vitest-environment node
import { describe, expect, test } from "vitest";
import { chipLabel, formatAgentPrompt, parseUserPromptNodes, type ComposerNode } from "./composer-content";
import {
  isMultilineClipboardText,
  pastedExtraLineCount,
  pastedTextChipTitle,
} from "./composer-paste-chip";

describe("composer paste chip", () => {
  test("treats single-line clipboard text as plain text, multi-line as a chip", () => {
    expect(isMultilineClipboardText("one line")).toBe(false);
    expect(isMultilineClipboardText("line one\nline two")).toBe(true);
    expect(pastedExtraLineCount("a\nb\nc\nd")).toBe(3);
  });

  test("sends fenced full body while the chip label stays short", () => {
    const body = "line one\nline two\nline three";
    const chip: ComposerNode = {
      type: "chip",
      id: "paste-1",
      pastedText: true,
      pasteIndex: 1,
      extraLines: 2,
      text: body,
    };
    const content = formatAgentPrompt([chip, { type: "text", value: " 请看看" }]);
    expect(content).toContain("[粘贴文本] 1");
    expect(content).toContain("line three");
    expect(chipLabel(chip)).toContain("1");
    const parsed = parseUserPromptNodes(content);
    expect(parsed[0]).toMatchObject({
      type: "chip",
      pastedText: true,
      pasteIndex: 1,
      extraLines: 2,
      text: body,
    });
    expect(parsed[1]).toEqual({ type: "text", value: " 请看看" });
  });

  test("preview title shows only the first few lines", () => {
    const body = "a\nb\nc\nd\ne";
    expect(pastedTextChipTitle(body)).toBe("a\nb\nc\n…");
    expect(pastedTextChipTitle("x\ny")).toBe("x\ny");
  });
});