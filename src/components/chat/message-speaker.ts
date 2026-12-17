import type { Agent, ChatMessage, ChatSession, RunEvent, Squad, Task } from "../../domain/types";
import { isWorkflowRunSession } from "../../domain/workflow";
import { t } from "../../i18n";

export type SpeakerRole = "lead" | "member" | "solo";

export interface SpeakerInfo {
  agentId: string;
  name: string;
  avatar: string;
  roleLabel: string;
  roleKind: SpeakerRole;
  internal: boolean;
  audienceName: string | null;
  audienceRole: string | null;
}

export interface SentTargetInfo {
  value: string;
  label: string;
  avatar: string;
}

/** 这一轮对话发给谁：同一会话里可先对智能体、再对小队。 */
export type TurnTarget = { type: "agent" | "squad"; id: string };

function agentById(agents: Agent[], id: string | null | undefined) {
  if (!id) return undefined;
  return agents.find((item) => item.id === id);
}

function squadById(squads: Squad[], id: string | null | undefined) {
  if (!id) return undefined;
  return squads.find((item) => item.id === id);
}

/**
 * 只在「这一轮目标是该小队」时标队长/队员；单独聊智能体一律「智能体」。
 * 不再看全局有没有进过别的小队。
 */
function roleInSquad(agentId: string, squads: Squad[], squadId: string | null | undefined): SpeakerRole {
  if (!squadId) return "solo";
  const squad = squads.find((item) => item.id === squadId);
  if (!squad) return "solo";
  if (squad.leaderAgentId === agentId) return "lead";
  if (squad.memberAgentIds.includes(agentId)) return "member";
  return "solo";
}

export interface MentionInfo {
  id: string;
  name: string;
  roleLabel: string;
}

function roleLabel(kind: SpeakerRole): string {
  if (kind === "lead") return t("chat.role.lead");
  if (kind === "member") return t("chat.role.member");
  return t("chat.role.agent");
}

/**
 * 解析这条消息所属轮次的发送目标。
 * 优先消息自身 → 同 turn 用户消息 → 时间线上最近一条带目标的用户消息 → 当前会话目标（直播气泡兜底）。
 */
export function resolveTurnTarget(
  message: ChatMessage,
  messages: ChatMessage[],
  session?: ChatSession | null,
): TurnTarget | null {
  if (message.targetType && message.targetId) {
    return { type: message.targetType, id: message.targetId };
  }
  if (message.turnId) {
    const sameTurn = messages.find(
      (item) =>
        item.turnId === message.turnId
        && item.role === "user"
        && item.targetType
        && item.targetId,
    );
    if (sameTurn?.targetType && sameTurn.targetId) {
      return { type: sameTurn.targetType, id: sameTurn.targetId };
    }
  }
  const index = messages.findIndex((item) => item.id === message.id);
  const before = index >= 0 ? messages.slice(0, index) : messages;
  for (let cursor = before.length - 1; cursor >= 0; cursor -= 1) {
    const item = before[cursor];
    if (item?.role === "user" && item.targetType && item.targetId) {
      return { type: item.targetType, id: item.targetId };
    }
  }
  if (session?.targetType && session.targetId) {
    return { type: session.targetType, id: session.targetId };
  }
  return null;
}

/**
 * 派活之后、队员还在跑时，直播气泡还没写入 audience。
 * 用同一轮里点名这个队员的派活消息，先把它当成回给负责人，边框才能马上包住。
 */
export function liveAssignmentAudience(
  messages: ChatMessage[],
  agentId: string | null | undefined,
): string | null {
  if (!agentId) return null;
  for (let index = messages.length - 1; index >= 0; index -= 1) {
    const message = messages[index];
    if (!message) continue;
    if (message.role === "user") break;
    if (
      message.messageKind === "assignment"
      && message.audienceType === "agent"
      && message.audienceId === agentId
      && message.agentId
    ) {
      return message.agentId;
    }
  }
  return null;
}

/** 会话里能新开派活卡片的人：选中的智能体，或小队队长。 */
export function sessionCardOwnerId(
  session: { targetType?: string | null; targetId?: string | null } | null | undefined,
  squads: Array<{ id: string; leaderAgentId: string }>,
): string | null {
  if (!session?.targetId) return null;
  if (session.targetType === "squad") {
    return squads.find((item) => item.id === session.targetId)?.leaderAgentId ?? null;
  }
  if (session.targetType === "agent") return session.targetId;
  return null;
}

