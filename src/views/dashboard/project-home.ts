import type {
  Agent,
  BootstrapData,
  ChatSession,
  Project,
  RunEvent,
  Squad,
  Workspace,
} from "../../domain/types";
import { isQueuedForCapacity, liveCapacity } from "../../components/agent-live-status";
import { formatRelativeTime } from "../../components/ui/relative-time";
import { t } from "../../i18n";
import { projectUnreadInboxItems } from "../../domain/inbox";
import { isWorkflowNodeSession } from "../../domain/workflow";

export type HomeFilter = "all" | "running" | "archived";
export type HomePill = "running" | "ready" | "setup";

export interface HomeWorker {
  key: string;
  name: string;
  kind: "agent" | "squad";
  initial: string;
  image: string;
  title: string;
}

export interface HomeProject {
  id: string;
  name: string;
  note: string;
  workspaces: Workspace[];
  pill: HomePill;
  pillText: string;
  archived: boolean;
  /** 归档时间；未归档为空。已归档列表按它倒序。 */
  archivedAt: string | null;
  /** 用户指定的阶段；工作中、已归档不存在这里。 */
  statusId: string | null;
  filters: Exclude<HomeFilter, "all" | "archived">[];
  meta: string;
  workingMeta: string;
  workerSentence: string;
  workerParts: SentencePart[];
  idleLine: string;
  /** 空闲时列表旁文案：相对时间；进行中为空（由 AgentLiveStatus 播报动作） */
  activityLabel: string;
  /** 最近一次跑完的时间；没有跑过则为空。 */
  idleEndedAt: string | null;
  workers: HomeWorker[];
  /** 这个需求下所有会话；界面据此读实时 run 状态 */
  sessionIds: string[];
  /** 收件箱里属于这个需求的未读条数，和收件箱角标同一套计数 */
  unreadCount: number;
  gitCount: number;
  folderCount: number;
  searchText: string;
}

export interface SentencePart {
  text: string;
  bold?: boolean;
}

function pushJoinedNames(parts: SentencePart[], names: string[]) {
  names.forEach((name, index) => {
    if (index > 0) {
      parts.push({
        text: index === names.length - 1 && names.length > 1
          ? t("projectHome.listJoinerLast")
          : t("projectHome.listJoiner"),
      });
    }
    parts.push({ text: name, bold: true });
  });
}

export function workerSentenceParts(working: string[], queued: string[]): SentencePart[] {
  const parts: SentencePart[] = [];
  if (working.length || queued.length) {
    if (working.length) {
      pushJoinedNames(parts, working);
      parts.push({ text: t("projectHome.working") });
    }
    if (queued.length) {
      if (parts.length) parts.push({ text: t("projectHome.clauseJoiner") });
      pushJoinedNames(parts, queued);
      parts.push({ text: t("projectHome.queued") });
    }
    return parts;
  }
  return parts;
}

export function relativeEndedAt(iso: string, now = Date.now()): string {
  const elapsed = Math.max(0, now - new Date(iso).getTime());
  const hours = Math.floor(elapsed / 3_600_000);
  if (hours < 1) return t("projectHome.justEnded");
  if (hours < 24) return t("projectHome.endedHoursAgo", { n: hours });
  const days = Math.floor(hours / 24);
  if (days === 1) return t("projectHome.endedYesterday");
  return t("projectHome.endedDaysAgo", { n: days });
}

function initialOf(name: string, fallback: string): string {
  return name.trim().slice(0, 1) || fallback;
}

/** 所有需求共用的查找表，一次建好，避免每个需求都扫全部工作区、会话和运行。 */
export interface HomeIndex {
  workspaces: Map<string, Workspace[]>;
  sessions: Map<string, ChatSession[]>;
  sessionById: Map<string, ChatSession>;
  activity: Map<string, "running" | "queued">;
  /** 会话上正在跑 / 排队的智能体（按 run.agentId） */
  activeAgents: Map<string, { status: "running" | "queued"; agentIds: string[] }>;
  agents: Map<string, Agent>;
  squads: Map<string, Squad>;
}

/**
 * 需求列表把会话算到哪些需求上。
 * 任务 @ 需求会关联那些需求，运行中的头像跟着出现。
 * 需求对话里的 @ 不关联，头像只留在这条对话自己的需求上。
 */
