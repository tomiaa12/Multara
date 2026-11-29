// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { LONG_PRESS_DELAY_MS, LONG_PRESS_MOVE_TOLERANCE_PX } from "../ui/long-press";
import {
  beginTaskCardDrag,
  cancelTaskCardDrag,
  dropBeforeId,
  edgeScrollSpeed,
  TASK_DRAG_START_DISTANCE,
  type TaskCardDragOptions,
} from "./task-card-drag";

const cards = [
  { id: "a", top: 0, height: 100 },
  { id: "b", top: 110, height: 100 },
  { id: "c", top: 220, height: 100 },
];

describe("dropBeforeId", () => {
  it("按卡片中线决定插入位置", () => {
    expect(dropBeforeId(cards, 10, "x")).toBe("a");
    expect(dropBeforeId(cards, 60, "x")).toBe("b");
    expect(dropBeforeId(cards, 200, "x")).toBe("c");
    expect(dropBeforeId(cards, 300, "x")).toBe("");
  });

  it("跳过被拖的卡片", () => {
    expect(dropBeforeId(cards, 140, "b")).toBe("c");
    expect(dropBeforeId(cards, 40, "a")).toBe("b");
  });

  it("空列落在列尾", () => {
    expect(dropBeforeId([], 50, "x")).toBe("");
  });
});

describe("edgeScrollSpeed", () => {
  it("中间不滚，贴边越近越快", () => {
    expect(edgeScrollSpeed(500, 0, 1000)).toBe(0);
    expect(edgeScrollSpeed(30, 0, 1000)).toBeLessThan(0);
    expect(edgeScrollSpeed(0, 0, 1000)).toBeLessThan(edgeScrollSpeed(30, 0, 1000));
    expect(edgeScrollSpeed(990, 0, 1000)).toBeGreaterThan(0);
  });

  it("区域太小不滚", () => {
    expect(edgeScrollSpeed(10, 0, 80)).toBe(0);
  });
});

describe("beginTaskCardDrag 延迟启动", () => {
  let card: HTMLElement;

  function pointer(type: string, x = 0, y = 0) {
    return new PointerEvent(type, { bubbles: true, cancelable: true, pointerId: 1, pointerType: "touch", isPrimary: true, clientX: x, clientY: y });
  }

  function press(options?: TaskCardDragOptions) {
    const handlers = { onStart: vi.fn(), onOver: vi.fn(), onDrop: vi.fn(), onCancel: vi.fn() };
    const accepted: boolean[] = [];
    card.addEventListener("pointerdown", (event) => {
      accepted.push(beginTaskCardDrag(event, "a", null, handlers, options));
    }, { once: true });
    card.dispatchEvent(pointer("pointerdown"));
    return { handlers, accepted };
  }

  beforeEach(() => {
    vi.useFakeTimers();
    card = document.createElement("article");
    card.setPointerCapture = vi.fn();
    card.releasePointerCapture = vi.fn();
    card.hasPointerCapture = vi.fn(() => false);
    document.body.appendChild(card);
  });

  afterEach(() => {
    cancelTaskCardDrag();
    card.remove();
    vi.useRealTimers();
  });

  it("按住不动满时长才开始拖，之前不抓指针", () => {
    const { handlers, accepted } = press({ startDelayMs: LONG_PRESS_DELAY_MS });
    expect(accepted).toEqual([true]);
    expect(card.setPointerCapture).not.toHaveBeenCalled();
    vi.advanceTimersByTime(LONG_PRESS_DELAY_MS - 1);
    expect(handlers.onStart).not.toHaveBeenCalled();
    vi.advanceTimersByTime(1);
    expect(handlers.onStart).toHaveBeenCalledTimes(1);
    expect(card.setPointerCapture).toHaveBeenCalledWith(1);
  });

  it("到时前手指移动超过容差视为滚动，放弃这次拖动", () => {
    const { handlers } = press({ startDelayMs: LONG_PRESS_DELAY_MS });
    card.dispatchEvent(pointer("pointermove", LONG_PRESS_MOVE_TOLERANCE_PX + 1, 0));
    vi.advanceTimersByTime(LONG_PRESS_DELAY_MS);
    card.dispatchEvent(pointer("pointerup", LONG_PRESS_MOVE_TOLERANCE_PX + 1, 0));
    expect(handlers.onStart).not.toHaveBeenCalled();
    expect(handlers.onDrop).not.toHaveBeenCalled();
    // 会话已释放，下一次按下能重新接管
    expect(press({ startDelayMs: LONG_PRESS_DELAY_MS }).accepted).toEqual([true]);
  });

  it("到时前抬起是普通点击，不开始拖", () => {
    const { handlers } = press({ startDelayMs: LONG_PRESS_DELAY_MS });
    card.dispatchEvent(pointer("pointerup"));
    vi.advanceTimersByTime(LONG_PRESS_DELAY_MS);
    expect(handlers.onStart).not.toHaveBeenCalled();
    expect(handlers.onDrop).not.toHaveBeenCalled();
  });

  it("开始拖动后阻止触摸滚动", () => {
    press({ startDelayMs: LONG_PRESS_DELAY_MS });
    vi.advanceTimersByTime(LONG_PRESS_DELAY_MS);
    const move = new Event("touchmove", { cancelable: true });
    window.dispatchEvent(move);
    expect(move.defaultPrevented).toBe(true);
  });

  it("不传延迟时移动超过阈值立即开始", () => {
    const { handlers } = press();
    expect(card.setPointerCapture).toHaveBeenCalledWith(1);
    card.dispatchEvent(pointer("pointermove", TASK_DRAG_START_DISTANCE, 0));
    expect(handlers.onStart).toHaveBeenCalledTimes(1);
  });
});
