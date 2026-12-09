import type { TerminalTab } from "../components/workbench/TerminalPanel.vue";

export type TerminalRevealRequest = {
  workspaceId?: string;
  terminalId?: string;
};

/** AI 拉起终端时为 true：面板可以展开，但不要把焦点从输入框挪走。用户自己打开终端时清掉。 */
let revealKeepsFocus = false;

export function keepFocusOnTerminalReveal() {
  revealKeepsFocus = true;
}

export function allowTerminalFocus() {
  revealKeepsFocus = false;
}

export function terminalRevealKeepsFocus() {
  return revealKeepsFocus;
}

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