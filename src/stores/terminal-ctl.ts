import { onAppEvent, pushDevEvent } from "../dev/dev-events";
import * as backend from "../services/backend";
import { useAppStore } from "./app";
import { keepFocusOnTerminalReveal } from "./terminal-reveal";
import { trackTerminal } from "./running-terminals";
import type { TerminalTab } from "../components/workbench/TerminalPanel.vue";
import {
  ensureWorkspaceTerminal,
  liveTerminalForWorkspace,
  openTerminalSession,
  selectTerminalSession,
  terminalSessions,
} from "./terminal-sessions";

type TerminalCtlPayload = {
  requestId: string;
  sessionId?: string;
  method: "open" | "run" | "write" | "focus";
  workspaceId?: string;
  projectId?: string;
  cwd?: string;
  title?: string;
  command?: string | null;
  text?: string;
  id?: string;
  newTab?: boolean;
};

type TerminalCtlResult =
  | { ok: true; value: { id: string; cwd?: string; title?: string } }
  | { ok: false; reason: string; message?: string };

let started = false;

type ShownTerminal = {
  id: string;
  workspaceId: string;
  projectId?: string;
  cwd?: string;
  title?: string;
  pid?: number;
};

function showTerminalInBrowser(tab: ShownTerminal) {
  pushDevEvent("terminal-shown", tab);
}

function revealIntegratedTerminal(tab: Pick<TerminalTab, "id" | "workspaceId"> | undefined) {
  if (!tab?.id || !tab.workspaceId) return;
  if (!terminalSessions.value.some((item) => item.id === tab.id)) return;
  keepFocusOnTerminalReveal();
  useAppStore().revealTerminal(tab.workspaceId, tab.id);
}

function adoptShownTerminal(tab: ShownTerminal) {
  if (!tab?.id || !tab.workspaceId) return;
  if (!terminalSessions.value.some((item) => item.id === tab.id)) {
    terminalSessions.value = [...terminalSessions.value, {
      id: tab.id,
      title: tab.title || "终端",
      cwd: tab.cwd || "",
      workspaceId: tab.workspaceId,
      live: true,
      pending: false,
      message: "",
      groupId: tab.id,
      pid: tab.pid,
    }];
    if (tab.projectId) {
      trackTerminal({
        id: tab.id,
        title: tab.title || "终端",
        projectId: tab.projectId,
        workspaceId: tab.workspaceId,
      });
    }
  }
  selectTerminalSession(tab.id);
  revealIntegratedTerminal({ id: tab.id, workspaceId: tab.workspaceId });
}

/** 监听控制通道发来的 terminal-ctl，在集成终端里开面板 / 跑命令。 */
export function startTerminalCtlWatch() {
  if (started) return;
  started = true;
  void onAppEvent<ShownTerminal>("terminal-shown", (event) => {
    adoptShownTerminal(event.payload);
  });
  void onAppEvent<TerminalCtlPayload>("terminal-ctl", async (event) => {
    const payload = event.payload;
    if (!payload?.requestId) return;
    const result = await handleTerminalCtl(payload);
    await backend.resolveUiOutbound(payload.requestId, result);
  });
}

async function handleTerminalCtl(payload: TerminalCtlPayload): Promise<TerminalCtlResult> {
  try {
    if (payload.method === "write") {
      const id = payload.id?.trim();
      if (!id) return { ok: false, reason: "not_found", message: "missing id" };
      if (!terminalSessions.value.some((item) => item.id === id && item.live)) {
        return { ok: false, reason: "not_found" };
      }
      await backend.terminalWrite(id, payload.text ?? "");
      selectTerminalSession(id);
      const tab = terminalSessions.value.find((item) => item.id === id);
      revealIntegratedTerminal(tab);
      if (tab) {
        showTerminalInBrowser({
          id: tab.id,
          workspaceId: tab.workspaceId,
          cwd: tab.cwd,
          title: tab.customTitle || tab.title,
          pid: tab.pid,
        });
      }
      return { ok: true, value: { id } };
    }

    if (payload.method === "focus") {
      const id = payload.id?.trim();
      if (id) {
        if (!terminalSessions.value.some((item) => item.id === id)) {
          return { ok: false, reason: "not_found" };
        }
        selectTerminalSession(id);
        const tab = terminalSessions.value.find((item) => item.id === id);
        revealIntegratedTerminal(tab);
        return { ok: true, value: { id, cwd: tab?.cwd, title: tab?.title } };
      }
      const opened = await openOrReuse(payload);
      revealIntegratedTerminal(opened);
      return {
        ok: true,
        value: { id: opened.id, cwd: opened.cwd, title: opened.title },
      };
    }

    const opened = await openOrReuse(payload);
    revealIntegratedTerminal(opened);
    showTerminalInBrowser({
      id: opened.id,
      workspaceId: opened.workspaceId,
      projectId: payload.projectId,
      cwd: opened.cwd,
      title: opened.title,
      pid: opened.pid,
    });
    const command = payload.command?.trim();
    if (command) {
      // 等 shell 提示符落稳再写入，避免命令被吞进启动输出
      await wait(120);
      const text = command.endsWith("\n") ? command : `${command}\n`;
      await backend.terminalWrite(opened.id, text);
    }
    return {
      ok: true,
      value: { id: opened.id, cwd: opened.cwd, title: opened.title },
    };
  } catch (error) {
    const reason = error && typeof error === "object" && "reason" in error
      ? String((error as { reason?: string }).reason || "failed")
      : "failed";
    return {
      ok: false,
      reason,
      message: error instanceof Error ? error.message : String(error),
    };
  }
}

async function openOrReuse(payload: TerminalCtlPayload) {
  const workspaceId = payload.workspaceId?.trim();
  const cwd = payload.cwd?.trim();
  const title = payload.title?.trim() || "终端";
  const projectId = payload.projectId?.trim() || "";
  if (!workspaceId || !cwd) {
    const error = new Error("no_workspace") as Error & { reason: string };
    error.reason = "no_workspace";
    throw error;
  }
  // 跑服务用 --new：当前工作台里同名终端还在就接着用，否则单独开一个标签。
  // 短命令不走这里，留在聊天卡片里。
  if (payload.newTab) {
    const named = [...terminalSessions.value].reverse().find((item) =>
      item.workspaceId === workspaceId
      && item.live
      && !item.pending
      && (item.customTitle || item.title) === title,
    );
    if (named) {
      selectTerminalSession(named.id);
      return named;
    }
    return openTerminalSession({ workspaceId, cwd, title, projectId });
  }
  const existing = liveTerminalForWorkspace(workspaceId);
  if (existing) {
    selectTerminalSession(existing.id);
    return existing;
  }
  return ensureWorkspaceTerminal({ workspaceId, cwd, title, projectId });
}

function wait(ms: number) {
  return new Promise<void>((resolve) => {
    window.setTimeout(resolve, ms);
  });
}
