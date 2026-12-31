<script setup lang="ts">
import { computed, createVNode, nextTick, onBeforeUnmount, onMounted, ref, render, watch } from "vue";
import { Bot, Clipboard, ClipboardList, FolderKanban, GitBranch, Hash, Link, MessageSquare, Network, Sparkles, Workflow, X } from "@lucide/vue";
import FileTypeIcon from "../FileTypeIcon.vue";
import Codicon from "../ui/Codicon.vue";
import { t } from "../../i18n";
import type { EditorSelectionContext } from "../../domain/types";
import { composerClipboardHtml, decodeComposerClipboard } from "./composer-clipboard";
import {
  chipLabel,
  fileName,
  isWholeFileChip,
  lineRange,
  type ComposerEntityKind,
  type ComposerFeishuChipNode,
  type ComposerFileChipNode,
  type ComposerNode,
  type ComposerPasteTextChipNode,
  type ComposerReferenceChipNode,
  isLinkChip,
  isPasteTextChip,
  isPlanChip,
  type ComposerLinkChipNode,
} from "./composer-content";
import {
  isMultilineClipboardText,
  nextPasteChipIndex,
  pastedExtraLineCount,
  linkChipLabel,
  pastedTextChipTitle,
  pastedWebLink,
} from "./composer-paste-chip";
import { ComposerHistory, editText, readOffsets, selectOffsets } from "./composer-edit";
import { createComposerIme } from "./composer-ime";
import { listOsDroppedEntries, type OsDroppedEntry } from "./workspace-file-drag";
import { insertComposerLineBreak, LINE_BREAK_PAD, stripLineBreakPad } from "./composer-linebreak";
import { stripNonCharacterKeyText } from "../../ui/non-character-input";
import { nextPopupZIndex } from "../ui/popup-z-index";

export type { ComposerNode };

const props = withDefaults(defineProps<{
  placeholder?: string;
  initialNodes?: ComposerNode[];
  contexts: EditorSelectionContext[];
  disabled?: boolean;
  /** 可点选复制，但不能改内容（不同于 disabled 的灰显/不可聚焦）。 */
  readonly?: boolean;
  /** false 时 Enter 插入换行（创建任务弹窗等）。 */
  enterToSubmit?: boolean;
  submitOnComposeConfirm?: boolean;
}>(), {
  disabled: false,
  readonly: false,
  enterToSubmit: true,
  submitOnComposeConfirm: false,
});

const locked = computed(() => props.disabled || props.readonly);

const emit = defineEmits<{
  change: [nodes: ComposerNode[]];
  submit: [];
  "paste-image": [files: File[]];
  "paste-os-files": [entries: OsDroppedEntry[]];
}>();

const editor = ref<HTMLDivElement | null>(null);
const chipActionButton = ref<HTMLButtonElement | null>(null);
const chipAction = ref<{
  chip: HTMLElement;
  left: number;
  bottom: number;
  zIndex: number;
} | null>(null);
const chipText = new Map<string, string>();
const contextById = computed(() => new Map(props.contexts.map((item) => [item.id, item])));
const ime = createComposerIme();
let trackedContextIds = new Set<string>();
let closing = false;
let lastEmitted: ComposerNode[] = [];

const boundChipRemoves = new WeakSet<HTMLElement>();

function unmountChip(chip: HTMLElement) {
  const id = chip.dataset.contextId;
  if (id) chipText.delete(id);
  const icon = chip.querySelector<HTMLElement>(".composer-chip-icon");
  if (icon) render(null, icon);
  const remove = chip.querySelector<HTMLElement>(".composer-chip-remove");
  if (remove) render(null, remove);
}

function renderChipIcon(chip: HTMLElement, icon: HTMLElement) {
  const kind = chip.dataset.chipKind ?? "";
  if (kind === "link") {
    render(createVNode(Link, { size: 12 }), icon);
    return;
  }
  if (kind === "plan") {
    render(createVNode(ClipboardList, { size: 12 }), icon);
    return;
  }
  if (kind === "paste") {
    render(createVNode(Clipboard, { size: 12 }), icon);
    return;
  }
  if (kind === "feishu") {
    render(createVNode(MessageSquare, { size: 12 }), icon);
    return;
  }
  if (kind === "terminal") {
    render(createVNode(Codicon, { name: "terminal", size: 12 }), icon);
    return;
  }
  if (kind === "file" || kind === "line" || kind === "folder") {
    render(createVNode(FileTypeIcon, {
      name: fileName(chip.dataset.path ?? ""),
      directory: kind === "folder" || chip.dataset.directory === "1",
      size: 12,
    }), icon);
    return;
  }
  let component = Bot;
  if (kind === "skill") component = Sparkles;
  if (kind === "mcp") component = Network;
  if (kind === "task") component = Hash;
  if (kind === "requirement") component = FolderKanban;
  if (kind === "workflow") component = GitBranch;
  if (kind === "automation") component = Workflow;
  render(createVNode(component, { size: 12 }), icon);
}

function bindChipRemove(chip: HTMLElement, remove: HTMLButtonElement) {
  if (boundChipRemoves.has(remove)) return;
  boundChipRemoves.add(remove);
  remove.addEventListener("mousedown", (event) => {
    event.preventDefault();
    event.stopPropagation();
  });
  remove.addEventListener("click", (event) => {
    event.preventDefault();
    event.stopPropagation();
    if (locked.value) return;
    removeChipNode(chip);
    emitChange();
  });
}