/**
 * 每张派活卡片收回自己队员的回复。
 * 只有负责人的 @ 新开卡片。被派的人再 @ 别人，留在原来那张卡片里。
 * 同一个队员可能被连续派活两次：回复只归到它前面最近的那张卡片。
 */
export function assignmentReplies(
  messages: ChatMessage[],
  ownerId: string | null = null,
): Map<string, ChatMessage[]> {
  const byAssignment = new Map<string, ChatMessage[]>();
  const latestFor = new Map<string, { id: string; leaderId: string }>();
  for (const message of messages) {
    if (message.role === "user") {
      latestFor.clear();
      continue;
    }
    if (isLeaderAssignment(message) && message.audienceId && message.agentId) {
      const home = message.agentId !== ownerId ? latestFor.get(message.agentId) : undefined;
      if (home) {
        byAssignment.get(home.id)?.push(message);
        if (message.audienceId !== home.leaderId && message.audienceId !== ownerId) {
          latestFor.set(message.audienceId, home);
        }
        continue;
      }
      byAssignment.set(message.id, []);
      latestFor.set(message.audienceId, { id: message.id, leaderId: message.agentId });
      continue;
    }
    if (message.role !== "assistant" || message.messageKind === "assignment") continue;
    const memberCard = message.agentId ? latestFor.get(message.agentId) : undefined;
    if (memberCard) {
      byAssignment.get(memberCard.id)?.push(message);
      continue;
    }
    // 负责人回到这张卡片里 @ 对方，或只评论一句。给用户的总结 audience 是 user，留在卡片外。
    const leaderCard = message.audienceType === "agent" && message.audienceId
      ? latestFor.get(message.audienceId)
      : undefined;
    if (
      leaderCard
      && message.agentId === leaderCard.leaderId
      && (message.messageKind === "card_note" || message.messageKind === "message")
    ) {
      byAssignment.get(leaderCard.id)?.push(message);
    }
  }
  return byAssignment;
}

export function foldedAssignmentReplyIds(
  messages: ChatMessage[],
  ownerId: string | null = null,
): Set<string> {
  const ids = new Set<string>();
  for (const replies of assignmentReplies(messages, ownerId).values()) {
    for (const reply of replies) ids.add(reply.id);
  }
  return ids;
}

/** 这张卡片里会跑起来的人：被负责人派到的人，以及卡片内再 @ 到的人。 */
export function cardRunningAgentIds(card: ChatMessage, replies: ChatMessage[]): string[] {
  const ids: string[] = [];
  if (card.audienceId) ids.push(card.audienceId);
  for (const reply of replies) {
    if (isLeaderAssignment(reply) && reply.audienceId && !ids.includes(reply.audienceId)) {
      ids.push(reply.audienceId);
    }
  }
  return ids;
}

/** 这张卡片之后又开了新一轮，或又派了一张给同一个人。占位状态不要留在上面。 */
function laterCardClaimsAgent(messages: ChatMessage[], cardId: string, agentId: string): boolean {
  const grouped = assignmentReplies(messages);
  let seen = false;
  for (const message of messages) {
    if (!seen) {
      if (message.id === cardId) seen = true;
      continue;
    }
    if (message.role === "user") return true;
    const replies = grouped.get(message.id);
    if (!replies) continue;
    if (cardRunningAgentIds(message, replies).includes(agentId)) return true;
  }
  return false;
}

/**
 * 卡片底部该显示谁。
 * 直播气泡（`run:<id>`）在这张卡片里才挂头像和状态。
 * 已落库的中途回报和下面正在跑的卡片共用同一个 run 时，状态留在下面那张，不留在上面。
 */