export function sessionProjectsForHome(
  session: { id: string; projectId?: string | null; projectIds?: string[] },
  taskSessionIds: ReadonlySet<string>,
): string[] {
  const linked = session.projectIds?.length
    ? session.projectIds
    : session.projectId
      ? [session.projectId]
      : [];
  if (taskSessionIds.has(session.id)) return linked;
  return session.projectId ? [session.projectId] : [];
}

function groupByProject<T extends { projectId?: string | null; projectIds?: string[] }>(items: T[]) {
  const groups = new Map<string, T[]>();
  for (const item of items) {
    const ids = item.projectIds?.length
      ? item.projectIds
      : item.projectId
        ? [item.projectId]
        : [];
    for (const projectId of ids) {
      const list = groups.get(projectId);
      if (list) {
        if (!list.includes(item)) list.push(item);
      } else {
        groups.set(projectId, [item]);
      }
    }
  }
  return groups;
}

export function buildHomeIndex(data: BootstrapData, runStates: Record<string, RunEvent>): HomeIndex {
  const activity = new Map<string, "running" | "queued">();
  const activeAgents = new Map<string, { status: "running" | "queued"; agentIds: string[] }>();
  for (const event of Object.values(runStates)) {
    if (event.status !== "running" && event.status !== "queued") continue;
    const prev = activity.get(event.sessionId);
    if (event.status === "running" || !prev) {
      activity.set(event.sessionId, event.status);
    }
    if (!event.agentId) continue;
    const entry = activeAgents.get(event.sessionId) ?? {
      status: event.status,
      agentIds: [],
    };
    if (event.status === "running") entry.status = "running";
    else if (entry.status !== "running") entry.status = "queued";
    if (!entry.agentIds.includes(event.agentId)) entry.agentIds.push(event.agentId);
    activeAgents.set(event.sessionId, entry);
  }
  const taskSessionIds = new Set(data.tasks.map((task) => task.sessionId));
  return {
    // 会话专属工作区（例如解决冲突用的临时合并 Worktree）不算需求关联的项目
    workspaces: groupByProject(data.workspaces.filter((item) => !item.sessionId)),
    // wf-node: 工作流节点会话只在运行视图里查看，不进需求的会话列表
    sessions: groupByProject(
      data.sessions
        .filter((item) => !isWorkflowNodeSession(item.id))
        .map((session) => ({
          ...session,
          projectIds: sessionProjectsForHome(session, taskSessionIds),
        })),
    ),
    sessionById: new Map(data.sessions.map((item) => [item.id, item])),
    activity,
    activeAgents,
    agents: new Map(data.agents.map((item) => [item.id, item])),
    squads: new Map(data.squads.map((item) => [item.id, item])),
  };
}

function agentWorker(agentId: string, index: HomeIndex, fallbackName = ""): HomeWorker {
  const agent = index.agents.get(agentId);
  const name = agent?.name || fallbackName || t("projectHome.agentFallback");
  return {
    key: `agent:${agentId}`,
    name,
    kind: "agent",
    initial: initialOf(name, "智"),
    image: agent?.avatar ?? "",
    title: t("projectHome.agentTitle", { name }),
  };
}

function targetWorker(session: ChatSession, index: HomeIndex): HomeWorker {
  if (session.targetType === "squad") {
    const squad = index.squads.get(session.targetId);
    if (squad?.leaderAgentId) {
      return agentWorker(squad.leaderAgentId, index, squad.name);
    }
    const name = squad?.name || session.title || t("projectHome.squadFallback");
    return {
      key: `squad:${session.targetId}`,
      name,
      kind: "squad",
      initial: initialOf(name, "队"),
      image: "",
      title: name,
    };
  }
  return agentWorker(session.targetId, index, session.title);
}

function pushUniqueWorker(list: HomeWorker[], seen: Set<string>, worker: HomeWorker) {
  if (seen.has(worker.key)) return;
  seen.add(worker.key);
  list.push(worker);
}

/** 这个需求在收件箱里的未读总数。会话挂在需求上、或条目自己写了需求 id，都算进来。 */
export function projectUnreadCount(
  projectId: string,
  sessionIds: ReadonlySet<string>,
  inbox: BootstrapData["inbox"],
  tasks: BootstrapData["tasks"] = [],
): number {
  return projectUnreadInboxItems(projectId, sessionIds, inbox, tasks)
    .reduce((sum, item) => sum + item.unreadCount, 0);
}

function workingMetaOf(working: string[]): string {
  return working.length
    ? t("projectHome.workingMeta", { names: working.join(t("projectHome.listJoiner")) })
    : "";
}