/** 删除前会卸掉 Vue 图标，撤回只恢复空壳。把类型图标和移除按钮补回去。 */
function hydrateChip(chip: HTMLElement) {
  let icon = chip.querySelector<HTMLElement>(":scope > .composer-chip-icon");
  if (!icon) {
    icon = document.createElement("span");
    icon.className = "composer-chip-icon";
    chip.prepend(icon);
  }
  if (!icon.querySelector("svg, img, .codicon, .file-type-icon")) renderChipIcon(chip, icon);

  let remove = chip.querySelector<HTMLButtonElement>(":scope > .composer-chip-remove");
  if (!remove) {
    remove = document.createElement("button");
    remove.type = "button";
    remove.className = "composer-chip-remove";
    remove.tabIndex = -1;
    remove.contentEditable = "false";
    const name = chip.querySelector(".composer-chip-label")?.textContent ?? chip.dataset.referenceLabel ?? "";
    remove.setAttribute("aria-label", t("tags.remove", { name }));
    chip.append(remove);
  }
  if (!remove.querySelector("svg")) render(createVNode(X, { size: 10 }), remove);
  bindChipRemove(chip, remove);
}

function hydrateChips(root: HTMLElement) {
  for (const chip of root.querySelectorAll<HTMLElement>(".composer-chip")) hydrateChip(chip);
}

function createChip(item: ComposerNode & { type: "chip" } | EditorSelectionContext) {
  const chip = document.createElement("span");
  chip.className = "composer-chip";
  chip.contentEditable = "false";
  chip.dataset.contextId = item.id;
  const chipNode = "type" in item && item.type === "chip" ? item : null;
  const pasted = chipNode && isPasteTextChip(chipNode) ? chipNode : null;
  const plan = chipNode && !pasted && isPlanChip(chipNode) ? chipNode : null;
  const link = chipNode && !pasted && !plan && isLinkChip(chipNode) ? chipNode : null;
  const feishu = pasted || plan || link || !("feishu" in item) || item.feishu !== true ? null : item;
  const reference = pasted || plan || link || feishu || !("referenceKind" in item) ? null : item as ComposerReferenceChipNode;
  const file = pasted || plan || link || feishu || reference ? null : item as ComposerFileChipNode | EditorSelectionContext;
  if (pasted) {
    chipText.set(pasted.id, pasted.text);
    chip.dataset.chipKind = "paste";
    chip.dataset.pasteIndex = String(pasted.pasteIndex);
    chip.dataset.extraLines = String(pasted.extraLines);
    chip.dataset.pasteText = pasted.text;
    chip.title = pastedTextChipTitle(pasted.text);
  } else if (plan) {
    chip.dataset.chipKind = "plan";
    chip.dataset.planAction = "approve";
    chip.dataset.referenceLabel = plan.label;
    chip.title = plan.label;
  } else if (link) {
    chip.dataset.chipKind = "link";
    chip.dataset.linkUrl = link.url;
    chip.title = link.url;
  } else if (feishu) {
    chip.dataset.feishu = "1";
    chip.dataset.installationId = feishu.installationId;
    chip.dataset.openId = feishu.openId;
    chip.dataset.referenceLabel = feishu.label;
    chip.dataset.feishuDetail = feishu.detail ?? "";
    chip.dataset.chipKind = "feishu";
    chip.title = feishu.detail?.trim() || feishu.label;
  } else if (reference) {
    chip.dataset.referenceId = reference.referenceId;
    chip.dataset.referenceKind = reference.referenceKind;
    chip.dataset.referenceLabel = reference.label;
    chip.dataset.chipKind = reference.referenceKind;
    if (reference.referenceKind === "agent" || reference.referenceKind === "squad") {
      const intent = reference.intent === "do" || reference.intent === "ref" ? reference.intent : "auto";
      chip.dataset.mentionIntent = intent;
      chip.title = `${reference.label} · ${t(`chat.mentionIntent.${intent}`)}`;
      chip.addEventListener("click", (event) => {
        event.preventDefault();
        event.stopPropagation();
        const current = chip.dataset.mentionIntent === "do" || chip.dataset.mentionIntent === "ref"
          ? chip.dataset.mentionIntent
          : "auto";
        const next = current === "auto" ? "do" : current === "do" ? "ref" : "auto";
        chip.dataset.mentionIntent = next;
        chip.title = `${reference.label} · ${t(`chat.mentionIntent.${next}`)}`;
        chip.dispatchEvent(new Event("input", { bubbles: true }));
      });
    } else {
      chip.title = reference.label;
    }
  } else {
    if (!file) return chip;
    chipText.set(file.id, file.text);
    chip.dataset.path = file.path;
    chip.dataset.startLine = String(file.startLine);
    chip.dataset.endLine = String(file.endLine);
    if (file.isDirectory) chip.dataset.directory = "1";
    if (file.source === "terminal") chip.dataset.source = "terminal";
    const workspaceId = "workspaceId" in file ? file.workspaceId : "";
    if (workspaceId) chip.dataset.workspaceId = workspaceId;
    const kind = file.source === "terminal" ? "terminal" : file.isDirectory ? "folder" : isWholeFileChip(file) ? "file" : "line";
    chip.dataset.chipKind = kind;
    chip.title = kind === "line" ? `${file.path} ${lineRange(file)}` : (file.path || file.text);
  }

  const icon = document.createElement("span");
  icon.className = "composer-chip-icon";
  renderChipIcon(chip, icon);

  const label = document.createElement("span");
  label.className = "composer-chip-label";
  if (pasted) {
    label.textContent = chipLabel(pasted);
  } else if (plan) {
    label.textContent = plan.label;
  } else if (link) {
    label.textContent = linkChipLabel(link.url);
  } else {
    label.textContent = chipLabel(feishu ?? reference ?? {
      type: "chip",
      id: file?.id ?? "",
      path: file?.path ?? "",
      startLine: file?.startLine ?? 0,
      endLine: file?.endLine ?? 0,
      text: file?.text ?? "",
      isDirectory: file?.isDirectory,
      source: file?.source,
    });
  }

  const remove = document.createElement("button");
  remove.type = "button";
  remove.className = "composer-chip-remove";
  remove.tabIndex = -1;
  remove.contentEditable = "false";
  remove.setAttribute("aria-label", t("tags.remove", { name: label.textContent ?? "" }));
  render(createVNode(X, { size: 10 }), remove);
  bindChipRemove(chip, remove);

  chip.append(icon, label, remove);
  return chip;
}