export function cardLiveAgentId(
  card: ChatMessage,
  replies: ChatMessage[],
  runStates: Record<string, RunEvent>,
  sessionId: string,
  messages: ChatMessage[],
): string {
  const participants = cardRunningAgentIds(card, replies);
  if (!participants.length) return "";
  const runningEvents = Object.values(runStates).filter((event) =>
    event.sessionId === sessionId
    && Boolean(event.agentId)
    && participants.includes(event.agentId)
    && (event.status === "queued" || event.status === "running")
    && !event.runId.startsWith("pending:"),
  );
  if (!runningEvents.length) return "";
  const owned = runningEvents.find((event) =>
    replies.some((item) => item.id === `run:${event.runId}`),
  );
  if (owned?.agentId) return owned.agentId;
  const spoken = new Set(replies.map((item) => item.agentId).filter((id): id is string => Boolean(id)));
  const waiting = runningEvents.find((event) => event.agentId && !spoken.has(event.agentId));
  if (!waiting?.agentId) return "";
  if (laterCardClaimsAgent(messages, card.id, waiting.agentId)) return "";
  return waiting.agentId;
}

/** 这一轮已经派出去的队员。他们的进行中状态画在各自卡片里，不再堆到列表最下面。 */
export function openAssignmentAssigneeIds(
  messages: ChatMessage[],
  ownerId: string | null = null,
): Set<string> {
  let start = 0;
  for (let index = messages.length - 1; index >= 0; index -= 1) {
    if (messages[index]?.role === "user") {
      start = index + 1;
      break;
    }
  }
  const grouped = assignmentReplies(messages, ownerId);
  const ids = new Set<string>();
  for (const message of messages.slice(start)) {
    const replies = grouped.get(message.id);
    if (!replies) continue;
    for (const id of cardRunningAgentIds(message, replies)) ids.add(id);
  }
  return ids;
}

export function isLeaderAssignment(message: ChatMessage): boolean {
  return message.role === "assistant"
    && message.messageKind === "assignment"
    && message.audienceType === "agent"
    && Boolean(message.agentId)
    && Boolean(message.audienceId);
}

/** 派活消息的可见文字：整段指令，去掉残留的 mention 链接标记。 */
export function assignmentVisibleText(content: string): string {
  const text = content.trim();
  if (!text) return t("chat.assignmentFallback");
  return text.replace(/\[@?([^\]]+)\]\(mention:\/\/[^)]+\)/g, "@$1").trim();
}

export interface AssignmentSubtaskRef {
  title: string;
  id: string;
  /** 样式预览等调试场景：不读 store，直接喂嵌套卡内容。 */
  preview?: {
    status?: Task["status"];
    agent?: { id: string; name: string; avatar: string };
    reply?: string;
    pending?: boolean;
  };
}

/** 从派活正文里抽出子任务标题与 id（「标题」（`id`））。 */
export function parseAssignmentSubtask(content: string): AssignmentSubtaskRef | null {
  const text = content.trim();
  if (!text) return null;
  const quoted = text.match(/[「"](.+?)[」"]\s*[（(]`([0-9a-fA-F-]{8,})`[）)]/);
  if (quoted?.[1] && quoted[2]) return { title: quoted[1], id: quoted[2] };
  return null;
}

/** 同一 exchange 里连续两条对用户的同智能体回复时，后一条可藏头像行。 */
export function shouldHideAssistantSpeaker(previous: ChatMessage | undefined, current: ChatMessage) {
  if (!previous || previous.role !== "assistant" || current.role !== "assistant") return false;
  if (current.messageKind === "assignment" || previous.messageKind === "assignment") return false;
  if (current.messageKind === "channel_outbound" || previous.messageKind === "channel_outbound") return false;
  if (previous.audienceType === "agent" || current.audienceType === "agent") return false;
  if (!previous.agentId || previous.agentId !== current.agentId) return false;
  return true;
}

/**
 * 派活后第一条对用户的助手回复：在其下方嵌子任务回复卡片。
 * 后续汇总回复不再重复嵌套。
 * 若时间线里已有被指派方 @ 回来的桥接消息，则不再嵌套（避免双份）。
 */
