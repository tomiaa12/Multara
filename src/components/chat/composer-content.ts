import { t } from "../../i18n";

export type ComposerFileChipNode = {
  type: "chip";
  id: string;
  path: string;
  startLine: number;
  endLine: number;
  text: string;
  isDirectory?: boolean;
  source?: "terminal";
  /** 工作区内的相对路径要靠它拼成绝对路径；系统拖入的绝对路径可以不带。 */
  workspaceId?: string;
};

export type PromptWorkspace = {
  id: string;
  workPath?: string | null;
  sourcePath?: string | null;
};

export type ComposerEntityKind = "agent" | "squad" | "skill" | "mcp" | "task" | "requirement" | "session" | "workflow" | "automation";

export type MentionIntent = "auto" | "do" | "ref";

export type ComposerReferenceChipNode = {
  type: "chip";
  id: string;
  referenceId: string;
  referenceKind: ComposerEntityKind;
  label: string;
  intent?: MentionIntent;
};

export function mentionIntentOf(node: ComposerReferenceChipNode): MentionIntent {
  return node.intent === "do" || node.intent === "ref" ? node.intent : "auto";
}

export function nextMentionIntent(intent: MentionIntent): MentionIntent {
  if (intent === "auto") return "do";
  if (intent === "do") return "ref";
  return "auto";
}

export function collectMentions(nodes: ComposerNode[]) {
  return nodes.flatMap((node) =>
    isReferenceChip(node) && (node.referenceKind === "agent" || node.referenceKind === "squad")
      ? [{ kind: node.referenceKind, id: node.referenceId, intent: mentionIntentOf(node) }]
      : [],
  );
}

export type ComposerFeishuChipNode = {
  type: "chip";
  id: string;
  feishu: true;
  installationId: string;
  openId: string;
  label: string;
  /** 悬停：集成名、完整 open_id、最近私聊标题。 */
  detail?: string;
};

export type ComposerPasteTextChipNode = {
  type: "chip";
  id: string;
  pastedText: true;
  pasteIndex: number;
  extraLines: number;
  text: string;
};

/** 批准计划写进输入框的芯片，正文仍是计划标题。 */
export type ComposerPlanChipNode = {
  type: "chip";
  id: string;
  planAction: "approve";
  /** 含冒号，例如「批准计划：」 */
  label: string;
};

export type ComposerLinkChipNode = {
  type: "chip";
  id: string;
  link: true;
  url: string;
};

export type ComposerChipNode =
  | ComposerFileChipNode
  | ComposerReferenceChipNode
  | ComposerFeishuChipNode
  | ComposerPasteTextChipNode
  | ComposerPlanChipNode
  | ComposerLinkChipNode;

export type ComposerNode =
  | { type: "text"; value: string }
  | ComposerChipNode;

// 围栏长度可变（见 fencedBlock），收尾用反向引用匹配同长围栏；旧内容固定 ``` 同样能解析。
// 代码引用围栏可选：超大选区只发 path:range，不内联正文。
const CITATION_PATTERN =
  /\[代码引用\][ \t]+(.+):(\d+)(?:-(\d+))?(?:\n(`{3,})[^\n]*\n([\s\S]*?)\4(?!`))?/g;
const FOLDER_PATTERN =
  /\[文件夹\][ \t]+([^\n]+)(?:\n(`{3,})[^\n]*\n([\s\S]*?)\2(?!`))?/g;
const FILE_PATTERN =
  /\[文件\][ \t]+([^\n]+)(?:\n(`{3,})[^\n]*\n([\s\S]*?)\2(?!`))?/g;
const MIN_FENCE_LENGTH = 3;

/** 选区内联正文行数上限；超过则只发路径+行号（参考 VS Code 超预算丢弃选区正文）。 */
export const MAX_INLINE_SELECTION_LINES = 400;
/** 选区内联正文字节近似上限（按 UTF-16 length）。 */
export const MAX_INLINE_SELECTION_CHARS = 32_000;

export function isOversizedInlineSelection(
  text: string,
  startLine: number,
  endLine: number,
): boolean {
  const lineSpan = Math.max(0, endLine - startLine) + 1;
  const textLines = text.length ? text.split(/\r\n|\r|\n/).length : 0;
  const lines = Math.max(lineSpan, textLines);
  return lines > MAX_INLINE_SELECTION_LINES || text.length > MAX_INLINE_SELECTION_CHARS;
}