function contextFromChip(chip: HTMLElement): ComposerNode & { type: "chip" } {
  const id = chip.dataset.contextId ?? "";
  if (chip.dataset.chipKind === "link" && chip.dataset.linkUrl) {
    const linkChip: ComposerLinkChipNode = {
      type: "chip",
      id,
      link: true,
      url: chip.dataset.linkUrl,
    };
    return linkChip;
  }
  if (chip.dataset.chipKind === "plan" && chip.dataset.planAction === "approve") {
    return {
      type: "chip",
      id,
      planAction: "approve",
      label: chip.dataset.referenceLabel || "批准计划：",
    };
  }
  if (chip.dataset.chipKind === "paste") {
    const pasteChip: ComposerPasteTextChipNode = {
      type: "chip",
      id,
      pastedText: true,
      pasteIndex: Number(chip.dataset.pasteIndex || "1"),
      extraLines: Number(chip.dataset.extraLines || "0"),
      text: chipText.get(id) || chip.dataset.pasteText || "",
    };
    return pasteChip;
  }
  if (chip.dataset.feishu === "1") {
    const feishuChip: ComposerFeishuChipNode = {
      type: "chip",
      id,
      feishu: true,
      installationId: chip.dataset.installationId ?? "",
      openId: chip.dataset.openId ?? "",
      label: chip.dataset.referenceLabel ?? "",
      detail: chip.dataset.feishuDetail ?? "",
    };
    return feishuChip;
  }
  const referenceKind = chip.dataset.referenceKind;
  if (referenceKind && ["agent", "squad", "skill", "mcp", "task", "requirement", "session", "workflow", "automation"].includes(referenceKind)) {
    const intent = chip.dataset.mentionIntent;
    return {
      type: "chip",
      id,
      referenceId: chip.dataset.referenceId ?? "",
      referenceKind: referenceKind as ComposerEntityKind,
      label: chip.dataset.referenceLabel ?? "",
      ...(intent === "do" || intent === "ref" || intent === "auto" ? { intent } : {}),
    };
  }
  const stored = contextById.value.get(id);
  return {
    type: "chip",
    id,
    path: stored?.path ?? chip.dataset.path ?? "",
    startLine: stored?.startLine ?? Number(chip.dataset.startLine || "1"),
    endLine: stored?.endLine ?? Number(chip.dataset.endLine || "1"),
    text: stored ? stored.text : (chipText.get(id) ?? ""),
    isDirectory: stored?.isDirectory ?? chip.dataset.directory === "1",
    source: stored?.source ?? (chip.dataset.source === "terminal" ? "terminal" : undefined),
    workspaceId: stored?.workspaceId || chip.dataset.workspaceId || undefined,
  };
}

function walk(node: Node, nodes: ComposerNode[]) {
  if (node.nodeType === Node.TEXT_NODE) {
    const raw = (node.textContent ?? "").replace(/\u00a0/g, " ");
    const value = stripNonCharacterKeyText(stripLineBreakPad(raw));
    if (!value && raw.includes(LINE_BREAK_PAD)) return;
    nodes.push({ type: "text", value });
    return;
  }
  if (!(node instanceof HTMLElement)) return;
  if (node.classList.contains("composer-chip")) {
    nodes.push(contextFromChip(node));
    return;
  }
  if (node.nodeName === "BR") {
    nodes.push({ type: "text", value: "\n" });
    return;
  }
  if (node.nodeName === "DIV" && nodes.length) {
    const last = nodes.at(-1);
    if (last?.type === "text") {
      if (!last.value.endsWith("\n")) last.value += "\n";
    } else {
      nodes.push({ type: "text", value: "\n" });
    }
  }
  for (const child of Array.from(node.childNodes)) walk(child, nodes);
}

function snapshot(): ComposerNode[] {
  const nodes: ComposerNode[] = [];
  if (!editor.value) return nodes;
  for (const child of Array.from(editor.value.childNodes)) walk(child, nodes);
  return nodes;
}

function visibleText(nodes = snapshot()) {
  return nodes
    .map((node) => (node.type === "chip" ? chipLabel(node) : node.value))
    .join("")
    .replace(/\u00a0/g, " ")
    .trim();
}

function isEmpty(nodes = snapshot()) {
  if (nodes.some((node) => node.type === "chip")) return false;
  return !nodes.some((node) => node.type === "text" && node.value.replace(/\u00a0/g, " ").trim());
}

