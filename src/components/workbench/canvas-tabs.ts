import type { CanvasInstance, ChatSession } from "../../domain/types";
import { isWorkflowNodeSession } from "../../domain/workflow";

/** 这个需求下的会话。工作流节点会话不占工作台标签。 */
export function requirementSessionIds(sessions: ChatSession[], projectId: string) {
  if (!projectId) return [];
  return sessions
    .filter((session) => {
      if (isWorkflowNodeSession(session.id)) return false;
      if (session.projectId === projectId) return true;
      return (session.projectIds ?? []).includes(projectId);
    })
    .map((session) => session.id);
}

/** 需求里所有已加载会话的可见 Canvas。同一实例只保留一份。 */
export function visibleCanvasInstances(
  sessionIds: string[],
  isLoaded: (sessionId: string) => boolean,
  listFor: (sessionId: string) => CanvasInstance[],
) {
  const seen = new Set<string>();
  const wanted: CanvasInstance[] = [];
  for (const sessionId of sessionIds) {
    if (!isLoaded(sessionId)) continue;
    for (const item of listFor(sessionId)) {
      if (!item.visible) continue;
      const key = `${item.sessionId}/${item.instanceId}`;
      if (seen.has(key)) continue;
      seen.add(key);
      wanted.push(item);
    }
  }
  return wanted;
}

/** 列表还没拉回来的会话，已有标签先留着，避免切对话时被当成「没有 Canvas」删掉。 */
export function keepUnloadedCanvasTab(
  sessionId: string,
  sessionIds: string[],
  isLoaded: (id: string) => boolean,
) {
  return sessionIds.includes(sessionId) && !isLoaded(sessionId);
}
