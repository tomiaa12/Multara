import type { MergeIntoResult, MergePreview } from "../../domain/types";
import { parseGitHookFailure } from "../workbench/git-hook-error";
import { t } from "../../i18n";

export const MERGE_FILTER_ALL = "all";
export const MERGE_FILTER_RECENT = "recent";
export const MERGE_FILTER_SELECTED = "selected";

export const MERGE_PLAN_FAST_FORWARD = "fast_forward";
export const MERGE_PLAN_MERGE = "merge";
export const MERGE_PLAN_CONFLICT = "conflict";
export const MERGE_PLAN_UP_TO_DATE = "up_to_date";
export const MERGE_PLAN_MISSING = "missing";

/** 常用列表全局共用（跨项目），多留一些，别让别的项目的分支名把当前项目的挤掉。 */
export const MERGE_RECENT_LIMIT = 20;
export const MERGE_RECENT_KEY = "multara.merge.recent";

export interface MergeBranchRow {
  name: string;
  remote: boolean;
  /** 远程分支在本地还有同名分支。 */
  localCopy: boolean;
}

export interface MergeBranchGroup {
  label: string;
  rows: MergeBranchRow[];
}

type TargetPreview = NonNullable<MergePreview["target"]>;

export function mergePlanBadge(plan: string) {
  if (plan === MERGE_PLAN_FAST_FORWARD) return t("scm.merge.plan.fastForward");
  if (plan === MERGE_PLAN_MERGE) return t("scm.merge.plan.mergeCommit");
  if (plan === MERGE_PLAN_CONFLICT) return t("scm.merge.plan.conflict");
  if (plan === MERGE_PLAN_UP_TO_DATE) return t("scm.merge.plan.upToDate");
  if (plan === MERGE_PLAN_MISSING) return t("scm.merge.plan.missing");
  return "";
}

/** 这个需求上还没结束的冲突合并；同时有多条时用最新的一条。 */
export function activeMergeForProject<T extends { projectId: string; createdAt: string }>(
  sessions: readonly T[] | null | undefined,
  projectId: string,
): T | null {
  if (!projectId || !sessions?.length) return null;
  let found: T | null = null;
  for (const item of sessions) {
    if (item.projectId !== projectId) continue;
    if (!found || item.createdAt > found.createdAt) found = item;
  }
  return found;
}

/**
 * Git 列表跟需求上的冲突合并走，不跟当前聊天 tab。
 * 正在合并的来源换成临时 Worktree，其余仓库保持原样；多条冲突就并列多项。
 */
export function gitWorkspacesForProject<T extends { id: string; projectId: string; sessionId?: string | null }>(
  workspaces: readonly T[],
  merges: ReadonlyArray<{ projectId: string; workspaceId: string; sourceWorkspaceId: string }> | null | undefined,
  projectId: string,
): T[] {
  const project = workspaces.filter((item) => item.projectId === projectId);
  const active = (merges ?? []).filter((item) => item.projectId === projectId);
  if (!active.length) return project.filter((item) => !item.sessionId);
  const byId = new Map(project.map((item) => [item.id, item]));
  const bySource = new Map(active.map((item) => [item.sourceWorkspaceId, item.workspaceId]));
  const seen = new Set<string>();
  const result: T[] = [];
  for (const workspace of project) {
    if (workspace.sessionId) continue;
    const replacement = bySource.get(workspace.id);
    const next = replacement ? byId.get(replacement) : workspace;
    if (!next || seen.has(next.id)) continue;
    seen.add(next.id);
    result.push(next);
  }
  for (const merge of active) {
    if (seen.has(merge.workspaceId)) continue;
    const workspace = byId.get(merge.workspaceId);
    if (!workspace) continue;
    seen.add(workspace.id);
    result.push(workspace);
  }
  return result;
}

/**
 * 右侧栏 Git 和工作台用同一份列表。
 * 当前这些需求里没有冲突合并时，仍用右侧栏自己的工作区；一旦有冲突，换成临时 Worktree。
 */
export function railGitWorkspaces<T extends { id: string; projectId: string; sessionId?: string | null }>(
  shown: readonly T[],
  all: readonly T[],
  merges: ReadonlyArray<{ projectId: string; workspaceId: string; sourceWorkspaceId: string }> | null | undefined,
): T[] {
  const projectIds = [...new Set(shown.map((item) => item.projectId).filter(Boolean))];
  const active = (merges ?? []).some((item) => projectIds.includes(item.projectId));
  if (!projectIds.length || !active) return [...shown];
  const seen = new Set<string>();
  const result: T[] = [];
  for (const projectId of projectIds) {
    for (const item of gitWorkspacesForProject(all, merges, projectId)) {
      if (seen.has(item.id)) continue;
      seen.add(item.id);
      result.push(item);
    }
  }
  return result;
}

