import type { ComposerNode } from "./composer-content";
import { LINE_BREAK_PAD, stripLineBreakPad } from "./composer-linebreak";

// A chip occupies one cursor position regardless of its rendered label.
export function editText(nodes: ComposerNode[]) {
  return nodes.map(n => n.type === "text" ? n.value : "\ufffc").join("");
}

export function readOffsets(root: HTMLElement) {
  const selection = window.getSelection();
  if (!selection?.rangeCount || !root.contains(selection.getRangeAt(0).commonAncestorContainer)) return null;
  const offset = (node: Node, index: number) => {
    // Avoid cloning chip icons and the entire paste payload on every keystroke.
    let total = 0;
    for (const [i, child] of Array.from(root.childNodes).entries()) {
      if (node === root && i === index) break;
      if (child === node && child.nodeType === Node.TEXT_NODE) {
        return total + stripLineBreakPad((child.textContent ?? "").slice(0, index)).length;
      }
      if (child.contains(node)) return total + Number(index > 0);
      total += child.nodeType === Node.TEXT_NODE ? stripLineBreakPad(child.textContent ?? "").length : 1;
    }
    return total;
  };
  const range = selection.getRangeAt(0);
  const start = offset(range.startContainer, range.startOffset);
  return { start, end: range.collapsed ? start : offset(range.endContainer, range.endOffset) };
}

export function selectOffsets(root: HTMLElement, start: number, end = start) {
  function point(left: number): [Node, number] {
    for (const [i, node] of Array.from(root.childNodes).entries()) {
      if (node.nodeType === Node.TEXT_NODE) {
        const text = node.textContent ?? "";
        for (let j = 0; j < text.length; j++) {
          if (text[j] === LINE_BREAK_PAD) continue;
          if (!left) return [node, j];
          left--;
        }
        if (!left) return [node, text.length];
      } else {
        if (!left) return [root, i];
        left--;
      }
    }
    return [root, root.childNodes.length];
  }
  const range = document.createRange();
  range.setStart(...point(start));
  range.setEnd(...point(end));
  const selection = window.getSelection();
  selection?.removeAllRanges();
  selection?.addRange(range);
}

export function splitAt(nodes: ComposerNode[], offset: number) {
  const before: ComposerNode[] = [];
  const after: ComposerNode[] = [];
  for (const node of nodes) {
    const size = node.type === "chip" ? 1 : node.value.length;
    if (offset <= 0) after.push(node);
    else if (offset >= size) before.push(node);
    else if (node.type === "text") {
      before.push({ type: "text", value: node.value.slice(0, offset) });
      after.push({ type: "text", value: node.value.slice(offset) });
    }
    offset -= size;
  }
  return { before, after };
}

type Entry = { nodes: ComposerNode[]; start: number; end: number };

export class ComposerHistory {
  private entries: Entry[] = [];
  private index = -1;
  private group = "";
  private time = 0;

  reset(entry: Entry) {
    this.entries = [entry];
    this.index = 0;
    this.group = "";
  }

  remember(selection: { start: number; end: number }) {
    const current = this.entries[this.index];
    if (!current) return;
    if (current.start !== selection.start || current.end !== selection.end) this.group = "";
    Object.assign(current, selection);
  }

  record(entry: Entry, group = "") {
    const current = this.entries[this.index];
    if (current && current.nodes.length === entry.nodes.length && current.nodes.every((n, i) => {
      const other = entry.nodes[i];
      if (!other || n.type !== other.type) return false;
      const keys = Object.keys(n) as (keyof ComposerNode)[];
      return keys.length === Object.keys(other).length && keys.every(key => n[key] === other[key]);
    })) return;
    const now = Date.now();
    if (group && group === this.group && now - this.time < 800) this.entries[this.index] = entry;
    else {
      this.entries.splice(this.index + 1, Infinity, entry);
      if (this.entries.length > 100) this.entries.shift();
      this.index = this.entries.length - 1;
    }
    this.time = now;
    this.group = group;
  }

  move(direction: -1 | 1) {
    this.group = "";
    const next = this.entries[this.index + direction];
    if (next) this.index += direction;
    return next;
  }
}
