import { shallowRef, type ShallowRef } from "vue";
import type { RemoteError } from "../domain/remote";
import { t } from "../i18n";
import type { RemoteTransport } from "./remote-invoke";

/** 与主机 `frame::MAX_FRAME_BYTES` 一致 */
export const MAX_FRAME_BYTES = 16 * 1024 * 1024;
export const WEB_SOCKET_PATH = "/__multara/ws";
/** 重连成功后本地派发，订阅方按自己的方式补齐断线期间的变化 */
export const RECONNECTED_EVENT = "remote-reconnected";

export const CLOSE_UNPAIRED = 4401;
export const CLOSE_REVOKED = 4403;
export const CLOSE_HOST_DISABLED = 1001;

export const RETRY_MIN_MS = 500;
export const RETRY_MAX_MS = 8_000;
/** 与主机 `frame::PING_INTERVAL` / `IDLE_TIMEOUT` 一致 */
export const PING_INTERVAL_MS = 15_000;
export const IDLE_TIMEOUT_MS = 45_000;
export const BYTES_PER_MB = 1024 * 1024;

const SOCKET_OPEN = 1;
const OFFLINE_CODE = "offline";
const TOO_LARGE_CODE = "too_large";

/**
 * idle：还没连过；offline：断线重连中；
 * unpaired / revoked / host-closed：主机明确关闭，不再重连。
 */
export type WebTransportState = "idle" | "connecting" | "online" | "offline" | "unpaired" | "revoked" | "host-closed";
export type WebTransportEnd = Extract<WebTransportState, "unpaired" | "revoked" | "host-closed">;

const CLOSE_ENDS: Record<number, WebTransportEnd> = {
  [CLOSE_UNPAIRED]: "unpaired",
  [CLOSE_REVOKED]: "revoked",
  [CLOSE_HOST_DISABLED]: "host-closed",
};

type InboundFrame =
  | { t: "res"; id: number; ok: boolean; data?: unknown; error?: RemoteError }
  | { t: "evt"; event: string; payload?: unknown }
  | { t: "ping" }
  | { t: "pong" };

type Pending = { resolve: (value: unknown) => void; reject: (error: RemoteError) => void };

type SocketLike = Pick<WebSocket, "readyState" | "send" | "close"> & {
  onopen: ((event: Event) => void) | null;
  onclose: ((event: CloseEvent) => void) | null;
  onmessage: ((event: MessageEvent) => void) | null;
  onerror: ((event: Event) => void) | null;
};

export type WebTransportOptions = {
  url?: () => string;
  createSocket?: (url: string) => SocketLike;
  /** 主机明确关闭连接（未配对、被移除、关闭网页访问）时回调一次 */
  onEnd?: (end: WebTransportEnd) => void;
};

export interface WebTransport extends RemoteTransport {
  readonly state: Readonly<ShallowRef<WebTransportState>>;
  /** 发起连接；首次尝试有结果（连上或断开）时 resolve，之后自动重连 */
  connect(): Promise<boolean>;
  /** 本端主动断开，不再重连 */
  close(): void;
  setOnEnd(handler: (end: WebTransportEnd) => void): void;
}

function defaultUrl() {
  const scheme = location.protocol === "https:" ? "wss" : "ws";
  return `${scheme}://${location.host}${WEB_SOCKET_PATH}`;
}

function offlineError(): RemoteError {
  return { code: OFFLINE_CODE, message: t("web.conn.offline") };
}

function parseFrame(raw: unknown): InboundFrame | null {
  if (typeof raw !== "string") return null;
  try {
    const frame = JSON.parse(raw) as InboundFrame | null;
    return typeof frame?.t === "string" ? frame : null;
  } catch {
    return null;
  }
}

export function retryDelay(attempt: number) {
  return Math.min(RETRY_MIN_MS * 2 ** attempt, RETRY_MAX_MS);
}

