// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  installLongPressContextMenu,
  LONG_PRESS_CLICK_GUARD_MS,
  LONG_PRESS_DELAY_MS,
  LONG_PRESS_MOVE_TOLERANCE_PX,
  useLongPress,
} from "./long-press";

function pointer(type: string, init: PointerEventInit = {}) {
  return new PointerEvent(type, { bubbles: true, cancelable: true, pointerId: 1, pointerType: "touch", isPrimary: true, ...init });
}

let el: HTMLElement;
let stops: Array<() => void> = [];

beforeEach(() => {
  vi.useFakeTimers();
  el = document.createElement("div");
  document.body.appendChild(el);
});

afterEach(() => {
  stops.forEach((stop) => stop());
  stops = [];
  el.remove();
  vi.useRealTimers();
  document.documentElement.removeAttribute("data-touch");
});

function bind(handler = vi.fn(), options?: Parameters<typeof useLongPress>[2]) {
  stops.push(useLongPress(el, handler, options));
  return handler;
}

describe("useLongPress", () => {
  it("按住不动满 500ms 触发，带按下时的坐标", () => {
    const handler = bind();
    el.dispatchEvent(pointer("pointerdown", { clientX: 30, clientY: 40 }));
    vi.advanceTimersByTime(LONG_PRESS_DELAY_MS - 1);
    expect(handler).not.toHaveBeenCalled();
    vi.advanceTimersByTime(1);
    expect(handler).toHaveBeenCalledTimes(1);
    expect(handler.mock.calls[0][0]).toMatchObject({ clientX: 30, clientY: 40 });
  });

  it("没到时间抬起不触发", () => {
    const handler = bind();
    el.dispatchEvent(pointer("pointerdown"));
    vi.advanceTimersByTime(LONG_PRESS_DELAY_MS - 100);
    el.dispatchEvent(pointer("pointerup"));
    vi.advanceTimersByTime(LONG_PRESS_DELAY_MS);
    expect(handler).not.toHaveBeenCalled();
  });

  it("移动超过 10px 取消，不超过则仍触发", () => {
    const handler = bind();
    el.dispatchEvent(pointer("pointerdown", { clientX: 100, clientY: 100 }));
    el.dispatchEvent(pointer("pointermove", { clientX: 100 + LONG_PRESS_MOVE_TOLERANCE_PX, clientY: 100 }));
    vi.advanceTimersByTime(LONG_PRESS_DELAY_MS);
    expect(handler).toHaveBeenCalledTimes(1);

    el.dispatchEvent(pointer("pointerdown", { clientX: 100, clientY: 100 }));
    el.dispatchEvent(pointer("pointermove", { clientX: 100, clientY: 100 + LONG_PRESS_MOVE_TOLERANCE_PX + 1 }));
    vi.advanceTimersByTime(LONG_PRESS_DELAY_MS);
    expect(handler).toHaveBeenCalledTimes(1);
  });

  it("系统取消（开始滚动）或第二根手指落下时取消", () => {
    const handler = bind();
    el.dispatchEvent(pointer("pointerdown"));
    el.dispatchEvent(pointer("pointercancel"));
    vi.advanceTimersByTime(LONG_PRESS_DELAY_MS);
    expect(handler).not.toHaveBeenCalled();

    el.dispatchEvent(pointer("pointerdown"));
    el.dispatchEvent(pointer("pointerdown", { pointerId: 2, isPrimary: false }));
    vi.advanceTimersByTime(LONG_PRESS_DELAY_MS);
    expect(handler).not.toHaveBeenCalled();
  });

  it("鼠标按下不算长按；filter 返回 false 时不计时", () => {
    const handler = bind(vi.fn(), { filter: () => false });
    el.dispatchEvent(pointer("pointerdown"));
    vi.advanceTimersByTime(LONG_PRESS_DELAY_MS);
    expect(handler).not.toHaveBeenCalled();

    const mouse = bind();
    el.dispatchEvent(pointer("pointerdown", { pointerType: "mouse" }));
    vi.advanceTimersByTime(LONG_PRESS_DELAY_MS);
    expect(mouse).not.toHaveBeenCalled();
  });

  it("触发后吞掉补发的 click，窗口过后恢复", () => {
    bind();
    const onClick = vi.fn();
    el.addEventListener("click", onClick);

    el.dispatchEvent(pointer("pointerdown"));
    vi.advanceTimersByTime(LONG_PRESS_DELAY_MS);
    el.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true }));
    expect(onClick).not.toHaveBeenCalled();

    vi.advanceTimersByTime(LONG_PRESS_CLICK_GUARD_MS);
    el.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true }));
    expect(onClick).toHaveBeenCalledTimes(1);
  });

  it("返回的函数解绑监听并取消进行中的计时", () => {
    const handler = vi.fn();
    const stop = useLongPress(el, handler);
    el.dispatchEvent(pointer("pointerdown"));
    stop();
    vi.advanceTimersByTime(LONG_PRESS_DELAY_MS);
    el.dispatchEvent(pointer("pointerdown"));
    vi.advanceTimersByTime(LONG_PRESS_DELAY_MS);
    expect(handler).not.toHaveBeenCalled();
  });
});

describe("installLongPressContextMenu", () => {
  it("data-touch 时长按派发带坐标的 contextmenu，已有的 @contextmenu 处理函数直接复用", () => {
    stops.push(installLongPressContextMenu());
    document.documentElement.setAttribute("data-touch", "");
    const onContextMenu = vi.fn((event: MouseEvent) => event.preventDefault());
    el.addEventListener("contextmenu", onContextMenu);

    el.dispatchEvent(pointer("pointerdown", { clientX: 12, clientY: 34 }));
    vi.advanceTimersByTime(LONG_PRESS_DELAY_MS);

    expect(onContextMenu).toHaveBeenCalledTimes(1);
    expect(onContextMenu.mock.calls[0][0]).toMatchObject({ clientX: 12, clientY: 34 });
  });

  it("非触屏不接管；输入框、编辑器、data-no-longpress 区域不接管", () => {
    stops.push(installLongPressContextMenu());
    const onContextMenu = vi.fn();
    document.addEventListener("contextmenu", onContextMenu);
    stops.push(() => document.removeEventListener("contextmenu", onContextMenu));

    el.dispatchEvent(pointer("pointerdown"));
    vi.advanceTimersByTime(LONG_PRESS_DELAY_MS);
    expect(onContextMenu).not.toHaveBeenCalled();

    document.documentElement.setAttribute("data-touch", "");
    for (const html of ["<input>", "<textarea></textarea>", '<div class="monaco-editor"><span></span></div>', "<div data-no-longpress><b></b></div>"]) {
      el.innerHTML = html;
      const target = el.querySelector("input, textarea, span, b")!;
      target.dispatchEvent(pointer("pointerdown"));
      vi.advanceTimersByTime(LONG_PRESS_DELAY_MS);
    }
    expect(onContextMenu).not.toHaveBeenCalled();
  });

  it("按下期间浏览器已原生触发 contextmenu 时不再重复派发", () => {
    stops.push(installLongPressContextMenu());
    document.documentElement.setAttribute("data-touch", "");
    const onContextMenu = vi.fn();
    el.addEventListener("contextmenu", onContextMenu);

    el.dispatchEvent(pointer("pointerdown"));
    vi.advanceTimersByTime(LONG_PRESS_DELAY_MS - 50);
    el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
    vi.advanceTimersByTime(50);
    expect(onContextMenu).toHaveBeenCalledTimes(1);
  });
});
