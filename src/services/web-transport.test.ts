// @vitest-environment node
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  CLOSE_HOST_DISABLED,
  CLOSE_REVOKED,
  CLOSE_UNPAIRED,
  createWebTransport,
  IDLE_TIMEOUT_MS,
  PING_INTERVAL_MS,
  RECONNECTED_EVENT,
  retryDelay,
  RETRY_MAX_MS,
  RETRY_MIN_MS,
} from "./web-transport";

const OPEN = 1;
const CLOSED = 3;
const NORMAL_DROP = 1006;

class FakeSocket {
  readyState = 0;
  sent: string[] = [];
  onopen: ((event: Event) => void) | null = null;
  onclose: ((event: CloseEvent) => void) | null = null;
  onmessage: ((event: MessageEvent) => void) | null = null;
  onerror: ((event: Event) => void) | null = null;

  send(text: string) {
    this.sent.push(text);
  }

  close() {
    this.readyState = CLOSED;
  }

  open() {
    this.readyState = OPEN;
    this.onopen?.({} as Event);
  }

  receive(frame: unknown) {
    this.onmessage?.({ data: JSON.stringify(frame) } as MessageEvent);
  }

  drop(code = NORMAL_DROP) {
    this.readyState = CLOSED;
    this.onclose?.({ code } as CloseEvent);
  }

  frames() {
    return this.sent.map((text) => JSON.parse(text));
  }
}

function setup() {
  const sockets: FakeSocket[] = [];
  const onEnd = vi.fn();
  const transport = createWebTransport({
    url: () => "ws://host/__multara/ws",
    createSocket: () => {
      const socket = new FakeSocket();
      sockets.push(socket);
      return socket;
    },
    onEnd,
  });
  return { transport, sockets, onEnd, last: () => sockets[sockets.length - 1] };
}

describe("web-transport", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("retryDelay 指数退避并封顶", () => {
    expect(retryDelay(0)).toBe(RETRY_MIN_MS);
    expect(retryDelay(1)).toBe(RETRY_MIN_MS * 2);
    expect(retryDelay(10)).toBe(RETRY_MAX_MS);
  });

  it("按 id 匹配响应，错误响应 reject", async () => {
    const { transport, last } = setup();
    const connected = transport.connect();
    last().open();
    expect(await connected).toBe(true);
    expect(transport.state.value).toBe("online");

    const first = transport.call("a.cmd", { x: 1 });
    const second = transport.call("b.cmd", {}, "approval-1");
    const [req1, req2] = last().frames();
    expect(req1).toMatchObject({ t: "req", cmd: "a.cmd", args: { x: 1 } });
    expect(req2).toMatchObject({ t: "req", cmd: "b.cmd", approval: "approval-1" });

    last().receive({ t: "res", id: req2.id, ok: false, error: { code: "denied", message: "no" } });
    last().receive({ t: "res", id: req1.id, ok: true, data: { y: 2 } });
    await expect(first).resolves.toEqual({ y: 2 });
    await expect(second).rejects.toMatchObject({ code: "denied" });
  });

  it("事件分发与退订", () => {
    const { transport, last } = setup();
    void transport.connect();
    last().open();
    const handler = vi.fn();
    const off = transport.onEvent("run-update", handler);
    last().receive({ t: "evt", event: "run-update", payload: { id: 1 } });
    off();
    last().receive({ t: "evt", event: "run-update", payload: { id: 2 } });
    expect(handler).toHaveBeenCalledTimes(1);
    expect(handler).toHaveBeenCalledWith({ id: 1 });
  });

  it("断线时立即失败，不排队；在途请求一并失败", async () => {
    const { transport, last } = setup();
    void transport.connect();
    last().open();
    const inflight = transport.call("slow", {});
    last().drop();
    await expect(inflight).rejects.toMatchObject({ code: "offline" });
    await expect(transport.call("later", {})).rejects.toMatchObject({ code: "offline" });
    expect(transport.state.value).toBe("offline");
  });

  it("断线后按退避重连，成功后派发 remote-reconnected", () => {
    const { transport, sockets, last } = setup();
    void transport.connect();
    last().open();
    const reconnected = vi.fn();
    transport.onEvent(RECONNECTED_EVENT, reconnected);

    last().drop();
    expect(sockets).toHaveLength(1);
    vi.advanceTimersByTime(RETRY_MIN_MS);
    expect(sockets).toHaveLength(2);
    last().drop();
    vi.advanceTimersByTime(RETRY_MIN_MS);
    expect(sockets).toHaveLength(2);
    vi.advanceTimersByTime(RETRY_MIN_MS);
    expect(sockets).toHaveLength(3);

    last().open();
    expect(reconnected).toHaveBeenCalledTimes(1);
    expect(transport.state.value).toBe("online");
  });

  it("回复主机 ping；心跳超时后断开重连", () => {
    const { transport, sockets, last } = setup();
    void transport.connect();
    last().open();
    last().receive({ t: "ping" });
    expect(last().frames()).toContainEqual({ t: "pong" });

    vi.advanceTimersByTime(PING_INTERVAL_MS);
    expect(last().frames()).toContainEqual({ t: "ping" });

    vi.advanceTimersByTime(IDLE_TIMEOUT_MS - PING_INTERVAL_MS);
    expect(transport.state.value).toBe("offline");
    expect(sockets).toHaveLength(1);
    vi.advanceTimersByTime(RETRY_MIN_MS);
    expect(sockets).toHaveLength(2);
  });

  it.each([
    [CLOSE_UNPAIRED, "unpaired"],
    [CLOSE_REVOKED, "revoked"],
    [CLOSE_HOST_DISABLED, "host-closed"],
  ])("关闭码 %i 停止重连并回调 %s", (code, end) => {
    const { transport, sockets, onEnd, last } = setup();
    void transport.connect();
    last().open();
    last().drop(code);
    expect(transport.state.value).toBe(end);
    expect(onEnd).toHaveBeenCalledWith(end);
    vi.advanceTimersByTime(RETRY_MAX_MS * 2);
    expect(sockets).toHaveLength(1);
  });

  it("首次连接失败时 connect 返回 false 并进入重连", async () => {
    const { transport, sockets, last } = setup();
    const connected = transport.connect();
    last().drop();
    expect(await connected).toBe(false);
    vi.advanceTimersByTime(RETRY_MIN_MS);
    expect(sockets).toHaveLength(2);
  });
});
