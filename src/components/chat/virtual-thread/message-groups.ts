import type { ChatMessage } from "../../../domain/types";
import { isMcpAppsEnabled } from "../genui/block";

export interface MessageGroup<M extends ChatMessage = ChatMessage> {
  id: string;
  messages: M[];
}

/** ChatThreadList 通过 ref 暴露的接口 */
export interface ThreadListHandle {
  scrollToEnd(smooth?: boolean): void;
  revealRow(rowId: string, offset?: number): boolean;
  revealElementInRow(rowId: string, selector: string): boolean;
  setScrollTop(scrollTop: number): void;
  isAtBottom(): boolean;
  scrollTop(): number;
  setFollowing(next: boolean): void;
}

/** 每轮用户提问 + 后续助手回复为一组，对应虚拟列表的一行 */
export function groupMessagesByTurn<M extends ChatMessage>(messages: readonly M[]): MessageGroup<M>[] {
  const groups: MessageGroup<M>[] = [];
  for (const message of messages) {
    const current = groups.at(-1);
    if (message.role === "user" || !current) groups.push({ id: message.id, messages: [message] });
    else current.messages.push(message);
  }
  return groups;
}

export function groupIdOfMessage(groups: readonly MessageGroup[], messageId: string): string | null {
  for (const group of groups) {
    if (group.messages.some((message) => message.id === messageId)) return group.id;
  }
  return null;
}

/** 含 MCP 应用界面（iframe）的轮滚出视口也不卸载，否则 iframe 会整页重载、丢状态 */
export function groupNeedsKeepAlive(group: MessageGroup, settings?: Record<string, string> | null): boolean {
  if (!isMcpAppsEnabled(settings)) return false;
  return group.messages.some((message) =>
    message.timeline?.some((item) => item.eventType === "tool_use" && item.tool?.startsWith("mcp__")),
  );
}
