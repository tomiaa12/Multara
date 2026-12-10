import type { ComposerNode } from "../components/chat/composer-content";

const drafts = new Map<string, ComposerNode[]>();
/** 切走前刚记下的全文。这一拍里卸载输入框可能再交来一份更短的快照，不要盖掉。 */
const sealed = new Set<string>();

function cloneNodes(nodes: ComposerNode[]) {
  return nodes.map((node) => ({ ...node }));
}

export function composerDraftText(nodes: ComposerNode[]) {
  return nodes.map((node) => (node.type === "text" ? node.value : " ")).join("");
}

export function readComposerDraft(key: string) {
  return cloneNodes(drafts.get(key) ?? []);
}

export function writeComposerDraft(key: string, nodes: ComposerNode[]) {
  if (!key) return;
  const next = cloneNodes(nodes);
  const prev = drafts.get(key) ?? [];
  if (sealed.has(key) && composerDraftText(next).length < composerDraftText(prev).length) return;
  drafts.set(key, next);
}

export function sealComposerDraft(key: string) {
  if (!key) return;
  sealed.add(key);
  queueMicrotask(() => {
    sealed.delete(key);
  });
}
