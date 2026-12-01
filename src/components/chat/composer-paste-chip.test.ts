// @vitest-environment node
import { describe, expect, test } from "vitest";
import { chipLabel, expandPastedTextNodes, formatAgentPrompt, parseUserPromptNodes, type ComposerNode } from "./composer-content";
import {
  isMultilineClipboardText,
  pastedExtraLineCount,
  linkChipEnds,
  pastedTextChipTitle,
  pastedWebLink,
} from "./composer-paste-chip";

describe("composer paste chip", () => {
  test("treats single-line clipboard text as plain text, multi-line as a chip", () => {
    expect(isMultilineClipboardText("one line")).toBe(false);
    expect(isMultilineClipboardText("line one\nline two")).toBe(true);
    expect(pastedExtraLineCount("a\nb\nc\nd")).toBe(3);
  });

  test("sends the original pasted text instead of the short chip label", () => {
    const body = "  line one\nline two\nline three";
    const chip: ComposerNode = {
      type: "chip",
      id: "paste-1",
      pastedText: true,
      pasteIndex: 1,
      extraLines: 2,
      text: body,
    };
    const content = formatAgentPrompt([chip, { type: "text", value: " 请看看" }]);
    expect(content).not.toContain("[粘贴文本]");
    expect(content).not.toContain(chipLabel(chip));
    expect(parseUserPromptNodes(content)).toEqual([
      { type: "text", value: `${body} 请看看` },
    ]);
  });

  test("expands a previously sent paste chip back to the original text", () => {
    const body = "line one\nline two";
    const content = `[粘贴文本] 1\n\`\`\`\n${body}\n\`\`\``;
    expect(expandPastedTextNodes(parseUserPromptNodes(content))).toEqual([
      { type: "text", value: body },
    ]);
  });

  test("a pasted web link round-trips as a link chip", () => {
    expect(pastedWebLink("https://example.com/docs")).toBe("https://example.com/docs");
    expect(pastedWebLink("<https://example.com/docs>")).toBe("https://example.com/docs");
    expect(pastedWebLink("see https://example.com")).toBeNull();
    expect(pastedWebLink("ftp://example.com")).toBeNull();
    const chip: ComposerNode = {
      type: "chip",
      id: "link:https://example.com/docs",
      link: true,
      url: "https://example.com/docs",
    };
    const content = formatAgentPrompt([{ type: "text", value: "看 " }, chip]);
    const parsed = parseUserPromptNodes(content);
    expect(parsed).toEqual([
      { type: "text", value: "看 " },
      chip,
    ]);
  });

  test("keeps the end of a long pasted link for a middle ellipsis", () => {
    expect(linkChipEnds("https://example.com/docs")).toEqual({
      head: "https://example.com",
      tail: "/docs",
    });
    expect(linkChipEnds("https://example.com")).toEqual({
      head: "https://example.com",
      tail: "",
    });
    const url = "https://example.com/a/very-long-directory-name/file.ts";
    const parts = linkChipEnds(url);
    expect(`${parts.head}${parts.tail}`).toBe(url);
    expect(parts.tail).toBe("/file.ts");
  });

  test("preview title shows only the first few lines", () => {
    const body = "a\nb\nc\nd\ne";
    expect(pastedTextChipTitle(body)).toBe("a\nb\nc\n…");
    expect(pastedTextChipTitle("x\ny")).toBe("x\ny");
  });
});