// @vitest-environment happy-dom
import { afterEach, describe, expect, it } from "vitest";
import {
  hasNonCharacterKeyText,
  installNonCharacterInputGuard,
  stripNonCharacterKeyText,
} from "./non-character-input";

installNonCharacterInputGuard();

afterEach(() => {
  document.body.replaceChildren();
});

describe("non-character key text", () => {
  it("removes arrow, function-key and control characters, and keeps typing", () => {
    const raw = `前\u001c\u001d\u001e\u001f\uF700\uF701\uF702\uF703\uF704\uF729\u007f后\t\n`;
    expect(hasNonCharacterKeyText(raw)).toBe(true);
    expect(stripNonCharacterKeyText(raw)).toBe("前后\t\n");
    expect(stripNonCharacterKeyText("正常输入 hello")).toBe("正常输入 hello");
  });

  it("cancels a beforeinput that only inserts those characters", () => {
    const field = document.createElement("div");
    field.contentEditable = "true";
    document.body.append(field);
    const event = new InputEvent("beforeinput", {
      bubbles: true,
      cancelable: true,
      inputType: "insertText",
      data: "\uF702",
    });
    field.dispatchEvent(event);
    expect(event.defaultPrevented).toBe(true);
  });

  it("leaves ordinary beforeinput alone", () => {
    const field = document.createElement("input");
    document.body.append(field);
    const event = new InputEvent("beforeinput", {
      bubbles: true,
      cancelable: true,
      inputType: "insertText",
      data: "字",
    });
    field.dispatchEvent(event);
    expect(event.defaultPrevented).toBe(false);
  });

  it("strips characters that already landed in an input or contenteditable", () => {
    const field = document.createElement("input");
    document.body.append(field);
    field.value = `ab\u001d\uF703c`;
    field.setSelectionRange(field.value.length, field.value.length);
    field.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertText", data: "\uF703" }));
    expect(field.value).toBe("abc");
    expect(field.selectionStart).toBe(3);

    const editor = document.createElement("div");
    editor.contentEditable = "true";
    editor.textContent = `左\uF700右`;
    document.body.append(editor);
    editor.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertText", data: "\uF700" }));
    expect(editor.textContent).toBe("左右");
  });
});