export function createWebTransport(options: WebTransportOptions = {}): WebTransport {
  const state = shallowRef<WebTransportState>("idle");
  const handlers = new Map<string, Set<(payload: unknown) => void>>();
  const pending = new Map<number, Pending>();
  let socket: SocketLike | null = null;
  let nextId = 1;
  let attempt = 0;
  let everOnline = false;
  let stopped = false;
  let retryTimer: ReturnType<typeof setTimeout> | undefined;
  let pingTimer: ReturnType<typeof setInterval> | undefined;
  let lastReceived = 0;
  let firstSettle: ((online: boolean) => void) | null = null;
  let firstAttempt: Promise<boolean> | null = null;
  let wakeInstalled = false;
  let onEnd = options.onEnd;

  function emit(name: string, payload: unknown) {
    handlers.get(name)?.forEach((handler) => {
      try {
        handler(payload);
      } catch (error) {
        console.error("[web-transport] event handler", name, error);
      }
    });
  }

  function settleFirst(online: boolean) {
    firstSettle?.(online);
    firstSettle = null;
  }

  function failPending() {
    const waiting = [...pending.values()];
    pending.clear();
    waiting.forEach((item) => item.reject(offlineError()));
  }

  function stopPing() {
    clearInterval(pingTimer);
    pingTimer = undefined;
  }

  function send(frame: unknown) {
    if (socket?.readyState === SOCKET_OPEN) socket.send(JSON.stringify(frame));
  }

  function startPing() {
    stopPing();
    lastReceived = Date.now();
    pingTimer = setInterval(() => {
      if (Date.now() - lastReceived >= IDLE_TIMEOUT_MS) {
        dropSocket();
        return;
      }
      send({ t: "ping" });
    }, PING_INTERVAL_MS);
  }

  function handleFrame(frame: InboundFrame) {
    if (frame.t === "ping") {
      send({ t: "pong" });
      return;
    }
    if (frame.t === "evt") {
      if (typeof frame.event === "string") emit(frame.event, frame.payload);
      return;
    }
    if (frame.t !== "res") return;
    const waiter = pending.get(frame.id);
    if (!waiter) return;
    pending.delete(frame.id);
    if (frame.ok) waiter.resolve(frame.data ?? null);
    else waiter.reject(frame.error ?? { code: "internal", message: "remote error" });
  }

  function scheduleRetry() {
    clearTimeout(retryTimer);
    retryTimer = setTimeout(open, retryDelay(attempt));
    attempt += 1;
  }

  function onSocketClosed(code: number) {
    socket = null;
    stopPing();
    failPending();
    settleFirst(false);
    const end = CLOSE_ENDS[code];
    if (end) {
      stopped = true;
      clearTimeout(retryTimer);
      state.value = end;
      onEnd?.(end);
      return;
    }
    if (stopped) return;
    state.value = "offline";
    scheduleRetry();
  }

  /** 心跳超时等本端判定的断线：丢掉旧连接，按普通断线重连 */
  function dropSocket() {
    const current = socket;
    if (!current) return;
    detach(current);
    current.close();
    onSocketClosed(0);
  }

  function detach(target: SocketLike) {
    target.onopen = null;
    target.onclose = null;
    target.onmessage = null;
    target.onerror = null;
  }

  function open() {
    if (stopped || socket) return;
    clearTimeout(retryTimer);
    retryTimer = undefined;
    state.value = "connecting";
    const createSocket = options.createSocket ?? ((url: string) => new WebSocket(url) as SocketLike);
    const current = createSocket((options.url ?? defaultUrl)());
    socket = current;
    current.onopen = () => {
      const reconnected = everOnline;
      attempt = 0;
      everOnline = true;
      state.value = "online";
      startPing();
      settleFirst(true);
      if (reconnected) emit(RECONNECTED_EVENT, null);
    };
    current.onmessage = (event) => {
      lastReceived = Date.now();
      const frame = parseFrame(event.data);
      if (frame) handleFrame(frame);
    };
    current.onclose = (event) => {
      detach(current);
      onSocketClosed(event.code);
    };
  }

  /** 回到前台或网络恢复时不等退避，立刻重连 */
  function wake() {
    if (stopped || socket || state.value !== "offline") return;
    attempt = 0;
    open();
  }

  function installWake() {
    if (wakeInstalled || typeof document === "undefined") return;
    wakeInstalled = true;
    document.addEventListener("visibilitychange", () => {
      if (document.visibilityState === "visible") wake();
    });
    window.addEventListener("online", wake);
  }

  return {
    state,
    connect() {
      installWake();
      firstAttempt ??= new Promise<boolean>((resolve) => {
        firstSettle = resolve;
        open();
      });
      return firstAttempt;
    },
    close() {
      stopped = true;
      clearTimeout(retryTimer);
      const current = socket;
      if (current) {
        detach(current);
        current.close();
      }
      socket = null;
      stopPing();
      failPending();
      settleFirst(false);
      state.value = "offline";
    },
    setOnEnd(handler) {
      onEnd = handler;
    },
    call<T>(cmd: string, args: Record<string, unknown>, approval?: string): Promise<T> {
      if (socket?.readyState !== SOCKET_OPEN || state.value !== "online") return Promise.reject(offlineError());
      const id = nextId;
      nextId += 1;
      const text = JSON.stringify({ t: "req", id, cmd, args: args ?? {}, ...(approval ? { approval } : {}) });
      if (text.length > MAX_FRAME_BYTES) {
        return Promise.reject({ code: TOO_LARGE_CODE, message: t("web.frameTooLarge", { size: MAX_FRAME_BYTES / BYTES_PER_MB }) });
      }
      return new Promise<T>((resolve, reject) => {
        pending.set(id, { resolve: resolve as (value: unknown) => void, reject });
        socket?.send(text);
      });
    },
    onEvent(name, handler) {
      const set = handlers.get(name) ?? new Set();
      set.add(handler);
      handlers.set(name, set);
      return () => set.delete(handler);
    },
  };
}

/** 网页设备唯一的主机连接 */
export const webTransport = createWebTransport();