export function buildHomeProject(
  project: Project,
  data: BootstrapData,
  runStates: Record<string, RunEvent>,
  now = Date.now(),
  index = buildHomeIndex(data, runStates),
): HomeProject {
  const workspaces = index.workspaces.get(project.id) ?? [];
  const sessions = [...(index.sessions.get(project.id) ?? [])]
    .sort((a, b) => Date.parse(b.updatedAt) - Date.parse(a.updatedAt));
  const working: HomeWorker[] = [];
  const queued: HomeWorker[] = [];
  const activeSeen = new Set<string>();
  const queuedSeen = new Set<string>();
  const history: HomeWorker[] = [];
  const historySeen = new Set<string>();

  const projectSessionIds = new Set(sessions.map((item) => item.id));
  const capacity = liveCapacity(data);

  for (const session of sessions) {
    const active = index.activeAgents.get(session.id);
    if (active) {
      for (const agentId of active.agentIds) {
        const runs = Object.values(runStates).filter((event) =>
          event.sessionId === session.id
          && event.agentId === agentId
          && (event.status === "running" || event.status === "queued")
          && !event.runId.startsWith("pending:"),
        );
        const waiting = runs.length > 0 && runs.every((event) =>
          event.status === "queued" && isQueuedForCapacity(event, runStates, capacity),
        );
        const worker = agentWorker(agentId, index);
        if (waiting) pushUniqueWorker(queued, queuedSeen, worker);
        else pushUniqueWorker(working, activeSeen, worker);
      }
    } else {
      const activity = index.activity.get(session.id);
      if (activity) {
        pushUniqueWorker(working, activeSeen, targetWorker(session, index));
      }
    }
  }
  for (let indexOfQueued = queued.length - 1; indexOfQueued >= 0; indexOfQueued -= 1) {
    const worker = queued[indexOfQueued];
    if (worker && activeSeen.has(worker.key)) queued.splice(indexOfQueued, 1);
  }

  // 历史只收真正跑过 / 回复过的智能体：落库的 lastRun、内存里已结束的 run、任务执行者。
  // 不把「新对话选了谁」的 session.target 算进去。按 lastRunAt 近→远，最近处理的人排前面。
  const finishedRuns = sessions
    .filter((session): session is typeof session & { lastRunAgentId: string; lastRunAt: string } =>
      Boolean(session.lastRunAgentId && session.lastRunAt))
    .sort((a, b) => Date.parse(b.lastRunAt) - Date.parse(a.lastRunAt));
  for (const session of finishedRuns) {
    pushUniqueWorker(history, historySeen, agentWorker(session.lastRunAgentId, index));
  }
  for (const event of Object.values(runStates)) {
    if (!projectSessionIds.has(event.sessionId) || !event.agentId) continue;
    if (event.status === "running" || event.status === "queued") continue;
    pushUniqueWorker(history, historySeen, agentWorker(event.agentId, index));
  }

  for (const task of data.tasks) {
    const session = index.sessionById.get(task.sessionId);
    if (!session) continue;
    const projectIds = session.projectIds?.length
      ? session.projectIds
      : session.projectId
        ? [session.projectId]
        : [];
    if (!projectIds.includes(project.id)) continue;
    if (task.agentId) pushUniqueWorker(history, historySeen, agentWorker(task.agentId, index));
  }

  const filters: HomeProject["filters"] = [];
  if (working.length > 0 || queued.length > 0) filters.push("running");

  const pill: HomePill = workspaces.length === 0
    ? "setup"
    : working.length > 0 || queued.length > 0
      ? "running"
      : "ready";

  const workerNames = {
    working: working.map((item) => item.name),
    queued: queued.map((item) => item.name),
  };
  const workerParts = workerSentenceParts(workerNames.working, workerNames.queued);
  const workerSentence = workerParts.map((part) => part.text).join("");
  // 空闲时间取最近一次真实跑完的 run，避免新建空对话把「x 小时前」顶掉
  const idleEndedAt = finishedRuns[0]?.lastRunAt;
  const idleName = finishedRuns[0]
    ? agentWorker(finishedRuns[0].lastRunAgentId, index).name
    : history[0]?.name;
  const idleLine = idleEndedAt && idleName
    ? t("projectHome.idleLine", {
      name: idleName,
      ended: relativeEndedAt(idleEndedAt, now),
    })
    : t("projectHome.idlePrefix");
  const activityLabel = working.length || queued.length
    ? ""
    : idleEndedAt
      ? formatRelativeTime(idleEndedAt, now)
      : "";

  const gitCount = workspaces.filter((item) => item.kind === "git").length;
  const folderCount = workspaces.length - gitCount;
  // 有进行中 / 排队则只展示这些人；否则展示在该需求上工作过的智能体
  const workers = working.length || queued.length ? [...working, ...queued] : history;
  const searchText = [project.name, project.note].join(" ").toLowerCase();

  return {
    id: project.id,
    name: project.name,
    note: project.note,
    workspaces,
    pill,
    pillText: pill === "running" ? t("projectHome.pillRunning") : "",
    archived: Boolean(project.archivedAt),
    archivedAt: project.archivedAt || null,
    statusId: null,
    filters,
    meta: t("projectHome.metaProjects", {
      n: workspaces.length,
      working: workingMetaOf(working.map((item) => item.name)),
    }),
    workingMeta: workingMetaOf(working.map((item) => item.name)),
    workerSentence,
    workerParts,
    idleLine,
    activityLabel,
    idleEndedAt: idleEndedAt ?? null,
    workers,
    sessionIds: sessions.map((item) => item.id),
    unreadCount: projectUnreadCount(project.id, projectSessionIds, data.inbox, data.tasks),
    gitCount,
    folderCount,
    searchText,
  };
}

