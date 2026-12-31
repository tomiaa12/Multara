// @vitest-environment happy-dom
import { expect, it, vi } from "vitest";
import { createApp, nextTick } from "vue";
import ChatComposerField from "./ChatComposerField.vue";
import type { EditorSelectionContext } from "../../domain/types";
import type { ComposerNode } from "./composer-content";

it("updates a background draft without focusing the field or moving the selection", async () => {
  const host = document.body.appendChild(document.createElement("div"));
  const app = createApp(ChatComposerField, { contexts: [] });
  const composer = app.mount(host) as unknown as {
    focus: () => void;
    focusEnd: () => void;
    insertText: (text: string) => void;
    insertChip: (context: EditorSelectionContext) => void;
    snapshot: () => ComposerNode[];
  };
  await nextTick();
  const editor = host.querySelector<HTMLElement>(".composer-field")!;
  const inputFocus = vi.spyOn(editor, "focus");
  const windowFocus = vi.spyOn(document, "hasFocus").mockReturnValue(false);
  const selection = window.getSelection()!;
  const select = vi.spyOn(selection, "addRange");

  try {
    composer.focus();
    composer.focusEnd();
    composer.insertText("第一行\n第二行");
    composer.insertChip({ id: "file-1", workspaceId: "ws", path: "src/app.ts", startLine: 0, endLine: 0, text: "" });

    expect(inputFocus).not.toHaveBeenCalled();
    expect(select).not.toHaveBeenCalled();
    expect(editor.textContent).toContain("第二行");
    expect(composer.snapshot()).toContainEqual(expect.objectContaining({ type: "chip", path: "src/app.ts" }));

    windowFocus.mockReturnValue(true);
    composer.focus();
    expect(inputFocus).toHaveBeenCalledOnce();
  } finally {
    vi.restoreAllMocks();
    app.unmount();
    host.remove();
  }
});