function hasFieldContent(nodes = snapshot()) {
  if (nodes.some((node) => node.type === "chip")) return true;
  return nodes.some((node) => node.type === "text" && stripNonCharacterKeyText(stripLineBreakPad(node.value.replace(/\u00a0/g, " "))).length > 0);
}

function refreshEmpty(nodes = snapshot()) {
  editor.value?.classList.toggle("is-empty", !hasFieldContent(nodes));
}

function nodesText(nodes: ComposerNode[]) {
  return nodes.map((node) => (node.type === "text" ? node.value : " ")).join("");
}

const history = new ComposerHistory();

function entry(nodes: ComposerNode[]) {
  const selection = editor.value && readOffsets(editor.value);
  const end = selection ? selection.end : editText(nodes).length;
  return { nodes, start: selection?.start ?? end, end };
}

function rememberSelection() {
  const offsets = editor.value && readOffsets(editor.value);
  if (offsets && !ime.isComposing()) history.remember(offsets);
}

function replay(direction: -1 | 1) {
  const state = history.move(direction);
  if (!state || !editor.value) return;
  restore(state.nodes);
  selectOffsets(editor.value, state.start, state.end);
  emitChange("", true);
}

function applyEdit(nodes: ComposerNode[], caret: number) {
  if (!editor.value || locked.value) return;
  rememberSelection();
  restore(nodes);
  editor.value.focus();
  selectOffsets(editor.value, caret);
  emitChange();
}

function emitChange(group = "", replaying = false) {
  chipAction.value = null;
  const nodes = snapshot();
  if (!replaying && !ime.isComposing() && !closing && !locked.value) history.record(entry(nodes), group);
  lastEmitted = nodes;
  refreshEmpty(nodes);
  emit("change", nodes);
}

function chipPlainText(chip: HTMLElement): string | undefined {
  const node = contextFromChip(chip);
  if (isLinkChip(node)) return node.url;
  if (isPasteTextChip(node)) return node.text;
  if ((chip.dataset.chipKind === "file" || chip.dataset.chipKind === "folder") && "path" in node) {
    return node.path;
  }
}

function onFieldClick(event: MouseEvent) {
  const chip = event.target instanceof Element ? event.target.closest(".composer-chip") : null;
  if (!(chip instanceof HTMLElement) || locked.value || !chipPlainText(chip)) return;
  if (chipAction.value?.chip === chip) {
    chipAction.value = null;
    return;
  }
  const rect = chip.getBoundingClientRect();
  chipAction.value = {
    chip,
    left: rect.left,
    bottom: window.innerHeight - rect.top + 4,
    zIndex: nextPopupZIndex(),
  };
}

function convertChipToText() {
  const chip = chipAction.value?.chip;
  chipAction.value = null;
  const root = editor.value;
  if (!chip || !root?.contains(chip) || locked.value) return;
  const value = chipPlainText(chip);
  const selection = window.getSelection();
  if (!value || !selection) return;
  root.focus();
  const range = document.createRange();
  range.selectNode(chip);
  selection.removeAllRanges();
  selection.addRange(range);
  rememberSelection();
  insertNodesAtCaret([{ type: "text", value }]);
}

watch(chipAction, (action, _, onCleanup) => {
  if (!action) return;
  const controller = new AbortController();
  const { signal } = controller;
  const close = () => { chipAction.value = null; };
  document.addEventListener("pointerdown", (event) => {
    if (!(event.target instanceof Node)) return;
    if (!action.chip.contains(event.target) && !chipActionButton.value?.contains(event.target)) close();
  }, { capture: true, signal });
  window.addEventListener("scroll", close, { capture: true, signal });
  window.addEventListener("wheel", close, { passive: true, signal });
  window.addEventListener("resize", close, { signal });
  onCleanup(() => controller.abort());
});

watch(locked, (value) => {
  if (value) chipAction.value = null;
});

function placeCaretAfter(node: Node) {
  const selection = window.getSelection();
  if (!selection) return;
  const range = document.createRange();
  range.setStartAfter(node);
  range.collapse(true);
  selection.removeAllRanges();
  selection.addRange(range);
}

function insertText(value: string) {
  if (!value) return;
  if (!document.hasFocus()) {
    restore([...snapshot(), { type: "text", value }]);
    emitChange();
    return;
  }
  focus();
  document.execCommand("insertText", false, value);
  emitChange();
}

function isPlaceholderOnly(root: HTMLElement) {
  if (root.querySelector(".composer-chip, br")) return false;
  return !stripNonCharacterKeyText(stripLineBreakPad((root.textContent ?? "").replace(/\u00a0/g, " "))).length;
}

function insertChip(item: EditorSelectionContext) {
  const root = editor.value;
  if (!root) return;
  if (root.querySelector(`[data-context-id="${item.id}"]`)) return;

  rememberSelection();
  const chip = createChip(item);
  const space = document.createTextNode("\u00a0");
  // WKWebView 会在选区进入 contenteditable 时隐式聚焦。后台插入只改草稿。
  const foreground = document.hasFocus();
  const selection = foreground ? window.getSelection() : null;
  const range = selection && selection.rangeCount ? selection.getRangeAt(0) : null;
  if (isPlaceholderOnly(root)) {
    root.replaceChildren(chip, space);
  } else if (range && root.contains(range.commonAncestorContainer)) {
    range.deleteContents();
    range.insertNode(space);
    range.insertNode(chip);
  } else {
    root.append(chip, space);
  }
  if (foreground) placeCaretAfter(space);
  emitChange();
}