/** 来源工作区已经有未结束的冲突合并时，不能再开一次。 */
export function sourceHasActiveMerge(
  sessions: ReadonlyArray<{ sourceWorkspaceId: string }> | null | undefined,
  workspaceId: string,
): boolean {
  return sessions?.some((item) => item.sourceWorkspaceId === workspaceId) ?? false;
}

/** 右侧队列在合并过程中的状态标签。 */
export function mergeRunBadge(status: string) {
  if (status === "queued") return t("scm.merge.status.waiting");
  if (status === "running") return t("scm.merge.status.running");
  if (status === "merged") return t("scm.merge.status.done");
  if (status === "up_to_date") return t("scm.merge.plan.upToDate");
  if (status === "conflict") return t("scm.merge.status.conflict");
  if (status === "error") return t("scm.merge.status.failed");
  if (status === "pending") return t("scm.merge.status.pending");
  if (status === "stopped") return t("scm.merge.status.stopped");
  return "";
}

export function mergeQueueSummary(preview: TargetPreview | null, loading: boolean, error: string) {
  if (error) return error;
  if (loading || !preview) return t("scm.merge.queue.loading");
  if (preview.plan === MERGE_PLAN_FAST_FORWARD) {
    return t("scm.merge.queue.ffSummary", { commits: preview.commits, files: preview.files });
  }
  if (preview.plan === MERGE_PLAN_MERGE) {
    return t("scm.merge.queue.mergeSummary", { ahead: preview.targetAhead });
  }
  if (preview.plan === MERGE_PLAN_CONFLICT) {
    const names = preview.conflictFiles.join(t("common.listSep"));
    if (!names) return t("scm.merge.queue.conflicts", { count: preview.conflictFiles.length });
    return t("scm.merge.queue.conflictsNamed", { count: preview.conflictFiles.length, names });
  }
  if (preview.plan === MERGE_PLAN_UP_TO_DATE) return t("scm.merge.queue.upToDate");
  if (preview.plan === MERGE_PLAN_MISSING) return t("scm.merge.queue.missing");
  return t("scm.merge.queue.loading");
}

export function canMergePlan(plan: string) {
  return plan === MERGE_PLAN_FAST_FORWARD || plan === MERGE_PLAN_MERGE || plan === MERGE_PLAN_CONFLICT;
}

/** 无冲突的先做，冲突留到队列最后。 */
export function mergeRunOrder<T extends { plan: string }>(items: T[]): T[] {
  const ready = items.filter((item) =>
    item.plan === MERGE_PLAN_FAST_FORWARD || item.plan === MERGE_PLAN_MERGE || item.plan === MERGE_PLAN_UP_TO_DATE,
  );
  const conflicts = items.filter((item) => item.plan === MERGE_PLAN_CONFLICT);
  return [...ready, ...conflicts];
}

export function rememberMergeTargets(previous: string[], picked: string[]) {
  const next = [...picked, ...previous.filter((name) => !picked.includes(name))];
  return next.slice(0, MERGE_RECENT_LIMIT);
}

/** `origin2/feature/x` → remote `origin2`；本地分支没有远程。 */
export function mergeRemoteOf(name: string, remote: boolean) {
  if (!remote) return "";
  const slash = name.indexOf("/");
  return slash > 0 ? name.slice(0, slash) : "";
}

/** 搜索时拿来比的名字：去掉远程前缀，`origin/uat` 和 `uat` 视为同一个名字。 */
function shortName(name: string, remote: boolean) {
  const owner = mergeRemoteOf(name, remote);
  return owner ? name.slice(owner.length + 1) : name;
}

/** 越小越靠前：整名相同 < 前缀 < 按 / - _ 分段命中 < 子串。 */
function matchScore(name: string, remote: boolean, needle: string) {
  const short = shortName(name, remote).toLowerCase();
  if (short === needle) return 0;
  if (short.startsWith(needle)) return 1;
  if (short.split(/[/_.-]/).some((part) => part.startsWith(needle))) return 2;
  if (short.includes(needle)) return 3;
  return name.toLowerCase().includes(needle) ? 4 : -1;
}

