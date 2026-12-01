import { ref, type Ref } from "vue";

export const REQUIREMENT_STATUS_KEY = "multara.requirement-statuses";

export const PRESET_STATUS_IDS = ["developing", "testing", "acceptance", "canary", "released"] as const;

export type PresetStatusId = (typeof PRESET_STATUS_IDS)[number];
export type RequirementStatusKind = "all" | "running" | "archived" | "preset" | "custom";

export interface RequirementStatus {
  id: string;
  kind: RequirementStatusKind;
  /** 预设被改名、或用户自建时才有值。内置三项始终为空，界面用固定文案。 */
  name: string;
}

export interface RequirementStatusState {
  items: RequirementStatus[];
  assignments: Record<string, string>;
}

const PRESET_IDS = new Set<string>(PRESET_STATUS_IDS);

export function statusIsLocked(item: RequirementStatus): boolean {
  return item.kind === "all" || item.kind === "running" || item.kind === "archived";
}

export function defaultRequirementStatuses(): RequirementStatusState {
  return {
    items: [
      { id: "all", kind: "all", name: "" },
      { id: "running", kind: "running", name: "" },
      { id: "developing", kind: "preset", name: "" },
      { id: "testing", kind: "preset", name: "" },
      { id: "acceptance", kind: "preset", name: "" },
      { id: "canary", kind: "preset", name: "" },
      { id: "released", kind: "preset", name: "" },
      { id: "archived", kind: "archived", name: "" },
    ],
    assignments: {},
  };
}

function builtin(id: "all" | "running" | "archived"): RequirementStatus {
  return { id, kind: id, name: "" };
}

function normalizeItem(value: unknown): RequirementStatus | null {
  if (!value || typeof value !== "object") return null;
  const item = value as Partial<RequirementStatus>;
  if (!item.id || typeof item.id !== "string") return null;
  const name = typeof item.name === "string" ? item.name.trim() : "";
  if (item.kind === "all" && item.id === "all") return builtin("all");
  if (item.kind === "running" && item.id === "running") return builtin("running");
  if (item.kind === "archived" && item.id === "archived") return builtin("archived");
  if (item.kind === "preset" && PRESET_IDS.has(item.id)) return { id: item.id, kind: "preset", name };
  if (item.kind === "custom" && name) return { id: item.id, kind: "custom", name };
  return null;
}

function repairItems(items: RequirementStatus[]): RequirementStatus[] {
  const seen = new Set<string>();
  const unique = items.filter((item) => {
    if (seen.has(item.id)) return false;
    seen.add(item.id);
    return true;
  });
  const rest = unique.filter((item) => item.kind !== "all");
  if (!rest.some((item) => item.kind === "running")) rest.unshift(builtin("running"));
  if (!rest.some((item) => item.kind === "archived")) rest.push(builtin("archived"));
  return [builtin("all"), ...rest];
}

export function parseRequirementStatuses(raw: string | null): RequirementStatusState {
  if (!raw) return defaultRequirementStatuses();
  try {
    const parsed = JSON.parse(raw) as Partial<RequirementStatusState>;
    const items = repairItems(
      Array.isArray(parsed.items) ? parsed.items.flatMap((item) => {
        const next = normalizeItem(item);
        return next ? [next] : [];
      }) : [],
    );
    const assignable = new Set(items.filter((item) => !statusIsLocked(item)).map((item) => item.id));
    const assignments = parsed.assignments && typeof parsed.assignments === "object"
      ? Object.fromEntries(
          Object.entries(parsed.assignments).flatMap(([projectId, statusId]) => {
            if (!projectId || typeof statusId !== "string" || !assignable.has(statusId)) return [];
            return [[projectId, statusId]];
          }),
        )
      : {};
    return { items, assignments };
  } catch {
    return defaultRequirementStatuses();
  }
}

export function loadRequirementStatuses(storage: Pick<Storage, "getItem"> | null): RequirementStatusState {
  return parseRequirementStatuses(storage?.getItem(REQUIREMENT_STATUS_KEY) ?? null);
}

export function saveRequirementStatuses(storage: Pick<Storage, "setItem">, state: RequirementStatusState) {
  try {
    storage.setItem(REQUIREMENT_STATUS_KEY, JSON.stringify(state));
  } catch {
    // 配额满或存储被禁用时保留内存中的状态
  }
}

let sharedState: Ref<RequirementStatusState> | null = null;

export function sharedRequirementStatuses(): Ref<RequirementStatusState> {
  sharedState ??= ref(loadRequirementStatuses(safeLocalStorage()));
  return sharedState;
}

function safeLocalStorage(): Storage | null {
  try {
    return localStorage;
  } catch {
    return null;
  }
}

export function reorderRequirementStatuses(state: RequirementStatusState, orderedIds: string[]): RequirementStatusState {
  const byId = new Map(state.items.map((item) => [item.id, item]));
  const rest = orderedIds.flatMap((id) => {
    const item = byId.get(id);
    if (!item || item.kind === "all") return [];
    byId.delete(id);
    return [item];
  });
  for (const item of state.items) {
    if (item.kind !== "all" && byId.has(item.id)) rest.push(item);
  }
  return { ...state, items: [builtin("all"), ...rest] };
}

export function renameRequirementStatus(state: RequirementStatusState, id: string, name: string): RequirementStatusState {
  const trimmed = name.trim();
  const item = state.items.find((entry) => entry.id === id);
  if (!trimmed || !item || statusIsLocked(item)) return state;
  if (state.items.some((entry) => entry.id !== id && entry.name === trimmed)) return state;
  return {
    ...state,
    items: state.items.map((entry) => (entry.id === id ? { ...entry, name: trimmed } : entry)),
  };
}

export function removeRequirementStatus(state: RequirementStatusState, id: string): RequirementStatusState {
  const item = state.items.find((entry) => entry.id === id);
  if (!item || statusIsLocked(item)) return state;
  const assignments = Object.fromEntries(
    Object.entries(state.assignments).filter(([, statusId]) => statusId !== id),
  );
  return {
    items: state.items.filter((entry) => entry.id !== id),
    assignments,
  };
}

export function addRequirementStatus(state: RequirementStatusState, name: string, id: string): RequirementStatusState {
  const trimmed = name.trim();
  if (!trimmed || state.items.some((item) => item.name === trimmed || item.id === id)) return state;
  return {
    ...state,
    items: [...state.items, { id, kind: "custom", name: trimmed }],
  };
}

export function assignRequirementStatus(
  state: RequirementStatusState,
  projectId: string,
  statusId: string | null,
): RequirementStatusState {
  const assignments = { ...state.assignments };
  const item = statusId ? state.items.find((entry) => entry.id === statusId) : undefined;
  if (!projectId || !item || statusIsLocked(item)) delete assignments[projectId];
  else assignments[projectId] = item.id;
  return { ...state, assignments };
}
