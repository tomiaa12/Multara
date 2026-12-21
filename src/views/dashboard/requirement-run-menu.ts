import { ref } from "vue";
import { readStorage, writeStorage } from "../../utils/safe-storage";

export const RUN_MENU_TAB_PAGE = 6;

const ORDER_KEY = "multara.requirements.runMenuOrder";
const COLLAPSED_KEY = "multara.requirements.runMenuCollapsed";

function readJsonArray(key: string): string[] {
  try {
    const parsed = JSON.parse(readStorage(key) ?? "[]") as unknown;
    return Array.isArray(parsed) ? parsed.filter((id): id is string => typeof id === "string" && id.length > 0) : [];
  } catch {
    return [];
  }
}

export const runMenuOrder = ref(readJsonArray(ORDER_KEY));

export function readRunMenuOrder() {
  return runMenuOrder.value;
}

export function writeRunMenuOrder(ids: string[]) {
  runMenuOrder.value = ids;
  writeStorage(ORDER_KEY, JSON.stringify(ids));
}

export function readCollapsedProjectIds() {
  return new Set(readJsonArray(COLLAPSED_KEY));
}

export function writeCollapsedProjectIds(ids: Iterable<string>) {
  writeStorage(COLLAPSED_KEY, JSON.stringify([...ids]));
}

/** 有自定义顺序时：新出现的项保持原相对顺序排在前面，其余按已存顺序。 */
export function applyStoredOrder<T extends { id: string }>(rows: T[], stored: string[]): T[] {
  if (!stored.length) return rows;
  const byId = new Map(rows.map((row) => [row.id, row]));
  const used = new Set<string>();
  const ordered: T[] = [];
  for (const id of stored) {
    const row = byId.get(id);
    if (!row || used.has(id)) continue;
    ordered.push(row);
    used.add(id);
  }
  return [...rows.filter((row) => !used.has(row.id)), ...ordered];
}

export function reorderIds(ids: string[], fromId: string, toId: string, after: boolean): string[] {
  if (fromId === toId) return ids;
  const from = ids.indexOf(fromId);
  const to = ids.indexOf(toId);
  if (from < 0 || to < 0) return ids;
  const next = ids.filter((id) => id !== fromId);
  const target = next.indexOf(toId);
  next.splice(after ? target + 1 : target, 0, fromId);
  return next;
}

/** 只改当前可见项的相对顺序，隐藏项留在原位。 */
export function mergeVisibleOrder(fullOrder: string[], visibleIds: string[], nextVisible: string[]): string[] {
  const visible = new Set(visibleIds);
  let index = 0;
  const merged = fullOrder.map((id) => (visible.has(id) ? nextVisible[index++] ?? id : id));
  for (const id of nextVisible) {
    if (!merged.includes(id)) merged.push(id);
  }
  return merged;
}

export function shownTabCount(
  total: number,
  requested: number,
  activeIndex: number,
  page = RUN_MENU_TAB_PAGE,
) {
  if (total <= 0) return 0;
  let shown = Math.min(total, Math.max(page, requested));
  if (activeIndex >= shown) shown = Math.min(total, activeIndex + 1);
  return shown;
}

export function nextShownTabCount(current: number, total: number, page = RUN_MENU_TAB_PAGE) {
  return Math.min(total, Math.max(page, current) + page);
}
