import type { TerminalTab } from "../components/workbench/TerminalPanel.vue";

export type TerminalRevealRequest = {
  workspaceId?: string;
  terminalId?: string;
};

/** 把 reveal 请求解析成当前侧栏里能展示的终端；解析不到则不展开底栏。 */
export function resolveTerminalRevealTab(
  sessions: TerminalTab[],
  visibleWorkspaceIds: ReadonlySet<string>,
  request: TerminalRevealRequest,
): TerminalTab | undefined {
  const byId = request.terminalId
    ? sessions.find((item) => item.id === request.terminalId)
    : undefined;
  const byWorkspace = request.workspaceId
    ? sessions.find((item) => item.workspaceId === request.workspaceId && item.live && !item.pending)
      ?? sessions.find((item) => item.workspaceId === request.workspaceId)
    : undefined;
  const tab = byId ?? byWorkspace;
  if (!tab || !visibleWorkspaceIds.has(tab.workspaceId)) return undefined;
  return tab;
}