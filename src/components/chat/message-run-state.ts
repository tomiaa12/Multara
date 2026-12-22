import type { ChatMessage, RunStatus } from "../../domain/types";

/** 这一轮还在排队或输出。中途回报和直播气泡共用同一个 run。 */
export function messageRunOpen(status: RunStatus | undefined): boolean {
  return status === "queued" || status === "running";
}

/**
 * 过程区是否按运行中展开。
 * Cursor 把正文一段段追加到 `run:` 气泡上，有字不代表这轮结束。
 * 已落库的中途回报是另一条消息，转圈只留在 `run:` 上。
 */
export function messageIsRunning(message: ChatMessage, status: RunStatus | undefined): boolean {
  if (!message.runId || status !== "running") return false;
  if (message.content.trim() && message.id !== `run:${message.runId}`) return false;
  return true;
}

/** 重载时把还没落库的直播气泡按时间插回去，不要一律接到已落库消息后面。 */
export function mergePersistedMessages(persisted: ChatMessage[], live: ChatMessage[]): ChatMessage[] {
  return [...persisted, ...live].sort((left, right) => {
    const byTime = left.createdAt.localeCompare(right.createdAt);
    if (byTime) return byTime;
    return left.id.localeCompare(right.id);
  });
}
