// @vitest-environment happy-dom
import { describe, expect, test, vi } from "vitest";
import {
  afterProgrammaticStick,
  listIsAtBottom,
  SMOOTH_SCROLL_FOLLOW_SUPPRESS_MS,
  stickListToBottom,
  stickyUserTurnPushOffsets,
  syncStickyUserTurnPush,
  userTurnCoversAnswer,
} from "./chat-scroll";

describe("listIsAtBottom", () => {
  test("treats absolute bottom as bottom even with short last content", () => {
    const list = document.createElement("div");
    Object.defineProperties(list, {
      scrollHeight: { value: 1000 },
      scrollTop: { value: 950 },
      clientHeight: { value: 40 },
      getBoundingClientRect: { value: () => ({ bottom: 400, top: 0, left: 0, right: 0, width: 0, height: 400 }) },
    });
    const exchange = document.createElement("section");
    exchange.className = "message-exchange";
    const content = document.createElement("div");
    content.getBoundingClientRect = () => ({ bottom: 80, top: 0, left: 0, right: 0, width: 0, height: 80 }) as DOMRect;
    exchange.append(content);
    list.append(exchange);
    expect(listIsAtBottom(list)).toBe(true);
  });

  test("stickListToBottom sets scrollTop to scrollHeight", () => {
    const list = document.createElement("div");
    Object.defineProperty(list, "scrollHeight", { value: 420 });
    list.scrollTop = 0;
    stickListToBottom(list);
    expect(list.scrollTop).toBe(420);
  });
});

describe("stickyUserTurnPushOffsets", () => {
  test("next sticky pushes previous fully above when it reaches the top", () => {
    expect(
      stickyUserTurnPushOffsets(100, [
        { height: 60, top: 100 },
        { height: 20, top: 100 },
      ]),
    ).toEqual([-60, 0]);
  });

  test("partially overlapping next sticky eases previous upward", () => {
    expect(
      stickyUserTurnPushOffsets(100, [
        { height: 60, top: 100 },
        { height: 20, top: 140 },
      ]),
    ).toEqual([-20, 0]);
  });

  test("leaves previous at top while next is still below its height", () => {
    expect(
      stickyUserTurnPushOffsets(100, [
        { height: 60, top: 100 },
        { height: 20, top: 180 },
      ]),
    ).toEqual([0, 0]);
  });
});

function rect(top: number, bottom: number) {
  return () => ({ top, bottom, left: 0, right: 0, width: 0, height: bottom - top }) as DOMRect;
}

describe("userTurnCoversAnswer", () => {
  function turnWithAnswer(answerTop: number) {
    const slot = document.createElement("div");
    slot.className = "message-user-slot";
    const turn = document.createElement("article");
    turn.className = "user-turn";
    turn.getBoundingClientRect = rect(80, 160);
    slot.append(turn);
    const answer = document.createElement("article");
    answer.className = "chat-turn";
    answer.getBoundingClientRect = rect(answerTop, answerTop + 200);
    const exchange = document.createElement("section");
    exchange.append(slot, answer);
    return { turn, answer };
  }

  test("hides the fade while the answer still sits below the sent prompt", () => {
    const { turn } = turnWithAnswer(160);
    expect(userTurnCoversAnswer(turn)).toBe(false);
  });

  test("shows the fade once this send's answer scrolls under the prompt", () => {
    const { turn } = turnWithAnswer(120);
    expect(userTurnCoversAnswer(turn)).toBe(true);
  });

  test("does not treat the next question as this send's answer", () => {
    const slot = document.createElement("div");
    slot.className = "message-user-slot";
    const turn = document.createElement("article");
    turn.className = "user-turn";
    turn.getBoundingClientRect = rect(80, 160);
    slot.append(turn);
    const next = document.createElement("div");
    next.className = "message-user-slot";
    next.getBoundingClientRect = rect(100, 180);
    const exchange = document.createElement("section");
    exchange.append(slot, next);
    expect(userTurnCoversAnswer(turn)).toBe(false);
  });
});

describe("syncStickyUserTurnPush", () => {
  test("toggles the covering class from the answer position", () => {
    const root = document.createElement("div");
    Object.defineProperty(root, "scrollTop", { value: 0 });
    root.getBoundingClientRect = rect(0, 400);
    const slot = document.createElement("div");
    slot.className = "message-user-slot";
    const turn = document.createElement("article");
    turn.className = "user-turn";
    turn.getBoundingClientRect = rect(0, 40);
    slot.append(turn);
    const answer = document.createElement("article");
    answer.getBoundingClientRect = rect(40, 200);
    root.append(slot, answer);
    document.body.append(root);

    syncStickyUserTurnPush(root, true);
    expect(turn.classList.contains("is-covering")).toBe(false);

    answer.getBoundingClientRect = rect(10, 200);
    syncStickyUserTurnPush(root, true);
    expect(turn.classList.contains("is-covering")).toBe(true);

    syncStickyUserTurnPush(root, false);
    expect(turn.classList.contains("is-covering")).toBe(false);
    root.remove();
  });
});

describe("afterProgrammaticStick", () => {
  test("auto releases after two animation frames", async () => {
    const list = document.createElement("div");
    let done = false;
    afterProgrammaticStick(list, "auto", () => {
      done = true;
    });
    expect(done).toBe(false);
    await new Promise<void>((resolve) => requestAnimationFrame(() => requestAnimationFrame(() => resolve())));
    expect(done).toBe(true);
  });

  test("smooth waits for scrollend instead of two frames", async () => {
    const list = document.createElement("div");
    let done = false;
    afterProgrammaticStick(list, "smooth", () => {
      done = true;
    });
    await new Promise<void>((resolve) => requestAnimationFrame(() => requestAnimationFrame(() => resolve())));
    expect(done).toBe(false);
    list.dispatchEvent(new Event("scrollend"));
    expect(done).toBe(true);
  });

  test("smooth falls back after timeout when scrollend is missing", async () => {
    vi.useFakeTimers();
    const list = document.createElement("div");
    let done = false;
    afterProgrammaticStick(list, "smooth", () => {
      done = true;
    });
    expect(done).toBe(false);
    await vi.advanceTimersByTimeAsync(SMOOTH_SCROLL_FOLLOW_SUPPRESS_MS);
    expect(done).toBe(true);
    vi.useRealTimers();
  });
});
