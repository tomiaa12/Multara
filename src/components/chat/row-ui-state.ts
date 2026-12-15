/**
 * 行内 UI 开关在行被虚拟列表卸载后仍要保留：按稳定 key 存在共享表里，而不是组件本地 ref。
 */
import { computed, reactive, type WritableComputedRef } from "vue";

const LIMIT = 2000;
const flags = reactive(new Map<string, boolean>());

export function rowUiFlag(key: () => string, fallback = false): WritableComputedRef<boolean> {
  return computed({
    get: () => flags.get(key()) ?? fallback,
    set: (value: boolean) => {
      const k = key();
      flags.delete(k);
      if (value !== fallback) flags.set(k, value);
      if (flags.size > LIMIT) {
        const oldest = flags.keys().next().value;
        if (oldest !== undefined) flags.delete(oldest);
      }
    },
  });
}

const detailsState = new Map<string, Map<string, boolean>>();

/** 行内 <details> 的路径：每层是它在上一层 details（或整行）里的直接 details 序号 */
function directDetails(scope: Element, row: Element): HTMLDetailsElement[] {
  return [...scope.querySelectorAll("details")].filter((node) => {
    if (node === scope) return false;
    const owner = node.parentElement?.closest("details") ?? null;
    return scope === row ? owner === null || !row.contains(owner) : owner === scope;
  });
}

export function detailsPath(row: Element, details: HTMLDetailsElement): string {
  const parts: number[] = [];
  let node: HTMLDetailsElement | null = details;
  while (node) {
    const owner: HTMLDetailsElement | null = node.parentElement?.closest("details") ?? null;
    const scope: Element = owner && row.contains(owner) ? owner : row;
    parts.unshift(directDetails(scope, row).indexOf(node));
    node = scope === row ? null : (scope as HTMLDetailsElement);
  }
  return parts.join(".");
}

export function snapshotRowDetails(rowId: string, row: Element): void {
  const states = new Map<string, boolean>();
  row.querySelectorAll("details").forEach((details) => {
    states.set(detailsPath(row, details), details.open);
  });
  detailsState.delete(rowId);
  if (states.size) detailsState.set(rowId, states);
  if (detailsState.size > LIMIT) {
    const oldest = detailsState.keys().next().value;
    if (oldest !== undefined) detailsState.delete(oldest);
  }
}

/** 返回还没套上的条数；嵌套 details 要等父层展开渲染后再套。 */
export function restoreRowDetails(rowId: string, row: Element): number {
  const states = detailsState.get(rowId);
  if (!states) return 0;
  let applied = 0;
  row.querySelectorAll("details").forEach((details) => {
    const open = states.get(detailsPath(row, details));
    if (open === undefined) return;
    applied += 1;
    if (details.open !== open) details.open = open;
  });
  return states.size - applied;
}
