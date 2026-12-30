import { onLocalEvent } from "../dev/dev-events";
import * as backend from "../services/backend";
import { inTauri } from "../services/runtime-env";

export type SurfaceCtlPayload = {
  requestId: string;
  sessionId?: string;
  method: string;
  path?: string | null;
  url?: string | null;
  line?: number | null;
  tabId?: string | null;
};

export type BrowserTabHost = {
  list: () => { tabId: string; url: string; active: boolean }[];
  open: (url: string, tabId?: string) => string;
  select: (tabId: string) => void;
  close: (tabId: string) => Promise<unknown> | unknown;
};

/** `multara browser` 的标签操作。页面内的操作由后端直接驱动对应 webview。 */
export async function handleBrowserTabCtl(
  payload: SurfaceCtlPayload,
  host: BrowserTabHost,
): Promise<SurfaceCtlResult | null> {
  const tabId = payload.tabId?.trim() || "";
  const known = () => host.list().some((tab) => tab.tabId === tabId);
  switch (payload.method) {
    case "browser-tabs":
      return { ok: true, value: { tabs: host.list() } };
    case "browser-tab-open": {
      const url = payload.url?.trim();
      if (!url) return { ok: false, reason: "invalid", message: "缺少地址" };
      if (tabId && !known()) return { ok: false, reason: "not_found", message: `tab ${tabId} not found` };
      return { ok: true, value: { tabId: host.open(url, tabId || undefined) } };
    }
    case "browser-tab-select":
      if (!known()) return { ok: false, reason: "not_found", message: `tab ${tabId} not found` };
      host.select(tabId);
      return { ok: true, value: { tabId } };
    case "browser-tab-close":
      if (!known()) return { ok: false, reason: "not_found", message: `tab ${tabId} not found` };
      await host.close(tabId);
      return { ok: true, value: { tabId } };
    default:
      return null;
  }
}

export type SurfaceCtlResult =
  | { ok: true; value: unknown }
  | { ok: false; reason: string; message?: string };

type Handler = {
  priority: number;
  matches: (sessionId: string) => boolean;
  handle: (payload: SurfaceCtlPayload) => Promise<SurfaceCtlResult>;
};

const handlers: Handler[] = [];
let started = false;

export function registerSurfaceCtl(handler: Handler): () => void {
  handlers.push(handler);
  return () => {
    const index = handlers.indexOf(handler);
    if (index >= 0) handlers.splice(index, 1);
  };
}

/** 监听控制通道发来的 surface-ctl。收件箱优先于工作台。 */
export function startSurfaceCtlWatch() {
  if (started || !inTauri()) return;
  started = true;
  void onLocalEvent<SurfaceCtlPayload>("surface-ctl", async (event) => {
    const payload = event.payload;
    if (!payload?.requestId) return;
    const sessionId = payload.sessionId ?? "";
    const handler = handlers
      .filter((item) => item.matches(sessionId))
      .sort((left, right) => right.priority - left.priority)[0];
    const result: SurfaceCtlResult = handler
      ? await handler.handle(payload).catch((error: unknown) => ({
          ok: false,
          reason: "failed",
          message: error instanceof Error ? error.message : String(error),
        }))
      : { ok: false, reason: "not_open" };
    await backend.resolveUiOutbound(payload.requestId, result);
  });
}