function archiveTime(value: string | null | undefined): number {
  const time = Date.parse(value ?? "");
  return Number.isFinite(time) ? time : 0;
}

/** 「已归档」按归档时间倒序；其他筛选保持后端的最近打开顺序。 */
export function orderHomeProjects<T extends { archivedAt?: string | null }>(
  rows: T[],
  filter: string,
): T[] {
  if (filter !== "archived") return rows;
  return [...rows].sort((a, b) => archiveTime(b.archivedAt) - archiveTime(a.archivedAt));
}

export function matchesHomeFilter(project: HomeProject, filter: string, query: string): boolean {
  // 已归档的需求只在「已归档」里出现。自定义阶段按用户指定的状态筛。
  if (filter === "archived") {
    if (!project.archived) return false;
  } else if (project.archived) {
    return false;
  } else if (filter === "running") {
    if (!project.filters.includes("running")) return false;
  } else if (filter !== "all" && project.statusId !== filter) {
    return false;
  }
  const needle = query.trim().toLowerCase();
  return !needle || project.searchText.includes(needle);
}

export function workspaceKindLabel(gitCount: number, folderCount: number): string {
  const parts = [t("projectHome.linkedProjects")];
  if (gitCount) parts.push(t("projectHome.gitCount", { n: gitCount }));
  if (folderCount) parts.push(t("projectHome.folderCount", { n: folderCount }));
  return parts.join(t("projectHome.metaJoiner"));
}

const SWITCH_RECENT_MS = 60 * 60 * 1000;

/** 刚结束的执行者：一小时内给头像和「xx 之前」，更早则不展示。 */
export function recentIdleStatus(
  endedAt: string | null | undefined,
  worker: { key: string; name: string; image: string } | null | undefined,
  now = Date.now(),
) {
  const ended = Date.parse(endedAt ?? "");
  if (!worker?.name || !Number.isFinite(ended) || now - ended >= SWITCH_RECENT_MS) {
    return { workers: [], idleLabel: "" };
  }
  return {
    workers: [{ key: worker.key, name: worker.name, image: worker.image }],
    idleLabel: formatRelativeTime(endedAt ?? "", now),
  };
}

/** 对话模式列表和面包屑切换下拉：进行中始终显示；刚完成的保留一小时内的头像和时间。 */
export function projectSwitchWorkers(row: HomeProject, now = Date.now()) {
  if (row.filters.includes("running")) {
    return { workers: homeWorkerItems(row), idleLabel: "" };
  }
  const ended = Date.parse(row.idleEndedAt ?? "");
  if (!Number.isFinite(ended) || now - ended >= SWITCH_RECENT_MS) {
    return { workers: [], idleLabel: "" };
  }
  return {
    workers: homeWorkerItems(row).slice(0, 1),
    idleLabel: row.activityLabel,
  };
}

/** 需求列表 / 编码表：传给 AgentLiveStatus 的 fallback 头像 */
export function homeWorkerItems(row: HomeProject) {
  return row.workers.map((worker) => ({
    key: worker.key,
    name: worker.name,
    image: worker.image,
    title: worker.title,
  }));
}
