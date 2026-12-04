import type { RemotePerm } from "./remote";
import type { InboxItem } from "./types";
import { isWorkflowNodeSession, isWorkflowRunSession } from "./workflow";

const CHANNEL_SOURCES = new Set(["feishu", "lark", "slack", "dingtalk", "wecom", "telegram", "weixin", "qq"]);

/**
 * 远程上把未读清掉是一次修改。查看权限不够：需求要「修改需求」，任务要「管理任务」，
 * 气泡会话要能跑智能体。工作流和频道在远程没有对应的修改权限，只能看。
 */
export function inboxClearPerm(item: {
  sessionId: string;
  taskId?: string | null;
  projectId?: string | null;
  channelType?: string | null;
}): RemotePerm | null {
  if (isWorkflowRunSession(item.sessionId)) return null;
  if (CHANNEL_SOURCES.has(item.channelType ?? "")) return null;
  if (item.taskId) return "taskManage";
  if (item.projectId) return "projectWrite";
  return "agentRun";
}

export function canClearInboxUnread(
  isRemote: boolean,
  perms: readonly string[],
  item: {
    sessionId: string;
    taskId?: string | null;
    projectId?: string | null;
    channelType?: string | null;
  },
): boolean {
  if (!isRemote) return true;
  const perm = inboxClearPerm(item);
  return perm != null && perms.includes(perm);
}
import { COUNT_BADGE_LIMIT, formatCountBadge } from "../ui/count-badge";

export type InboxNoticeInput = {
  status: string;
  previousStatus?: string;
  sessionId: string;
  projectId: string | null;
  taskId: string | null;
  currentPath: string;
  /** 任一聊天面（气泡 / 工作台 / 收件箱 / 任务详情）正在展示该会话。 */
  viewingSession?: boolean;
  /** 收件箱里当前打开的会话；正在看则不再当未读通知。 */
  activeInboxSessionId?: string | null;
  /** 右下角气泡是否打开，且当前会话就是这条。 */
  chatOpen?: boolean;
  activeSessionId?: string | null;
};

/**
 * 运行从「运行中」进入结束态时，是否当作未读（并弹系统通知）。
 * 收件箱仍会写入这条会话；只有当时不在对应界面（任务详情 / 需求工作台 / 气泡该会话 / 收件箱该会话）才标未读。
 * 自动化会话由后端直接写入收件箱，这里跳过。
 */
export function shouldNotifyInbox(input: InboxNoticeInput): boolean {
  const finished = input.status === "completed"
    || input.status === "failed"
    || input.status === "stopped"
    || input.status === "needs_input"
    || input.status === "needs_permission";
  if (!finished || input.previousStatus !== "running") return false;
  if (input.sessionId.startsWith("automation-run:")) return false;
  // 任一聊天面正在看：不标未读（覆盖执行模式 /projects、气泡里看需求会话等路径对不上的情况）
  if (input.viewingSession) return false;
  if (
    input.currentPath === "/inbox"
    && input.activeInboxSessionId
    && input.activeInboxSessionId === input.sessionId
  ) {
    return false;
  }
  // 气泡打开且正是这条：即使带了 projectId / taskId 也不标未读
  if (input.chatOpen && input.activeSessionId === input.sessionId) return false;
  if (input.taskId) return input.currentPath !== `/tasks/${input.taskId}`;
  if (input.projectId) return input.currentPath !== `/projects/${input.projectId}`;
  return true;
}

export function currentAppPath(): string {
  const hash = window.location.hash.replace(/^#/, "");
  const path = (hash.split("?")[0] || "/").trim();
  return path.startsWith("/") ? path : `/${path}`;
}

/** 侧栏和列表上的未读数，超过后显示 99+。 */
export const UNREAD_BADGE_LIMIT = COUNT_BADGE_LIMIT;

export function unreadBadgeLabel(count: number): string {
  return formatCountBadge(count);
}

export function unreadTotal(items: Array<{ unreadCount?: number }>): number {
  return items.reduce((sum, item) => sum + (item.unreadCount ?? 0), 0);
}

/** 列表和角标上，派回主对话的任务会话不算未读。 */
export function withoutDelegatedUnread<T extends InboxItem>(
  items: readonly T[],
  tasks: readonly { id: string; sessionId: string; parentTaskId?: string | null; originSessionId?: string | null }[],
): T[] {
  const quietSessions = new Set(
    tasks.filter(repliesIntoParentConversation).map((task) => task.sessionId),
  );
  const quietTasks = new Set(
    tasks.filter(repliesIntoParentConversation).map((task) => task.id),
  );
  if (!quietSessions.size && !quietTasks.size) return [...items];
  return items.map((item) => {
    const quiet = quietSessions.has(item.sessionId) || quietTasks.has(item.taskId ?? "");
    if (!quiet || (item.read && item.unreadCount === 0)) return item;
    return { ...item, read: true, unreadCount: 0 };
  });
}

/** 子任务，或从主对话派出去、结果会说回主对话的任务。未读记在主对话上，不单独再计。 */
export function repliesIntoParentConversation(task: {
  sessionId: string;
  parentTaskId?: string | null;
  originSessionId?: string | null;
}): boolean {
  if (task.parentTaskId) return true;
  const origin = task.originSessionId?.trim();
  return Boolean(origin && origin !== task.sessionId);
}

/** 挂在这个需求上的未读收件箱条目：会话属于该需求，或条目自己写了需求 id。 */
export function projectUnreadInboxItems(
  projectId: string,
  sessionIds: ReadonlySet<string>,
  inbox: readonly InboxItem[],
  tasks: readonly { id: string; sessionId: string; parentTaskId?: string | null; originSessionId?: string | null }[] = [],
): InboxItem[] {
  const quietSessions = new Set(
    tasks.filter(repliesIntoParentConversation).map((task) => task.sessionId),
  );
  const quietTasks = new Set(
    tasks.filter(repliesIntoParentConversation).map((task) => task.id),
  );
  return inbox.filter((item) =>
    !item.archivedAt
    && item.unreadCount > 0
    && !quietSessions.has(item.sessionId)
    && !quietTasks.has(item.taskId ?? "")
    && !isWorkflowNodeSession(item.sessionId)
    && (sessionIds.has(item.sessionId) || item.projectId === projectId),
  );
}

/**
 * 已读游标之后的第一条消息。没有游标时，整段对话都算未读。
 * 游标已经是最后一条时，没有新消息。
 */
export function firstUnreadMessageId(
  messageIds: readonly string[],
  readMessageId: string | null | undefined,
): string | null {
  if (!messageIds.length) return null;
  if (!readMessageId) return messageIds[0];
  const index = messageIds.indexOf(readMessageId);
  if (index < 0) return messageIds[0];
  return messageIds[index + 1] ?? null;
}

/** 列表只显示纯文本，去掉加粗标记。 */
export function plainInboxLine(source: string): string {
  return source.replace(/\*\*(.+?)\*\*/g, "$1").replace(/__(.+?)__/g, "$1").replace(/\*\*|__/g, "");
}

/** 收件箱列表用的一行摘要，优先取最后一条助手回复。 */
export function inboxPreview(assistantTexts: string[], fallback = ""): string {
  const source = [...assistantTexts].reverse().find((text) => text.trim()) ?? fallback;
  const text = plainInboxLine(source).replace(/\s+/g, " ").trim();
  if (!text) return "对话已结束";
  return text.length > 80 ? `${text.slice(0, 80)}…` : text;
}
