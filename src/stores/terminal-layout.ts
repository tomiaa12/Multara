/** 工作台 / 收件箱按需求记住终端面板是否打开。只留在这次运行里，重启后清空。 */

const WORKBENCH_PREFIX = "multara.workbench.terminalOpen.";
const INBOX_PREFIX = "multara.inbox.terminalOpen.";
const INBOX_LEGACY_KEY = "multara.inbox.terminalOpen";

const openState = new Map<string, boolean>();

function stateKey(surface: "workbench" | "inbox", projectId: string) {
  return `${surface}:${projectId}`;
}

/** 清掉旧版写进 localStorage 的开关，避免重启后把空终端面板再打开。 */
export function forgetPersistedTerminalOpen() {
  if (typeof localStorage === "undefined") return;
  const stale: string[] = [];
  for (let index = 0; index < localStorage.length; index += 1) {
    const key = localStorage.key(index);
    if (!key) continue;
    if (key === INBOX_LEGACY_KEY || key.startsWith(WORKBENCH_PREFIX) || key.startsWith(INBOX_PREFIX)) {
      stale.push(key);
    }
  }
  for (const key of stale) localStorage.removeItem(key);
}

forgetPersistedTerminalOpen();

export function readProjectTerminalOpen(
  surface: "workbench" | "inbox",
  projectId: string,
): boolean {
  if (!projectId) return false;
  return openState.get(stateKey(surface, projectId)) === true;
}

export function writeProjectTerminalOpen(
  surface: "workbench" | "inbox",
  projectId: string,
  open: boolean,
) {
  if (!projectId) return;
  openState.set(stateKey(surface, projectId), open);
}
