// @vitest-environment happy-dom
import { describe, expect, test, vi } from "vitest";

function chipDeleteRange(chip: HTMLElement) {
  const spacer = chip.nextSibling;
  const range = document.createRange();
  const spacerIsNbsp = spacer?.nodeType === Node.TEXT_NODE
    && (spacer.textContent === "\u00a0" || spacer.textContent === " ");
  if (spacerIsNbsp) {
    range.setStartBefore(chip);
    range.setEndAfter(spacer);
  } else {
    range.selectNode(chip);
  }
  return range;
}

function deleteChipWithExecCommand(chip: HTMLElement) {
  const selection = window.getSelection();
  if (!selection) return;
  const range = chipDeleteRange(chip);
  selection.removeAllRanges();
  selection.addRange(range);
  document.execCommand("delete", false);
}

function installExecCommandWithUndo(root: HTMLElement) {
  const stack: string[] = [root.innerHTML];
  let position = 0;
  const record = () => {
    stack.splice(position + 1);
    stack.push(root.innerHTML);
    position = stack.length - 1;
  };
  const exec = vi.fn((command: string) => {
    if (command === "delete") {
      const selection = window.getSelection();
      if (!selection?.rangeCount) return false;
      selection.getRangeAt(0).deleteContents();
      record();
      return true;
    }
    if (command === "undo") {
      if (position <= 0) return false;
      position -= 1;
      root.innerHTML = stack[position] ?? "";
      return true;
    }
    if (command === "redo") {
      if (position >= stack.length - 1) return false;
      position += 1;
      root.innerHTML = stack[position] ?? "";
      return true;
    }
    return false;
  });
  Object.defineProperty(document, "execCommand", { value: exec, configurable: true });
  return exec;
}

describe("composer chip undo", () => {
  test("deleting a chip via execCommand delete can be undone and redone", () => {
    const root = document.createElement("div");
    root.contentEditable = "true";
    document.body.append(root);
    root.innerHTML = "请 <span class=\"composer-chip\" contenteditable=\"false\">智能体</span>\u00a0 继续";
    installExecCommandWithUndo(root);

    const chip = root.querySelector<HTMLElement>(".composer-chip");
    expect(chip).not.toBeNull();
    if (!chip) return;

    deleteChipWithExecCommand(chip);

    expect(root.querySelector(".composer-chip")).toBeNull();
    expect(root.textContent).toMatch(/^请\s+继续$/);

    expect(document.execCommand("undo", false)).toBe(true);
    expect(root.querySelector(".composer-chip")?.textContent).toBe("智能体");
    expect(root.textContent).toMatch(/^请\s+智能体\s+继续$/);

    expect(document.execCommand("redo", false)).toBe(true);
    expect(root.querySelector(".composer-chip")).toBeNull();
    expect(root.textContent).toMatch(/^请\s+继续$/);
  });
});