function insertMissing(contexts: EditorSelectionContext[]) {
  const root = editor.value;
  if (!root) return;
  for (const item of contexts) {
    if (!root.querySelector(`[data-context-id="${item.id}"]`)) insertChip(item);
  }
}

function restore(nodes: ComposerNode[]) {
  const root = editor.value;
  if (!root) return;
  chipAction.value = null;
  for (const chip of root.querySelectorAll<HTMLElement>(".composer-chip")) unmountChip(chip);
  root.replaceChildren();
  for (const node of nodes) {
    if (node.type === "text") {
      if (node.value.includes("\n")) {
        const parts = node.value.split("\n");
        parts.forEach((part, index) => {
          if (part) root.appendChild(document.createTextNode(part));
          if (index < parts.length - 1) root.appendChild(document.createElement("br"));
        });
      } else if (node.value) {
        root.appendChild(document.createTextNode(node.value));
      }
    } else {
      root.appendChild(createChip(node));
    }
  }
  if (root.lastChild?.nodeName === "BR") root.append(LINE_BREAK_PAD);
  refreshEmpty();
}

function resetDraft(nodes: ComposerNode[]) {
  restore(nodes);
  lastEmitted = snapshot();
  history.reset(entry(lastEmitted));
}

function clear() {
  const root = editor.value;
  if (!root) return;
  for (const chip of root.querySelectorAll<HTMLElement>(".composer-chip")) unmountChip(chip);
  root.replaceChildren();
  history.reset(entry([]));
  emitChange();
}

function ignorableCaretText(node: Node | null): node is Text {
  if (node?.nodeType !== Node.TEXT_NODE) return false;
  return !stripLineBreakPad(node.textContent ?? "").replace(/\u00a0/g, " ").trim();
}

/** 只有芯片时，WKWebView 会把光标画到这一行最右边。垫一个零宽字符，让光标贴在芯片后面。 */
function placeCaretAfterTrailingChip(root: HTMLElement) {
  const nodes = snapshot();
  const hasText = nodes.some((node) =>
    node.type === "text" && stripLineBreakPad(node.value.replace(/\u00a0/g, " ")).trim(),
  );
  if (hasText || !nodes.some((node) => node.type === "chip")) return false;

  let anchor: ChildNode | null = root.lastChild;
  while (anchor && ignorableCaretText(anchor)) anchor = anchor.previousSibling;
  if (!isChipElement(anchor)) return false;

  let pad: ChildNode | null = anchor.nextSibling;
  if (!ignorableCaretText(pad)) {
    const created = document.createTextNode(LINE_BREAK_PAD);
    anchor.after(created);
    pad = created;
  }
  const selection = window.getSelection();
  if (!selection) return false;
  const range = document.createRange();
  range.setStart(pad, pad.textContent?.length ?? 0);
  range.collapse(true);
  selection.removeAllRanges();
  selection.addRange(range);
  return true;
}

function onFieldMouseUp(event: MouseEvent) {
  if (event.button !== 0 || props.disabled || props.readonly) return;
  const root = editor.value;
  if (!root) return;
  // WebKit 在 mouseup 之后才把光标落到行尾，下一帧再拉回芯片后面。
  requestAnimationFrame(() => {
    const selection = window.getSelection();
    if (editor.value !== root || document.activeElement !== root || !selection?.isCollapsed) return;
    if (selection.anchorNode !== root || selection.anchorOffset !== root.childNodes.length) return;
    placeCaretAfterTrailingChip(root);
  });
}

function focus() {
  const root = editor.value;
  if (!root || !document.hasFocus()) return;
  const hadSelection = root.contains(window.getSelection()?.anchorNode ?? null);
  root.focus();
  if (hadSelection) return;
  if (placeCaretAfterTrailingChip(root)) return;
  const selection = window.getSelection();
  if (!selection) return;
  if (root.contains(selection.anchorNode)) return;
  const range = document.createRange();
  range.selectNodeContents(root);
  range.collapse(false);
  selection.removeAllRanges();
  selection.addRange(range);
}

function focusEnd() {
  const root = editor.value;
  if (!root || !document.hasFocus()) return;
  root.focus();
  if (!placeCaretAfterTrailingChip(root)) {
    const selection = window.getSelection();
    if (!selection) return;
    const range = document.createRange();
    range.selectNodeContents(root);
    range.collapse(false);
    selection.removeAllRanges();
    selection.addRange(range);
  }
  root.scrollTop = root.scrollHeight;
}

function serialize() {
  const nodes = snapshot();
  return {
    text: visibleText(nodes),
    nodes,
    empty: isEmpty(nodes),
  };
}

function syncChipContexts() {
  const root = editor.value;
  const ids = new Set(props.contexts.map((item) => item.id));
  if (!root) {
    trackedContextIds = ids;
    return;
  }
  let changed = false;
  for (const chip of [...root.querySelectorAll<HTMLElement>(".composer-chip")]) {
    const id = chip.dataset.contextId ?? "";
    const stored = contextById.value.get(id);
    if (trackedContextIds.has(id) && !ids.has(id)) {
      const next = chip.nextSibling;
      if (next?.nodeType === Node.TEXT_NODE && next.textContent === "\u00a0") next.remove();
      unmountChip(chip);
      chip.remove();
      changed = true;
      continue;
    }
    if (stored) chipText.set(id, stored.text);
  }
  trackedContextIds = ids;
  if (changed) emitChange();
}

