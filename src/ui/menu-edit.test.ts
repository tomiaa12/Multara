// @vitest-environment happy-dom
import { describe, expect, it, vi } from "vitest";
import { isEditCommand, runEditCommand } from "./menu-edit";

describe("menu edit commands", () => {
  it("recognizes the three commands the macOS menu emits", () => {
    expect(isEditCommand("undo")).toBe(true);
    expect(isEditCommand("redo")).toBe(true);
    expect(isEditCommand("selectAll")).toBe(true);
    expect(isEditCommand("cut")).toBe(false);
  });

  it("lets a focused field handle the key before falling back", () => {
    const field = document.createElement("div");
    field.tabIndex = 0;
    document.body.append(field);
    field.focus();
    const seen: string[] = [];
    field.addEventListener("keydown", (event) => {
      seen.push(`${event.key}:${event.metaKey}:${event.shiftKey}`);
      event.preventDefault();
    });
    const exec = vi.fn(() => true);
    Object.defineProperty(document, "execCommand", { configurable: true, value: exec });
    runEditCommand("redo");
    expect(seen).toEqual(["z:true:true"]);
    expect(exec).not.toHaveBeenCalled();
    field.remove();
  });
});
