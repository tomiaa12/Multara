import * as monaco from "monaco-editor";

export type EditCommand = "undo" | "redo" | "selectAll";

const COMMANDS: EditCommand[] = ["undo", "redo", "selectAll"];

export function isEditCommand(value: unknown): value is EditCommand {
  return typeof value === "string" && COMMANDS.includes(value as EditCommand);
}

function monacoAction(command: EditCommand) {
  return command === "selectAll" ? "editor.action.selectAll" : command;
}

function codeEditors(): monaco.editor.ICodeEditor[] {
  const editors: monaco.editor.ICodeEditor[] = [...monaco.editor.getEditors()];
  for (const diff of monaco.editor.getDiffEditors()) {
    editors.push(diff.getOriginalEditor(), diff.getModifiedEditor());
  }
  return editors;
}

function editorFor(node: Node): monaco.editor.ICodeEditor | null {
  return codeEditors().find((editor) => {
    const host = editor.getDomNode();
    return Boolean(host && host.contains(node));
  }) ?? null;
}

function editKey(command: EditCommand) {
  const key = command === "selectAll" ? "a" : "z";
  return new KeyboardEvent("keydown", {
    key,
    code: command === "selectAll" ? "KeyA" : "KeyZ",
    bubbles: true,
    cancelable: true,
    metaKey: true,
    shiftKey: command === "redo",
  });
}

/** macOS 编辑菜单代收的快捷键。Monaco 用自己的命令，其余焦点把按键交回去。 */
export function runEditCommand(command: EditCommand) {
  const active = document.activeElement;
  if (active instanceof HTMLTextAreaElement && active.classList.contains("inputarea")) {
    const editor = editorFor(active);
    if (editor) {
      editor.trigger("menu", monacoAction(command), null);
      return;
    }
  }
  if (active instanceof HTMLElement) {
    const event = editKey(command);
    active.dispatchEvent(event);
    if (event.defaultPrevented) return;
  }
  document.execCommand(command === "selectAll" ? "selectAll" : command);
}