export function mergeBranchGroups(input: {
  locals: string[];
  remotes: string[];
  recent: string[];
  filter: string;
  query: string;
  selected: string[];
}): MergeBranchGroup[] {
  const remoteSet = new Set(input.remotes);
  const localSet = new Set(input.locals);
  const known = new Set([...input.locals, ...input.remotes]);
  const needle = input.query.trim().toLowerCase();
  const match = (name: string) => !needle || name.toLowerCase().includes(needle);
  const row = (name: string): MergeBranchRow => {
    const remote = remoteSet.has(name);
    return {
      name,
      remote,
      localCopy: remote && localSet.has(shortName(name, true)),
    };
  };
  const visible = (name: string) => known.has(name) && match(name);

  if (input.filter === MERGE_FILTER_SELECTED) {
    const rows = input.selected.filter(visible).map(row);
    return rows.length ? [{ label: "", rows }] : [];
  }
  if (input.filter === MERGE_FILTER_RECENT) {
    const rows = input.recent.filter(visible).map(row);
    return rows.length ? [{ label: t("scm.merge.group.recent"), rows }] : [];
  }
  if (needle) {
    // 搜索：本地和远程混排，按命中程度排；同分时常用的、本地的、名字短的靠前。
    const recentRank = new Map(input.recent.map((name, index) => [name, index]));
    const scored = [...input.locals, ...input.remotes]
      .map((name) => ({ name, remote: remoteSet.has(name), score: matchScore(name, remoteSet.has(name), needle) }))
      .filter((item) => item.score >= 0)
      .sort((a, b) =>
        a.score - b.score
        || (recentRank.get(a.name) ?? 1e9) - (recentRank.get(b.name) ?? 1e9)
        || Number(a.remote) - Number(b.remote)
        || a.name.length - b.name.length
        || a.name.localeCompare(b.name));
    return scored.length
      ? [{ label: t("scm.merge.group.results"), rows: scored.map((item) => row(item.name)) }]
      : [];
  }
  const recentNames = input.recent.filter(visible);
  const recentSet = new Set(recentNames);
  const groups: MergeBranchGroup[] = [];
  if (recentNames.length) groups.push({ label: t("scm.merge.group.recent"), rows: recentNames.map(row) });
  const locals = input.locals.filter((name) => !recentSet.has(name));
  if (locals.length) groups.push({ label: t("scm.localBranches"), rows: locals.map(row) });
  // 多个远程（origin / origin2…）各自一组，只有一个远程时沿用「远程分支」。
  const byRemote = new Map<string, string[]>();
  for (const name of input.remotes) {
    if (recentSet.has(name)) continue;
    const owner = mergeRemoteOf(name, true);
    byRemote.set(owner, [...(byRemote.get(owner) ?? []), name]);
  }
  for (const [owner, names] of byRemote) {
    const label = byRemote.size > 1 ? `${t("scm.remoteBranches")} · ${owner}` : t("scm.remoteBranches");
    groups.push({ label, rows: names.map(row) });
  }
  return groups;
}

export interface MergeResultLine {
  text: string;
  warn: boolean;
}

export function mergeResultLines(input: {
  status: string;
  result?: MergeIntoResult | null;
  error?: string;
  pushRequested: boolean;
}): MergeResultLine[] {
  if (input.status === "error") {
    // 钩子失败用卡片呈现，不把诊断前缀和 Node 堆栈铺进这一行。
    if (parseGitHookFailure(input.error)) return [];
    return [{ text: input.error || t("scm.merge.result.failed"), warn: true }];
  }
  if (input.status === "pending") return [{ text: t("scm.merge.result.pending"), warn: false }];
  if (input.status === "queued") return [{ text: t("scm.merge.queue.waiting"), warn: false }];
  if (input.status === "running") return [{ text: t("scm.merge.running"), warn: false }];
  if (input.status === "stopped") return [{ text: t("scm.merge.result.stopped"), warn: false }];
  if (input.status === "conflict") {
    const lines: MergeResultLine[] = [{ text: t("scm.merge.conflictStarted"), warn: false }];
    for (const note of input.result?.notes ?? []) lines.push({ text: note, warn: true });
    return lines;
  }
  const result = input.result;
  if (!result || result.status === "up_to_date") {
    return [{ text: t("scm.merge.result.upToDate"), warn: false }];
  }
  const how = result.fastForward ? t("scm.merge.result.fastForward") : t("scm.merge.result.mergeCommit");
  const commit = result.commit ? ` ${result.commit}` : "";
  const facts = [`${how}${commit}`];
  if (result.localUpdated) facts.push(t("scm.merge.result.localUpdated"));
  if (input.pushRequested) {
    facts.push(result.pushed ? t("scm.merge.result.pushedTo", { target: result.targetDisplay }) : t("scm.merge.result.notPushed"));
  }
  const lines: MergeResultLine[] = [{ text: facts.join(" · "), warn: false }];
  for (const note of result.notes) lines.push({ text: note, warn: true });
  return lines;
}
