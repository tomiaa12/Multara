import type { ComposerEntityKind, ComposerNode, ComposerReferenceChipNode } from "./composer-content";

export type ComposerSuggestCategory = ComposerEntityKind;

/** @ / + 菜单一级分类（含动作项与实体类） */
export type ComposerSuggestCategoryId =
  | ComposerSuggestCategory
  | "file"
  | "canvas"
  | "issue"
  | "pullRequest"
  | "feishu"
  | "integration";

export type ComposerEntityItem = {
  id: string;
  kind: ComposerEntityKind;
  label: string;
  description?: string;
  avatar?: string | null;
  /** Skills / MCP 的来源目录，用来画和菜单里一样的图标。 */
  owner?: string;
  group: string;
};

export type ComposerTrigger = {
  symbol: "@" | "/" | "#";
  category: ComposerSuggestCategoryId;
  query: string;
};

const TRIGGER_CATEGORIES: Record<ComposerTrigger["symbol"], ComposerSuggestCategory> = {
  "@": "agent",
  "/": "skill",
  "#": "task",
};

export function activeComposerTrigger(text: string): ComposerTrigger | null {
  const match = text.match(/(?:^|\s)([@/#])([^\s]*)$/);
  if (!match) return null;
  const symbol = match[1] as ComposerTrigger["symbol"];
  const query = match[2] ?? "";
  // `/foo/bar` 这类路径不是 slash skill；查询里再出现 / 或 \ 就不当触发
  if (symbol === "/" && /[/\\]/.test(query)) return null;
  return { symbol, category: TRIGGER_CATEGORIES[symbol], query };
}

export function filterComposerEntities(items: ComposerEntityItem[], query: string) {
  const normalized = query.trim().toLowerCase();
  if (!normalized) return items;
  return items.filter((item) =>
    item.label.toLowerCase().includes(normalized)
    || item.description?.toLowerCase().includes(normalized),
  );
}

export function referenceNode(item: ComposerEntityItem): ComposerReferenceChipNode {
  return {
    type: "chip",
    id: `${item.kind}:${item.id}`,
    referenceId: item.id,
    referenceKind: item.kind,
    label: item.label,
  };
}

export function replaceTriggerWithChip(
  nodes: ComposerNode[],
  trigger: ComposerTrigger,
  chip: ComposerNode,
): ComposerNode[] {
  const next = nodes.map((node) => (node.type === "text" ? { ...node } : node));
  const tokenPattern = new RegExp(`(^|\\s)\\${trigger.symbol}[^\\s]*$`);
  for (let index = next.length - 1; index >= 0; index -= 1) {
    const node = next[index];
    if (node.type !== "text") continue;
    const match = node.value.match(tokenPattern);
    if (!match) continue;
    const token = match[0].slice(match[1].length);
    node.value = node.value.slice(0, node.value.length - token.length);
    next.splice(index + 1, 0, chip, { type: "text", value: " " });
    return next;
  }
  next.push(chip, { type: "text", value: " " });
  return next;
}

export function replaceTriggerWithReference(
  nodes: ComposerNode[],
  trigger: ComposerTrigger,
  item: ComposerEntityItem,
): ComposerNode[] {
  return replaceTriggerWithChip(nodes, trigger, referenceNode(item));
}

/** 去掉末尾触发符（如 @query），不插入引用；+ 菜单选文件时用 */
export function removeComposerTrigger(
  nodes: ComposerNode[],
  trigger: ComposerTrigger,
): ComposerNode[] {
  const tokenPattern = new RegExp(`(^|\\s)\\${trigger.symbol}[^\\s]*$`);
  for (let index = nodes.length - 1; index >= 0; index -= 1) {
    const node = nodes[index];
    if (node.type !== "text") continue;
    const match = node.value.match(tokenPattern);
    if (!match) continue;
    const next = nodes.map((item) => (item.type === "text" ? { ...item } : item));
    const text = next[index];
    if (text.type !== "text") return nodes;
    const token = match[0].slice(match[1].length);
    text.value = text.value.slice(0, text.value.length - token.length);
    return next;
  }
  return nodes;
}