export function subtaskEmbedForMessage(
  messages: ChatMessage[],
  index: number,
): AssignmentSubtaskRef | null {
  const current = messages[index];
  if (!current || current.role !== "assistant") return null;
  if (current.messageKind === "assignment" || current.audienceType === "agent") return null;

  for (let cursor = index - 1; cursor >= 0; cursor -= 1) {
    const previous = messages[cursor];
    if (!previous) continue;
    if (previous.role === "user") break;
    if (!isLeaderAssignment(previous)) continue;
    const afterAssignment: ChatMessage[] = [];
    for (let scan = cursor + 1; scan < messages.length; scan += 1) {
      const item = messages[scan];
      if (!item || item.role === "user") break;
      afterAssignment.push(item);
    }
    const assigneeId = previous.audienceId;
    // 父会话已有 B@A 桥接时不再嵌套，避免与真实对话双份
    if (assigneeId && afterAssignment.some((item) =>
      item.role === "assistant"
      && item.audienceType === "agent"
      && item.agentId === assigneeId
      && item.messageKind !== "assignment"
    )) {
      return null;
    }
    const gap = messages.slice(cursor + 1, index);
    if (gap.some((item) =>
      item.role === "assistant"
      && item.messageKind !== "assignment"
      && item.audienceType !== "agent"
    )) {
      return null;
    }
    return parseAssignmentSubtask(previous.content);
  }
  return null;
}

export function speakerForMessage(
  message: ChatMessage,
  agents: Agent[],
  squads: Squad[],
  fallbackAgentId?: string | null,
  options?: { messages?: ChatMessage[]; session?: ChatSession | null },
): SpeakerInfo | null {
  if (message.role !== "assistant" && message.role !== "system") return null;
  // 工作流总览是引擎写入的，消息上没有 agentId，说话人用会话负责人。
  const workflowOwnerId = isWorkflowRunSession(options?.session?.id) && !message.agentId
    ? options?.session?.targetId
    : "";
  const agentId = message.role === "system"
    ? (message.agentId || "")
    : (message.agentId || fallbackAgentId || workflowOwnerId || "");
  if (message.role === "system" && !agentId) {
    return {
      agentId: "",
      name: t("chat.commentAuthor"),
      avatar: "评",
      roleLabel: t("chat.commentPill"),
      roleKind: "solo",
      internal: false,
      audienceName: null,
      audienceRole: null,
    };
  }
  const agent = agentById(agents, agentId);
  const target = resolveTurnTarget(message, options?.messages ?? [], options?.session);
  const squadId = target?.type === "squad" ? target.id : null;
  const kind = roleInSquad(agentId, squads, squadId);
  const audience = agentById(agents, message.audienceId);
  const internal = message.audienceType === "agent" && Boolean(message.audienceId);
  return {
    agentId,
    name: agent?.name || t("chat.role.agent"),
    avatar: agent?.avatar || "M",
    roleLabel: roleLabel(kind),
    roleKind: kind,
    internal,
    audienceName: audience?.name ?? null,
    audienceRole: audience ? roleLabel(roleInSquad(audience.id, squads, squadId)) : null,
  };
}

export function sentTargetForMessage(
  message: ChatMessage,
  agents: Agent[],
  squads: Squad[],
  session?: ChatSession | null,
): SentTargetInfo | null {
  const targetType = message.targetType ?? session?.targetType ?? null;
  const targetId = message.targetId ?? session?.targetId ?? null;
  if (!targetType || !targetId) return null;
  if (targetType === "squad") {
    const squad = squadById(squads, targetId);
    const leader = agentById(agents, squad?.leaderAgentId);
    return {
      value: `squad:${targetId}`,
      label: squad ? t("chat.squadLabel", { name: squad.name }) : t("inbox.squadFallback"),
      avatar: leader?.avatar || "◉",
    };
  }
  const agent = agentById(agents, targetId);
  return {
    value: `agent:${targetId}`,
    label: agent?.name || t("inbox.agentFallback"),
    avatar: agent?.avatar || "M",
  };
}

const CHANNEL_SOURCES = new Set(["feishu", "lark", "slack", "dingtalk", "wecom", "telegram", "weixin", "qq"]);

export function channelSourceLabel(type: string) {
  switch (type) {
    case "lark":
      return "Lark";
    case "feishu":
      return t("channels.feishu");
    case "slack":
      return "Slack";
    case "dingtalk":
      return t("channels.dingtalk");
    case "wecom":
      return t("channels.wecom");
    case "telegram":
      return "Telegram";
    case "weixin":
      return t("channels.weixin");
    case "qq":
      return "QQ";
    default:
      return type;
  }
}

/** 已经从聊天渠道发进来的用户消息，收件箱里不再当输入框改。 */
export function sentFromChannel(message: ChatMessage) {
  return message.role === "user" && CHANNEL_SOURCES.has(message.sourceType ?? "");
}