function isChipElement(node: Node | null): node is HTMLElement {
  return node instanceof HTMLElement && node.classList.contains("composer-chip");
}

function isSpacerText(node: Node | null): node is Text {
  return node?.nodeType === Node.TEXT_NODE && (node.textContent === "\u00a0" || node.textContent === " ");
}

function skipEmptyText(node: Node | null, direction: "backward" | "forward"): Node | null {
  let current = node;
  while (current?.nodeType === Node.TEXT_NODE && !(current.textContent ?? "").length) {
    current = direction === "backward" ? current.previousSibling : current.nextSibling;
  }
  return current;
}

function insideField(root: HTMLElement, node: Node) {
  return node === root || root.contains(node);
}

function removeChipNode(chip: HTMLElement) {
  const spacer = chip.nextSibling;
  const anchor = chip.previousSibling;
  const parent = chip.parentNode;
  unmountChip(chip);
  const selection = window.getSelection();
  if (!selection) return;
  const range = document.createRange();
  if (isSpacerText(spacer)) {
    range.setStartBefore(chip);
    range.setEndAfter(spacer);
  } else {
    range.selectNode(chip);
  }
  selection.removeAllRanges();
  selection.addRange(range);
  if (document.execCommand("delete", false)) return;
  if (isSpacerText(spacer) && spacer.isConnected) spacer.remove();
  if (chip.isConnected) chip.remove();
  if (!parent) return;
  const caret = document.createRange();
  if (anchor?.isConnected && anchor.parentNode === parent) caret.setStartAfter(anchor);
  else caret.setStart(parent, 0);
  caret.collapse(true);
  selection.removeAllRanges();
  selection.addRange(caret);
}

function deleteChipForKey(key: "Backspace" | "Delete") {
  const root = editor.value;
  const selection = window.getSelection();
  if (!root || !selection?.rangeCount) return false;
  const range = selection.getRangeAt(0);
  if (!insideField(root, range.commonAncestorContainer)) return false;

  if (!selection.isCollapsed) {
    const chips = [...root.querySelectorAll<HTMLElement>(".composer-chip")].filter((chip) =>
      range.intersectsNode(chip),
    );
    if (!chips.length) return false;
    for (const chip of chips) unmountChip(chip);
    if (!document.execCommand("delete", false)) range.deleteContents();
    return true;
  }

  const { startContainer, startOffset } = range;
  if (key === "Backspace") {
    let node: Node | null = null;
    if (startContainer.nodeType === Node.TEXT_NODE) {
      const text = startContainer.textContent ?? "";
      if (startOffset === 0) node = startContainer.previousSibling;
      else if ((text === "\u00a0" || text === " ") && startOffset === text.length) node = startContainer.previousSibling;
      else return false;
    } else if (startContainer instanceof HTMLElement) {
      node = startContainer.childNodes[startOffset - 1] ?? null;
    }
    node = skipEmptyText(node, "backward");
    if (isSpacerText(node)) node = skipEmptyText(node.previousSibling, "backward");
    if (!isChipElement(node)) return false;
    removeChipNode(node);
    return true;
  }

  let node: Node | null = null;
  if (startContainer.nodeType === Node.TEXT_NODE) {
    const text = startContainer.textContent ?? "";
    if (startOffset !== text.length) return false;
    node = startContainer.nextSibling;
  } else if (startContainer instanceof HTMLElement) {
    node = startContainer.childNodes[startOffset] ?? null;
  }
  node = skipEmptyText(node, "forward");
  if (isSpacerText(node)) node = skipEmptyText(node.nextSibling, "forward");
  if (!isChipElement(node)) return false;
  removeChipNode(node);
  return true;
}

function isModifierCopyOrSelect(event: KeyboardEvent) {
  if (!(event.metaKey || event.ctrlKey) || event.altKey) return false;
  const key = event.key.toLowerCase();
  return key === "c" || key === "a";
}

function onKeydown(event: KeyboardEvent) {
  if (event.key === "Escape" && chipAction.value) {
    event.preventDefault();
    event.stopPropagation();
    chipAction.value = null;
    return;
  }
  if (props.disabled) return;
  if (props.readonly) {
    if (isModifierCopyOrSelect(event)) return;
    const nav = new Set([
      "ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown",
      "Home", "End", "PageUp", "PageDown", "Escape", "Tab",
      "Shift", "Meta", "Control", "Alt", "CapsLock",
    ]);
    if (nav.has(event.key) || event.key.startsWith("F")) return;
    event.preventDefault();
    return;
  }
  if (event.isComposing || ime.isComposing() || event.keyCode === 229) return;
  const key = event.key.toLowerCase();
  if ((event.metaKey || event.ctrlKey) && !event.altKey && (key === "z" || key === "y")) {
    event.preventDefault();
    event.stopPropagation();
    replay(key === "y" || event.shiftKey ? 1 : -1);
    return;
  }
  if (["Enter", "Backspace", "Delete"].includes(event.key)) rememberSelection();
  if ((event.key === "Backspace" || event.key === "Delete") && !event.isComposing) {
    if (deleteChipForKey(event.key)) {
      event.preventDefault();
      emitChange();
      return;
    }
  }
  if (event.key === "Enter" && !event.shiftKey) {
    const action = ime.classifyEnter(event);
    if (action === "ime") return;
    if (!props.enterToSubmit) {
      if (action === "confirm") return;
      event.preventDefault();
      if (editor.value) insertComposerLineBreak(editor.value);
      emitChange();
      return;
    }
    event.preventDefault();
    if (action === "submit" || (action === "confirm" && props.submitOnComposeConfirm)) emit("submit");
    return;
  }
  if (event.key === "Enter" && event.shiftKey) {
    const action = ime.classifyEnter(event);
    if (action === "ime" || action === "confirm") return;
    event.preventDefault();
    if (editor.value) insertComposerLineBreak(editor.value);
    emitChange();
  }
}

