import type { TerminalTab } from "../components/workbench/TerminalPanel.vue";

export type TerminalRevealRequest = {
  workspaceId?: string;
  terminalId?: string;
};

/** AI 拉起终端时为 true：面板可以展开，但不要把焦点从输入框挪走。 */
let revealKeepsFocus = false;
/** 只有用户这一下明确要进终端时为 true，聚焦一次就用掉。高度、换标签、重新进入需求不会自己再领一次。 */
let focusRequested = false;

export function keepFocusOnTerminalReveal() {
  revealKeepsFocus = true;
  focusRequested = false;
}

export function allowTerminalFocus() {
  revealKeepsFocus = false;
  focusRequested = true;
}

/** 用户回到输入框或其它编辑区后，收起尚未用掉的终端聚焦许可。 */
export function releaseTerminalFocus() {
  focusRequested = false;
}

export function terminalRevealKeepsFocus() {
  return revealKeepsFocus;
}

export function consumeTerminalFocus() {
  if (revealKeepsFocus || !focusRequested) return false;
  focusRequested = false;
  return true;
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