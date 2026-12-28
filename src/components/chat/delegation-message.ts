import type { ChatMessage } from "../../domain/types";
import type { SessionDelegation } from "../../services/backend";

/** 派单卡片消息在 sourceMeta 里记下 delegationId；旧数据的 messageKind 可能仍被收成 message。 */
export function delegationIdOfMessage(
  message: Pick<ChatMessage, "sourceMeta">,
): string | null {
  const raw = message.sourceMeta?.delegationId;
  return typeof raw === "string" && raw.trim() ? raw.trim() : null;
}

export function isDelegationCardMessage(
  message: Pick<ChatMessage, "messageKind" | "sourceMeta">,
): boolean {
  return message.messageKind === "delegation" || Boolean(delegationIdOfMessage(message));
}

export function delegationForMessage(
  message: ChatMessage,
  delegations: readonly SessionDelegation[],
): SessionDelegation | null {
  if (!isDelegationCardMessage(message)) return null;
  const id = delegationIdOfMessage(message);
  const found = id ? delegations.find((item) => item.id === id) : undefined;
  if (found) return found;
  // 列表还没回来时先用消息本身占位；状态未知，先按已结束处理，避免误出取消。
  return {
    id: id ?? message.id,
    sessionId: message.sessionId,
    kind: message.audienceId ? "delegate" : "discussion",
    fromAgentId: message.agentId ?? "",
    toAgentId: message.audienceId ?? null,
    brief: message.content,
    status: "done",
    result: null,
    afterId: null,
    createdAt: message.createdAt,
  };
}

/** 没有对应时间线消息的派单，仍要能看见。 */
export function orphanDelegations(
  messages: readonly ChatMessage[],
  delegations: readonly SessionDelegation[],
): SessionDelegation[] {
  const shown = new Set(
    messages
      .map((message) => delegationIdOfMessage(message))
      .filter((id): id is string => Boolean(id)),
  );
  return delegations.filter((item) => !shown.has(item.id));
}