function selectedNodes() {
  const root = editor.value;
  const selection = window.getSelection();
  if (!root || !selection?.rangeCount || selection.isCollapsed) return null;
  const range = selection.getRangeAt(0);
  if (!insideField(root, range.commonAncestorContainer)) return null;
  const holder = document.createElement("div");
  holder.append(range.cloneContents());
  const nodes: ComposerNode[] = [];
  for (const child of Array.from(holder.childNodes)) walk(child, nodes);
  return nodes.some((node) => node.type === "chip" || (node.type === "text" && node.value)) ? { range, nodes } : null;
}

function plainClipboardText(nodes: ComposerNode[]) {
  return nodes.map(node => {
    if (node.type === "text") return node.value;
    return isPasteTextChip(node) ? node.text : chipLabel(node);
  }).join("");
}

function onCopy(event: ClipboardEvent, cut = false) {
  const selected = selectedNodes();
  if (!selected?.nodes.length) return;
  event.preventDefault();
  const plain = plainClipboardText(selected.nodes);
  event.clipboardData?.setData("text/plain", plain);
  event.clipboardData?.setData("text/html", composerClipboardHtml(selected.nodes, plain));
  if (!cut || locked.value) return;
  rememberSelection();
  for (const chip of [...(editor.value?.querySelectorAll<HTMLElement>(".composer-chip") ?? [])]) {
    if (selected.range.intersectsNode(chip)) unmountChip(chip);
  }
  selected.range.deleteContents();
  emitChange();
}

function insertNodesAtCaret(nodes: ComposerNode[]) {
  const root = editor.value;
  if (!root) return;
  focus();
  const selection = window.getSelection();
  const range = selection?.rangeCount && insideField(root, selection.getRangeAt(0).commonAncestorContainer)
    ? selection.getRangeAt(0)
    : null;
  if (range && !range.collapsed) {
    for (const chip of root.querySelectorAll<HTMLElement>(".composer-chip")) {
      if (range.intersectsNode(chip)) unmountChip(chip);
    }
    range.deleteContents();
  }
  const fragment = document.createDocumentFragment();
  let last: Node | null = null;
  for (const [index, node] of nodes.entries()) {
    if (node.type === "chip") {
      const chip = createChip("referenceKind" in node ? node : { ...node, id: crypto.randomUUID() });
      const space = document.createTextNode("\u00a0");
      const next = nodes[index + 1];
      fragment.append(chip);
      last = chip;
      if (!next || next.type !== "text" || !/^\s/.test(next.value)) {
        fragment.append(space);
        last = space;
      }
      continue;
    }
    const parts = node.value.split("\n");
    parts.forEach((part, index) => {
      if (part) {
        const text = document.createTextNode(part);
        fragment.append(text);
        last = text;
      }
      if (index < parts.length - 1) {
        const lineBreak = document.createElement("br");
        fragment.append(lineBreak);
        last = lineBreak;
      }
    });
  }
  if (isPlaceholderOnly(root)) root.replaceChildren(fragment);
  else if (range) range.insertNode(fragment);
  else root.append(fragment);
  if (last) placeCaretAfter(last);
  emitChange();
}

function onPaste(event: ClipboardEvent) {
  if (locked.value) {
    event.preventDefault();
    return;
  }
  rememberSelection();
  const entries = listOsDroppedEntries(event.clipboardData);
  const hasFiles = entries.some((entry) => entry.path || entry.isDirectory || entry.file);
  if (hasFiles) {
    event.preventDefault();
    emit("paste-os-files", entries);
    return;
  }
  const copied = decodeComposerClipboard(event.clipboardData?.getData("text/html") ?? "");
  if (copied?.length) {
    event.preventDefault();
    insertNodesAtCaret(copied);
    return;
  }
  const text = event.clipboardData?.getData("text/plain") ?? "";
  const webLink = text ? pastedWebLink(text) : null;
  if (webLink) {
    event.preventDefault();
    const linkChip: ComposerLinkChipNode = {
      type: "chip",
      id: crypto.randomUUID(),
      link: true,
      url: webLink,
    };
    insertNodesAtCaret([linkChip]);
    return;
  }
  if (text && isMultilineClipboardText(text)) {
    event.preventDefault();
    const pasteIndex = nextPasteChipIndex(editor.value);
    const pasteChip: ComposerPasteTextChipNode = {
      type: "chip",
      id: crypto.randomUUID(),
      pastedText: true,
      pasteIndex,
      extraLines: pastedExtraLineCount(text),
      text,
    };
    insertNodesAtCaret([pasteChip]);
    return;
  }
  if (text) {
    event.preventDefault();
    insertNodesAtCaret([{ type: "text", value: text }]);
    return;
  }
  if (event.clipboardData?.types.includes("text/html")) {
    event.preventDefault();
    const template = document.createElement("template");
    template.innerHTML = event.clipboardData.getData("text/html");
    template.content.querySelectorAll("script,style").forEach(node => node.remove());
    const value = template.content.textContent;
    if (value) insertNodesAtCaret([{ type: "text", value }]);
    return;
  }
  // 资源列表的复制写在系统剪贴板，WebView 的 paste 事件里经常没有 File。
  event.preventDefault();
  emit("paste-os-files", []);
}

