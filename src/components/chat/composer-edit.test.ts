import { expect, it } from "vitest";
import { ComposerHistory, editText, splitAt } from "./composer-edit";
import type { ComposerNode } from "./composer-content";

function entry(value: string) {
  return { nodes: [{ type: "text" as const, value }], start: value.length, end: value.length };
}

it("groups typing, preserves selection and invalidates redo on a new branch", () => {
  const history = new ComposerHistory();
  history.reset(entry(""));
  history.record(entry("a"), "insertText");
  history.record(entry("ab"), "insertText");
  history.remember({ start: 0, end: 1 });
  history.record(entry("xb"));
  expect(history.move(-1)).toEqual({ ...entry("ab"), start: 0, end: 1 });
  expect(history.move(-1)).toEqual(entry(""));
  expect(history.move(1)?.nodes).toEqual(entry("ab").nodes);
  history.record(entry("abc"));
  expect(history.move(1)).toBeUndefined();
  history.reset(entry("other draft"));
  expect(history.move(-1)).toBeUndefined();
});

it("treats references as one position and preserves text after the caret", () => {
  const nodes: ComposerNode[] = [
    { type: "chip", id: "link", link: true, url: "https://example.org" },
    { type: "text", value: " @后文" },
  ];
  const { before, after } = splitAt(nodes, 3);
  expect(editText(before)).toBe("\ufffc @");
  expect(editText(after)).toBe("后文");
});
