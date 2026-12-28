/**
 * macOS WKWebView 会把方向键、Home/End、翻页、Delete、F 键写成字符。
 * 方向键常见为 U+001C–U+001F，功能键落在 Apple 私用区 U+F700–U+F8FF。
 * 这些码点没有字形，输入框里会显示成方框。
 */
const NON_CHARACTER_KEY_TEXT = /[\u0000-\u0008\u000B\u000C\u000E-\u001F\u007F\uF700-\uF8FF]/g;
const NON_CHARACTER_KEY_CHAR = /[\u0000-\u0008\u000B\u000C\u000E-\u001F\u007F\uF700-\uF8FF]/;

const TEXT_INPUT_TYPES = new Set(["", "text", "search", "url", "tel", "password", "email"]);

let installed = false;
let stripping = false;

export function stripNonCharacterKeyText(value: string) {
  return value.replace(NON_CHARACTER_KEY_TEXT, "");
}

export function hasNonCharacterKeyText(value: string) {
  return NON_CHARACTER_KEY_CHAR.test(value);
}

function isTextField(node: EventTarget | null): node is HTMLInputElement | HTMLTextAreaElement {
  if (node instanceof HTMLTextAreaElement) return !node.readOnly && !node.disabled;
  if (!(node instanceof HTMLInputElement) || node.readOnly || node.disabled) return false;
  return TEXT_INPUT_TYPES.has(node.type);
}

function editableRoot(target: EventTarget | null) {
  const node = target instanceof Element ? target : target instanceof Node ? target.parentElement : null;
  const root = node?.closest<HTMLElement>("[contenteditable='true'], [contenteditable='']");
  if (!root || root.getAttribute("contenteditable") === "false") return null;
  return root;
}

function caretTextOffset(root: HTMLElement) {
  const selection = window.getSelection();
  if (!selection?.rangeCount) return null;
  const range = selection.getRangeAt(0);
  if (!root.contains(range.startContainer)) return null;
  const before = range.cloneRange();
  before.selectNodeContents(root);
  before.setEnd(range.startContainer, range.startOffset);
  return stripNonCharacterKeyText(before.toString()).length;
}

function setCaretTextOffset(root: HTMLElement, offset: number) {
  const selection = window.getSelection();
  if (!selection) return;
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  let remaining = offset;
  let node = walker.nextNode();
  while (node) {
    const length = node.textContent?.length ?? 0;
    if (remaining <= length) {
      const range = document.createRange();
      range.setStart(node, remaining);
      range.collapse(true);
      selection.removeAllRanges();
      selection.addRange(range);
      return;
    }
    remaining -= length;
    node = walker.nextNode();
  }
  const range = document.createRange();
  range.selectNodeContents(root);
  range.collapse(false);
  selection.removeAllRanges();
  selection.addRange(range);
}

function stripTextField(field: HTMLInputElement | HTMLTextAreaElement) {
  const value = field.value;
  const next = stripNonCharacterKeyText(value);
  if (next === value) return false;
  const start = field.selectionStart ?? value.length;
  const end = field.selectionEnd ?? start;
  field.value = next;
  const nextStart = stripNonCharacterKeyText(value.slice(0, start)).length;
  const nextEnd = stripNonCharacterKeyText(value.slice(0, end)).length;
  field.setSelectionRange(nextStart, nextEnd);
  return true;
}

function stripEditable(root: HTMLElement) {
  if (!hasNonCharacterKeyText(root.textContent ?? "")) return false;
  const offset = caretTextOffset(root);
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  let node = walker.nextNode();
  while (node) {
    const text = node.textContent ?? "";
    const next = stripNonCharacterKeyText(text);
    if (next !== text) node.textContent = next;
    node = walker.nextNode();
  }
  if (offset != null && document.activeElement === root) setCaretTextOffset(root, offset);
  return true;
}

function stripTarget(target: EventTarget | null) {
  if (isTextField(target)) return stripTextField(target);
  const root = editableRoot(target);
  return root ? stripEditable(root) : false;
}

function onBeforeInput(event: Event) {
  const input = event as InputEvent;
  if (input.isComposing || !input.data || !hasNonCharacterKeyText(input.data)) return;
  if (stripNonCharacterKeyText(input.data)) return;
  if (!isTextField(input.target) && !editableRoot(input.target)) return;
  input.preventDefault();
}

function onInput(event: Event) {
  if (stripping) return;
  const input = event as InputEvent;
  if (input.isComposing) return;
  stripping = true;
  try {
    stripTarget(event.target);
  } finally {
    stripping = false;
  }
}

export function installNonCharacterInputGuard() {
  if (installed || typeof document === "undefined") return;
  installed = true;
  document.addEventListener("beforeinput", onBeforeInput, true);
  document.addEventListener("input", onInput, true);
}
