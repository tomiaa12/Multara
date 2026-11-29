/**
 * 长按：触屏上打开操作菜单、启动拖拽等。
 *
 * - useLongPress(el, handler)：el 上按住不动满 LONG_PRESS_DELAY_MS 触发；手指移动超过
 *   LONG_PRESS_MOVE_TOLERANCE_PX、抬起、被系统取消（开始滚动）、第二根手指落下都取消。
 *   只响应触屏 / 触控笔，鼠标右键走原生 contextmenu。触发后吞掉紧接着补发的那一次 click。
 * - installLongPressContextMenu()：在 document 上委托，data-touch 时长按派发一个合成的
 *   contextmenu 事件。已有 @contextmenu 的行 / 卡片无需任何改动就能长按弹出菜单，
 *   长按与右键进的是同一个打开函数。
 */

export const LONG_PRESS_DELAY_MS = 500;
export const LONG_PRESS_MOVE_TOLERANCE_PX = 10;
/** 长按触发后，忽略补发 click 的时间窗口 */
export const LONG_PRESS_CLICK_GUARD_MS = 600;
/** 触发合成 contextmenu 后，吞掉浏览器自己随后补发的那一次（安卓 Chrome 长按会原生触发）的窗口 */
export const NATIVE_CONTEXTMENU_GUARD_MS = 1000;

/** 这些区域长按有自己的含义（选词、编辑器菜单、终端选择），不接管 */
const NO_LONG_PRESS_SELECTOR = "input, textarea, select, [contenteditable], .monaco-editor, .xterm, [data-no-longpress]";
const TOUCH_POINTERS = new Set(["touch", "pen"]);

export type LongPressOptions = {
  delay?: number;
  tolerance?: number;
  /** 返回 false 时这次按下不计时 */
  filter?: (event: PointerEvent) => boolean;
};

export function useLongPress(
  el: HTMLElement | Document,
  handler: (event: PointerEvent) => void,
  { delay = LONG_PRESS_DELAY_MS, tolerance = LONG_PRESS_MOVE_TOLERANCE_PX, filter }: LongPressOptions = {},
) {
  let timer = 0;
  let pressed: PointerEvent | null = null;
  let guardTimer = 0;

  function swallowClick(event: Event) {
    event.preventDefault();
    event.stopPropagation();
    releaseClickGuard();
  }

  function releaseClickGuard() {
    window.clearTimeout(guardTimer);
    el.removeEventListener("click", swallowClick, true);
  }

  function cancel() {
    window.clearTimeout(timer);
    timer = 0;
    pressed = null;
  }

  function onPointerDown(event: PointerEvent) {
    releaseClickGuard();
    if (pressed) {
      // 第二根手指：多指手势，不是长按
      cancel();
      return;
    }
    if (!TOUCH_POINTERS.has(event.pointerType) || !event.isPrimary || filter?.(event) === false) return;
    pressed = event;
    timer = window.setTimeout(() => {
      const start = pressed;
      cancel();
      if (!start) return;
      el.addEventListener("click", swallowClick, true);
      guardTimer = window.setTimeout(releaseClickGuard, LONG_PRESS_CLICK_GUARD_MS);
      handler(start);
    }, delay);
  }

  function onPointerMove(event: PointerEvent) {
    if (!pressed || event.pointerId !== pressed.pointerId) return;
    if (Math.hypot(event.clientX - pressed.clientX, event.clientY - pressed.clientY) > tolerance) cancel();
  }

  function onPointerEnd(event: PointerEvent) {
    if (pressed && event.pointerId === pressed.pointerId) cancel();
  }

  el.addEventListener("pointerdown", onPointerDown as EventListener);
  el.addEventListener("pointermove", onPointerMove as EventListener);
  el.addEventListener("pointerup", onPointerEnd as EventListener);
  el.addEventListener("pointercancel", onPointerEnd as EventListener);

  return () => {
    cancel();
    releaseClickGuard();
    el.removeEventListener("pointerdown", onPointerDown as EventListener);
    el.removeEventListener("pointermove", onPointerMove as EventListener);
    el.removeEventListener("pointerup", onPointerEnd as EventListener);
    el.removeEventListener("pointercancel", onPointerEnd as EventListener);
  };
}

let uninstallContextMenu: (() => void) | null = null;

/** 全局安装一次；重复调用无副作用，返回卸载函数（测试用） */
export function installLongPressContextMenu(doc: Document = document) {
  if (uninstallContextMenu) return uninstallContextMenu;

  let lastContextMenuAt = Number.NEGATIVE_INFINITY;
  let lastFiredAt = Number.NEGATIVE_INFINITY;
  const onContextMenu = (event: MouseEvent) => {
    lastContextMenuAt = event.timeStamp;
    // 合成事件之后浏览器自己又补发一次：吞掉，免得菜单打开两次
    if (event.isTrusted && event.timeStamp - lastFiredAt < NATIVE_CONTEXTMENU_GUARD_MS) {
      event.preventDefault();
      event.stopImmediatePropagation();
    }
  };
  doc.addEventListener("contextmenu", onContextMenu as EventListener, true);

  const stopLongPress = useLongPress(
    doc,
    (press) => {
      // 按下期间浏览器已原生触发过 contextmenu（安卓 Chrome），不再重复
      if (lastContextMenuAt >= press.timeStamp) return;
      lastFiredAt = performance.now();
      press.target?.dispatchEvent(
        new MouseEvent("contextmenu", {
          bubbles: true,
          cancelable: true,
          view: doc.defaultView,
          button: 2,
          clientX: press.clientX,
          clientY: press.clientY,
        }),
      );
    },
    {
      filter: (event) =>
        doc.documentElement.hasAttribute("data-touch")
        && !(event.target as Element | null)?.closest?.(NO_LONG_PRESS_SELECTOR),
    },
  );

  uninstallContextMenu = () => {
    stopLongPress();
    doc.removeEventListener("contextmenu", onContextMenu as EventListener, true);
    uninstallContextMenu = null;
  };
  return uninstallContextMenu;
}
