import { listen } from "@tauri-apps/api/event";
import { remoteHostId } from "../services/remote-target";
import { inTauri, isWebClient } from "../services/runtime-env";
import { webTransport } from "../services/web-transport";
import type { RemoteEventEnvelope } from "../domain/remote";

const browserDev = import.meta.env.MULTARA_BROWSER_DEV === true;

/** 浏览器 DEV 时主窗口是隐藏的 invoke worker，界面事件要转给 Chrome。 */
export function browserDevWorker() {
  return browserDev && inTauri();
}

/** 桌面窗口把已经打开的终端告诉同一套 Vite 上的浏览器页面。 */
export function pushDevEvent(event: string, payload: unknown) {
  if (!import.meta.env.DEV || !inTauri()) return;
  void fetch("/__multara/push-events", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify([{ event, payload }]),
  }).catch(() => undefined);
}

type Handler = (event: { payload: unknown }) => void;

type EventSlot = {
  handlers: Map<string, Set<Handler>>;
  polling: boolean;
};

function eventSlot(): EventSlot {
  const host = window as Window & { __multaraDevEvents?: EventSlot };
  if (!host.__multaraDevEvents) {
    host.__multaraDevEvents = { handlers: new Map(), polling: false };
  }
  return host.__multaraDevEvents;
}

function deliver(event: string, payload: unknown) {
  eventSlot().handlers.get(event)?.forEach((handler) => {
    try {
      handler({ payload });
    } catch (error) {
      console.error("dev event", event, error);
    }
  });
}

async function poll() {
  const slot = eventSlot();
  while (slot.polling) {
    try {
      const response = await fetch("/__multara/events", { cache: "no-store" });
      if (response.ok) {
        const batch = (await response.json()) as Array<{ event?: string; payload?: unknown }>;
        for (const item of batch) {
          if (item?.event) deliver(item.event, item.payload);
        }
      }
    } catch {
      // 开发服务器还没起来
    }
    await new Promise((resolve) => window.setTimeout(resolve, 80));
  }
}

function ensurePoller() {
  if (inTauri() || !import.meta.env.DEV) return;
  const slot = eventSlot();
  if (slot.polling) return;
  slot.polling = true;
  void poll();
}

let remoteHandlers: Map<string, Set<Handler>> | null = null;

/** 远程模式：主机推来的事件经本机 Tauri 事件 `remote-event` 转发，只分发当前主机的。 */
function onRemoteEvent(hostId: string, name: string, handler: Handler): () => void {
  if (!remoteHandlers) {
    const handlers = new Map<string, Set<Handler>>();
    remoteHandlers = handlers;
    void listen<RemoteEventEnvelope>("remote-event", ({ payload }) => {
      if (payload?.hostId !== hostId) return;
      handlers.get(payload.event)?.forEach((item) => item({ payload: payload.payload }));
    });
  }
  const set = remoteHandlers.get(name) ?? new Set();
  set.add(handler);
  remoteHandlers.set(name, set);
  return () => set.delete(handler);
}

/** 桌面里直接听 Tauri。浏览器开发页听桌面窗口转过来的事件。隐藏的浏览器 DEV 窗口自己不处理。 */
export function onAppEvent<T>(
  name: string,
  handler: (event: { payload: T }) => void,
): Promise<() => void> {
  if (isWebClient()) {
    return Promise.resolve(webTransport.onEvent(name, (payload) => handler({ payload: payload as T })));
  }
  if (browserDevWorker()) return Promise.resolve(() => undefined);
  const hostId = remoteHostId();
  if (hostId && inTauri()) {
    return Promise.resolve(onRemoteEvent(hostId, name, handler as Handler));
  }
  if (inTauri()) {
    return listen<T>(name, handler).then((unlisten) => unlisten);
  }
  if (!import.meta.env.DEV) return Promise.resolve(() => undefined);
  ensurePoller();
  const wrapped: Handler = (event) => handler(event as { payload: T });
  const handlers = eventSlot().handlers;
  const set = handlers.get(name) ?? new Set();
  set.add(wrapped);
  handlers.set(name, set);
  return Promise.resolve(() => {
    set.delete(wrapped);
  });
}

/**
 * 本机窗口自己的事件（原生内嵌浏览器、本机配对确认、控制端连接状态、Surface 控制等）：
 * 远程模式下也不转去听主机；不在 Tauri 里时没有来源。
 */
export function onLocalEvent<T>(
  name: string,
  handler: (event: { payload: T }) => void,
): Promise<() => void> {
  if (!inTauri()) return Promise.resolve(() => undefined);
  return listen<T>(name, handler).then((unlisten) => unlisten);
}