/** 围栏比内容里最长的连续反引号多一个，内容含 ``` 时不会提前截断。 */
export function fencedBlock(text: string) {
  const longest = (text.match(/`+/g) ?? []).reduce((max, run) => Math.max(max, run.length), 0);
  const fence = "`".repeat(Math.max(MIN_FENCE_LENGTH, longest + 1));
  return `${fence}\n${text}\n${fence}`;
}
const REFERENCE_PATTERN =
  /\[实体引用\][ \t]+(agent|squad|skill|mcp|task|requirement|session|workflow|automation)[ \t]+([^\s]+)[ \t]+([^\n]+)/g;
const ASSIGNMENT_PATTERN =
  /\[指派要求\][^\n]*\n(?:-[^\n]*\n?)+/g;
const PASTE_PATTERN =
  /\[粘贴文本\][ \t]+(\d+)\n(`{3,})[^\n]*\n([\s\S]*?)\2(?!`)/g;
const LINK_PATTERN = /\[网页链接\][ \t]+(https?:\/\/\S+)/g;
const FEISHU_PATTERN = /\[飞书联系人\][ \t]+(\S+)[ \t]+(\S+)[ \t]+([^\n]+)/g;

export function isReferenceChip(node: ComposerNode): node is ComposerReferenceChipNode {
  return node.type === "chip" && "referenceKind" in node;
}

export function isFeishuChip(node: ComposerNode): node is ComposerFeishuChipNode {
  return node.type === "chip" && "feishu" in node && node.feishu === true;
}

export function isPasteTextChip(node: ComposerNode): node is ComposerPasteTextChipNode {
  return node.type === "chip" && "pastedText" in node && node.pastedText === true;
}

export function isPlanChip(node: ComposerNode): node is ComposerPlanChipNode {
  return node.type === "chip" && "planAction" in node && node.planAction === "approve";
}

export function isLinkChip(node: ComposerNode): node is ComposerLinkChipNode {
  return node.type === "chip" && "link" in node && node.link === true;
}

/** 发出去的粘贴块展开成原文，不再显示「粘贴的文本」芯片。 */
export function expandPastedTextNodes(nodes: ComposerNode[]): ComposerNode[] {
  return nodes.flatMap((node) => {
    if (!isPasteTextChip(node) || !node.text) return [node];
    return [{ type: "text" as const, value: node.text }];
  });
}

/** 同一集成、同一个 open_id 只留第一次。 */
export function feishuRecipients(nodes: ComposerNode[]): ComposerFeishuChipNode[] {
  const seen = new Set<string>();
  const recipients: ComposerFeishuChipNode[] = [];
  for (const node of nodes) {
    if (!isFeishuChip(node)) continue;
    const key = `${node.installationId}\n${node.openId}`;
    if (seen.has(key)) continue;
    seen.add(key);
    recipients.push(node);
  }
  return recipients;
}

export function isFileChip(node: ComposerNode): node is ComposerFileChipNode {
  return node.type === "chip" && "path" in node;
}

export function fileName(path: string) {
  return path.split(/[\\/]/).pop() || path;
}

export function lineRange(item: { startLine: number; endLine: number }) {
  return item.startLine === item.endLine
    ? `(${item.startLine})`
    : `(${item.startLine}-${item.endLine})`;
}

export function isWholeFileChip(item: { startLine: number; endLine: number; isDirectory?: boolean }) {
  return !item.isDirectory && item.startLine < 1;
}

const CHIP_MARK = "\u2060";

const REFERENCE_PREFIX: Record<ComposerEntityKind, string> = {
  agent: "@",
  squad: "@",
  skill: "/",
  mcp: "",
  task: "#",
  requirement: "",
  session: "",
  workflow: "",
  automation: "",
};

function isOpaqueDirectoryId(name: string) {
  return /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(name);
}

export function chipLabel(item: ComposerChipNode) {
  if (isLinkChip(item)) return item.url;
  if (isPlanChip(item)) return item.label;
  if (isPasteTextChip(item)) {
    return t("chat.chip.pastedText", { index: item.pasteIndex, extra: item.extraLines });
  }
  if (isFeishuChip(item)) return `@${item.label}`;
  if (isReferenceChip(item)) {
    if (item.referenceKind === "requirement") return t("chat.chip.requirement", { name: item.label });
    if (item.referenceKind === "session") return t("chat.chip.session", { name: item.label });
    if (item.referenceKind === "workflow") return t("chat.chip.workflow", { name: item.label });
    if (item.referenceKind === "automation") return t("chat.chip.automation", { name: item.label });
    const prefix = REFERENCE_PREFIX[item.referenceKind];
    return `${prefix}${item.label}`;
  }
  if (item.source === "terminal") return t("chat.chip.terminal", { range: lineRange(item) });
  if (item.isDirectory || isWholeFileChip(item)) {
    const base = fileName(item.path);
    const alias = item.isDirectory && item.text && !item.text.includes("\n") ? item.text : "";
    if (alias && (!base || isOpaqueDirectoryId(base))) return alias;
    return base || alias || item.path;
  }
  return `${fileName(item.path)} ${lineRange(item)}`;
}

function markedChipLabel(item: ComposerChipNode) {
  return `${CHIP_MARK}${chipLabel(item)}${CHIP_MARK}`;
}

function cleanVisibleText(value: string) {
  return value.replaceAll(CHIP_MARK, "");
}

function decodeReferencePart(value: string) {
  try {
    return decodeURIComponent(value);
  } catch {
    return value;
  }
}

function isAbsolutePath(path: string) {
  return path.startsWith("/") || /^[A-Za-z]:\//.test(path);
}

function workspaceRoot(workspaceId: string | undefined, workspaces: PromptWorkspace[]) {
  if (!workspaceId) return "";
  const workspace = workspaces.find((item) => item.id === workspaceId);
  return (workspace?.workPath || workspace?.sourcePath || "").replaceAll("\\", "/").replace(/\/+$/, "");
}

/**
 * 发给智能体的路径。界面只显示短名字，这里必须是磁盘上的位置。
 * 已是绝对路径就原样用；工作区内的相对路径拼上该工作区根目录。
 * 传了工作区列表、却只剩一个对不上的名字（没有斜杠）时返回空，避免把 `work` 当成目录。
 */
export function locatedChipPath(node: { path: string; workspaceId?: string }, workspaces: PromptWorkspace[] = []) {
  const path = node.path.replaceAll("\\", "/").replace(/\/+$/, "");
  if (!path) return workspaceRoot(node.workspaceId, workspaces);
  if (isAbsolutePath(path)) return path;
  const root = workspaceRoot(node.workspaceId, workspaces);
  if (root) return `${root}/${path}`;
  if (workspaces.length && !path.includes("/")) return "";
  return path;
}

export function formatAgentPrompt(
  nodes: ComposerNode[],
  options: { directMentions?: boolean; workspaces?: PromptWorkspace[] } = {},
) {
  const assignees = nodes.flatMap((node) =>
    isReferenceChip(node) && (node.referenceKind === "agent" || node.referenceKind === "squad")
      ? [`${node.referenceKind}:${node.referenceId}:${node.label}`]
      : [],
  );
  const citations = nodes.flatMap((node) => {
    if (isReferenceChip(node)) {
      return [`[实体引用] ${node.referenceKind} ${encodeURIComponent(node.referenceId)} ${encodeURIComponent(node.label)}`];
    }
    if (isFeishuChip(node)) {
      return [`[飞书联系人] ${encodeURIComponent(node.installationId)} ${encodeURIComponent(node.openId)} ${encodeURIComponent(node.label)}`];
    }
    if (isLinkChip(node)) {
      return [`[网页链接] ${node.url}`];
    }
    if (!isFileChip(node)) return [];
    if (!node.path && !(node.isDirectory && node.workspaceId)) return [];
    const located = node.source === "terminal" ? "" : locatedChipPath(node, options.workspaces ?? []);
    if (node.source !== "terminal" && !located) return [];
    if (node.source === "terminal") {
      if (!node.text.trim() || isOversizedInlineSelection(node.text, node.startLine, node.endLine)) {
        return [];
      }
      const location = node.startLine === node.endLine ? `${node.startLine}` : `${node.startLine}-${node.endLine}`;
      return [`[终端] ${location}\n${fencedBlock(node.text)}`];
    }
    // 整文件 / 文件夹只发路径引用（对齐 VS Code Agent Host），正文由运行时按需读取。
    // 小选区仍内联；超大选区只发 path:range。历史全文围栏仍可由 parseUserPromptNodes 回放。
    if (node.isDirectory) {
      return [`[文件夹] ${located}`];
    }
    if (isWholeFileChip(node)) {
      return [`[文件] ${located}`];
    }
    const location = node.startLine === node.endLine
      ? `${located}:${node.startLine}`
      : `${located}:${node.startLine}-${node.endLine}`;
    const inline = node.text.trim()
      && !isOversizedInlineSelection(node.text, node.startLine, node.endLine);
    if (!inline) return [`[代码引用] ${location}`];
    return [`[代码引用] ${location}\n${fencedBlock(node.text)}`];
  });
  const hasPaste = nodes.some(isPasteTextChip);
  const visibleRaw = nodes
    .map((node) => {
      if (node.type !== "chip") return node.value;
      if (isPasteTextChip(node)) return node.text;
      if (isPlanChip(node)) return node.label;
      return markedChipLabel(node);
    })
    .join("")
    .replace(/\u00a0/g, " ");
  // 粘贴正文要保留行首缩进，只去掉整段首尾空行。
  const visible = hasPaste ? visibleRaw.replace(/^\n+|\n+$/g, "") : visibleRaw.trim();
  const assignment = !options.directMentions && assignees.length
    ? `[指派要求] 以下是用户点名的候选人，尚未派发。意图是让他做就派给他；自动档就派出去或说明原因；仅参考就不要派：\n${assignees.map((item) => `- ${item}`).join("\n")}`
    : "";
  return [...citations, assignment, visible].filter((part) => part.trim()).join("\n\n");
}

export function visiblePromptText(content: string) {
  return parseUserPromptNodes(content)
    .map((node) => (node.type === "chip" ? chipLabel(node) : node.value))
    .join("")
    .replace(/\s+/g, " ")
    .trim();
}

/** 自动标题用：优先人文文本，避免文件夹/文件 chip（尤其是 UUID 目录名）抢占截断标题。 */
export function titleSeedText(content: string) {
  const textOnly = parseUserPromptNodes(content)
    .flatMap((node) => (node.type === "text" ? [node.value] : []))
    .join("")
    .replace(/\s+/g, " ")
    .trim();
  return textOnly || visiblePromptText(content);
}

/** 批准消息开头的「批准计划：」收成芯片，后面的标题留在输入框正文。 */
export function nodesWithPlanApproveChip(content: string, messageId: string, actionName: string): ComposerNode[] {
  const parsed = parseUserPromptNodes(content);
  const first = parsed[0];
  if (first?.type !== "text") return parsed;
  const name = actionName.trim();
  if (!name) return parsed;
  const label = [`${name}：`, `${name}: `, `${name}:`].find((prefix) => first.value.startsWith(prefix));
  if (!label) return parsed;
  const rest = first.value.slice(label.length).replace(/^\s+/, "");
  const chip: ComposerPlanChipNode = {
    type: "chip",
    id: `plan-approve:${messageId}`,
    planAction: "approve",
    label,
  };
  return rest ? [chip, { type: "text", value: rest }, ...parsed.slice(1)] : [chip, ...parsed.slice(1)];
}

/** 按在原文里出现的先后收集引用。按类型分别 replace 会把文件夹整组排到文件前面。 */
function collectCitations(content: string): { citations: ComposerChipNode[]; visible: string } {
  const matches: { index: number; length: number; citation: ComposerChipNode }[] = [];
  const collect = (pattern: RegExp, build: (match: RegExpExecArray) => ComposerChipNode) => {
    pattern.lastIndex = 0;
    for (let match = pattern.exec(content); match; match = pattern.exec(content)) {
      matches.push({ index: match.index, length: match[0].length, citation: build(match) });
    }
  };
  collect(REFERENCE_PATTERN, (match) => {
    const decodedId = decodeReferencePart(match[2] ?? "");
    const referenceKind = match[1] as ComposerEntityKind;
    return {
      type: "chip",
      id: `${referenceKind}:${decodedId}`,
      referenceId: decodedId,
      referenceKind,
      label: decodeReferencePart(match[3] ?? ""),
    };
  });
  collect(CITATION_PATTERN, (match) => {
    const path = match[1] ?? "";
    const start = match[2] ?? "0";
    const end = match[3] ?? start;
    return {
      type: "chip",
      id: `${path}:${start}-${end}`,
      path,
      startLine: Number(start),
      endLine: Number(end),
      text: match[5]?.replace(/\n$/, "") ?? "",
    };
  });
  collect(FOLDER_PATTERN, (match) => {
    const path = match[1] ?? "";
    return {
      type: "chip",
      id: `${path}:folder`,
      path,
      startLine: 0,
      endLine: 0,
      text: match[3]?.replace(/\n$/, "") ?? "",
      isDirectory: true,
    };
  });
  collect(FILE_PATTERN, (match) => {
    const path = match[1] ?? "";
    return {
      type: "chip",
      id: `${path}:file`,
      path,
      startLine: 0,
      endLine: 0,
      text: match[3]?.replace(/\n$/, "") ?? "",
    };
  });
  collect(FEISHU_PATTERN, (match) => {
    const installationId = decodeReferencePart(match[1] ?? "");
    const openId = decodeReferencePart(match[2] ?? "");
    const label = decodeReferencePart(match[3] ?? "");
    return {
      type: "chip",
      id: `feishu:${installationId}:${openId}`,
      feishu: true,
      installationId,
      openId,
      label,
    };
  });
  collect(LINK_PATTERN, (match) => {
    const url = match[1] ?? "";
    return { type: "chip", id: `link:${url}`, link: true, url };
  });
  collect(PASTE_PATTERN, (match) => {
    const pasteIndex = Number(match[1]) || 1;
    const text = match[3]?.replace(/\n$/, "") ?? "";
    return {
      type: "chip",
      id: `paste:${pasteIndex}:${text.length}`,
      pastedText: true,
      pasteIndex,
      extraLines: Math.max(0, text.split(/\r\n|\r|\n/).length - 1),
      text,
    };
  });
  const ordered = matches.sort((a, b) => a.index - b.index || b.length - a.length);
  const kept: typeof ordered = [];
  let cursor = -1;
  for (const match of ordered) {
    if (match.index < cursor) continue;
    kept.push(match);
    cursor = match.index + match.length;
  }
  let visible = content;
  for (const match of [...kept].reverse()) {
    visible = `${visible.slice(0, match.index)}${visible.slice(match.index + match.length)}`;
  }
  visible = visible
    .replace(ASSIGNMENT_PATTERN, "")
    .replace(/^\n+/, "")
    .replace(/\n{3,}/g, "\n\n")
    .replace(/\u00a0/g, " ");
  return { citations: kept.map((match) => match.citation), visible };
}

export function parseUserPromptNodes(content: string): ComposerNode[] {
  const { citations, visible } = collectCitations(content);

  if (!citations.length) {
    const text = visible.trim();
    return text ? [{ type: "text", value: visible.replace(/^\n+/, "").replace(/\n+$/, "") || text }] : [];
  }

  const nodes: ComposerNode[] = [];
  let rest = visible.trim();
  for (const citation of citations) {
    let label = chipLabel(citation);
    let marked = markedChipLabel(citation);
    let markedIndex = rest.indexOf(marked);
    let index = markedIndex >= 0 ? markedIndex : rest.indexOf(label);
    // 项目根目录发出去后路径落在工作区 id 上，显示名留在正文标记里。
    if (index < 0 && isFileChip(citation) && citation.isDirectory) {
      const token = new RegExp(`${CHIP_MARK}([^${CHIP_MARK}]+)${CHIP_MARK}`).exec(rest);
      const alias = token?.[1] ?? "";
      if (alias && alias !== label) {
        citation.text = alias;
        label = alias;
        marked = `${CHIP_MARK}${alias}${CHIP_MARK}`;
        markedIndex = rest.indexOf(marked);
        index = markedIndex;
      }
    }
    const consumed = markedIndex >= 0 ? marked.length : label.length;
    if (index >= 0) {
      const before = cleanVisibleText(rest.slice(0, index));
      if (before) nodes.push({ type: "text", value: before });
      nodes.push(citation);
      rest = rest.slice(index + consumed);
    } else {
      nodes.push(citation);
    }
  }
  const tail = cleanVisibleText(rest);
  if (tail) nodes.push({ type: "text", value: tail });
  return nodes;
}

export function isPastedImage(attachment: { name: string; mimeType: string; path?: string }) {
  if (!attachment.mimeType.startsWith("image/")) return false;
  if (/^paste\./i.test(attachment.name)) return true;
  return Boolean(attachment.path?.replaceAll("\\", "/").includes("multara-paste"));
}