let externalDropHtml: string | null = null;

function restoreExternalDrop() {
  const root = editor.value;
  const html = externalDropHtml;
  if (!root || html === null || root.innerHTML === html) return;
  externalDropHtml = null;
  // unmountChip 会删 chipText；不在 props.contexts 里的芯片（粘贴、insertNodesAtCaret 创建的）要靠它取正文
  const savedText = new Map(chipText);
  for (const chip of root.querySelectorAll<HTMLElement>(".composer-chip")) unmountChip(chip);
  root.innerHTML = html;
  for (const [id, text] of savedText) chipText.set(id, text);
  hydrateChips(root);
  emitChange();
}

function beginExternalDrop() {
  if (!editor.value || externalDropHtml !== null) return;
  externalDropHtml = editor.value.innerHTML;
  requestAnimationFrame(() => {
    restoreExternalDrop();
    externalDropHtml = null;
  });
}

function onBeforeInput(event: InputEvent) {
  if (locked.value) {
    event.preventDefault();
    return;
  }
  if (event.inputType === "historyUndo" || event.inputType === "historyRedo") {
    event.preventDefault();
    replay(event.inputType === "historyUndo" ? -1 : 1);
    return;
  }
  rememberSelection();
  if (externalDropHtml === null) return;
  event.preventDefault();
}

function keepUncommitted() {
  if (ime.isComposing() || closing || !editor.value || document.activeElement === editor.value) return false;
  if (nodesText(snapshot()).length >= nodesText(lastEmitted).length) return false;
  restore(lastEmitted);
  return true;
}

function onInput(event: Event) {
  if (closing || props.readonly) return;
  if (externalDropHtml !== null) {
    restoreExternalDrop();
    return;
  }
  // 失焦取消输入法时，浏览器会把未上屏的字抹掉再触发 input。留下上屏前的全文。
  if (keepUncommitted()) return;
  // 撤回会把卸掉图标的芯片原样放回来，这里补上类型图标和移除按钮。
  if (editor.value) hydrateChips(editor.value);
  const type = (event as InputEvent).inputType;
  emitChange(type === "insertText" || type === "deleteContentBackward" || type === "deleteContentForward" ? type : "");
}

function onCompositionEnd() {
  ime.compositionEnd();
  if (closing || props.readonly || keepUncommitted()) return;
  emitChange();
}

onMounted(async () => {
  if (props.initialNodes?.length) restore(props.initialNodes);
  else refreshEmpty();
  syncChipContexts();
  history.reset(entry(snapshot()));
  await nextTick();
  emitChange();
});

// 只读副本（粘在列表顶上的提问）会换消息但不一定换组件。initialNodes 只在挂载时写一次的话，顶上会一直留着前一轮的正文。
watch(
  () => (props.readonly ? nodesText(props.initialNodes ?? []) : ""),
  (text, previous) => {
    if (!props.readonly || text === previous) return;
    restore(props.initialNodes ?? []);
  },
);

watch(
  () => props.contexts.map((item) => `${item.id}:${item.text}`).join("|"),
  () => syncChipContexts(),
);

onBeforeUnmount(() => {
  closing = true;
  if (!props.readonly && editor.value) emitChange();
  ime.dispose();
  if (!editor.value) return;
  for (const chip of editor.value.querySelectorAll<HTMLElement>(".composer-chip")) unmountChip(chip);
});

defineExpose({
  focus,
  focusEnd,
  clear,
  insertChip,
  insertText,
  insertMissing,
  restore: resetDraft,
  applyEdit,
  snapshot,
  serialize,
  isEmpty,
  beginExternalDrop,
  getEditorEl: () => editor.value,
  notifyChange: () => emitChange(),
  isComposing: () => ime.isComposing(),
});
</script>

<template>
  <div
    ref="editor"
    class="composer-field vs-scroll is-empty"
    :class="{ 'is-readonly': readonly }"
    :contenteditable="disabled || readonly ? 'false' : 'true'"
    role="textbox"
    aria-multiline="true"
    :aria-readonly="readonly || undefined"
    :data-placeholder="placeholder"
    spellcheck="false"
    @keydown="onKeydown"
    @compositionstart="ime.compositionStart"
    @compositionupdate="onInput"
    @compositionend="onCompositionEnd"
    @beforeinput="onBeforeInput"
    @copy="onCopy($event)"
    @cut="onCopy($event, true)"
    @paste="onPaste"
    @input="onInput"
    @mouseup="onFieldMouseUp"
    @click="onFieldClick"
  />
  <Teleport to="body">
    <button
      v-if="chipAction"
      ref="chipActionButton"
      type="button"
      class="composer-chip-text-action"
      :style="{ left: `${chipAction.left}px`, bottom: `${chipAction.bottom}px`, zIndex: chipAction.zIndex }"
      @mousedown.prevent
      @click.stop="convertChipToText"
    >
      {{ t(chipAction.chip.dataset.chipKind === "link" ? "chat.unlinkChip" : "chat.convertChipToText") }}
    </button>
  </Teleport>
</template>
