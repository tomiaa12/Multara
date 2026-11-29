/**
 * 尺寸级别的唯一来源。断点只在这里定义；CSS 用 <html> 上的属性选择器：
 *   :root[data-size="compact"]   宽 < 600
 *   :root[data-size="medium"]    600 ≤ 宽 < 840
 *   :root[data-size="expanded"]  840 ≤ 宽 < 1200
 *   :root[data-size="large"]     宽 ≥ 1200
 *   :root[data-short]            高 ≤ 479（手机横屏）
 *   :root[data-touch]            主指针为触屏（pointer: coarse）
 *   :root[data-hover]            支持悬停
 *   :root[data-segments="1|2h|2v"] 折叠屏视口分段
 * 另写 --app-height（触屏下跟随 visualViewport，软键盘弹出时外壳缩到可见区域）。
 * 纯样式变化走 CSS；只有结构要变时才在组件里用 useViewport()。
 */
import { computed, readonly, ref } from "vue";

export const SIZE_CLASS = {
  compact: "compact",
  medium: "medium",
  expanded: "expanded",
  large: "large",
} as const;
export type SizeClass = (typeof SIZE_CLASS)[keyof typeof SIZE_CLASS];

export const MEDIUM_MIN_WIDTH = 600;
export const EXPANDED_MIN_WIDTH = 840;
export const LARGE_MIN_WIDTH = 1200;
export const SHORT_MAX_HEIGHT = 479;

export const SEGMENTS = { single: "1", horizontal: "2h", vertical: "2v" } as const;
export type Segments = (typeof SEGMENTS)[keyof typeof SEGMENTS];

/** 输入框聚焦后等软键盘动画结束再滚到可见位置 */
export const FOCUS_SCROLL_DELAY_MS = 180;
/**
 * visualViewport 比布局视口矮过这个值才当成软键盘弹出。
 * 平时窗口缩放也会让两者差几像素；若每次都写 --app-height，会改 body 高度 → 再触发
 * visualViewport resize → 死循环卡死（Windows 触屏机 / Surface 上尤其明显）。
 */
export const KEYBOARD_INSET_MIN_PX = 80;

const TOUCH_QUERY = "(pointer: coarse)";
const HOVER_QUERY = "(hover: hover)";
const HORIZONTAL_SEGMENTS_QUERY = "(horizontal-viewport-segments: 2)";
const VERTICAL_SEGMENTS_QUERY = "(vertical-viewport-segments: 2)";
const EDITABLE_SELECTOR = "input, textarea, select, [contenteditable='true'], [contenteditable='']";
const APP_HEIGHT_VAR = "--app-height";

export function sizeClassFor(width: number): SizeClass {
  if (width >= LARGE_MIN_WIDTH) return SIZE_CLASS.large;
  if (width >= EXPANDED_MIN_WIDTH) return SIZE_CLASS.expanded;
  if (width >= MEDIUM_MIN_WIDTH) return SIZE_CLASS.medium;
  return SIZE_CLASS.compact;
}

/** 仅在触屏且可见高度明显矮于布局高度时写入；返回要写的值，否则 null 表示清掉 */
export function appHeightFor(touchDevice: boolean, layoutHeight: number, visibleHeight?: number) {
  if (!touchDevice || visibleHeight == null) return null;
  if (layoutHeight - visibleHeight < KEYBOARD_INSET_MIN_PX) return null;
  return `${Math.round(visibleHeight)}px`;
}

const size = ref<SizeClass>(SIZE_CLASS.large);
const short = ref(false);
const touch = ref(false);
const hover = ref(true);
const segments = ref<Segments>(SEGMENTS.single);

let uninstall: (() => void) | null = null;

function matches(win: Window, query: string) {
  return typeof win.matchMedia === "function" && win.matchMedia(query).matches;
}

function readSegments(win: Window): Segments {
  if (matches(win, HORIZONTAL_SEGMENTS_QUERY)) return SEGMENTS.horizontal;
  if (matches(win, VERTICAL_SEGMENTS_QUERY)) return SEGMENTS.vertical;
  return SEGMENTS.single;
}

function toggleAttr(root: HTMLElement, name: string, on: boolean) {
  if (on === root.hasAttribute(name)) return;
  if (on) root.setAttribute(name, "");
  else root.removeAttribute(name);
}

function writeAppHeight(root: HTMLElement, value: string | null) {
  if (value) {
    if (root.style.getPropertyValue(APP_HEIGHT_VAR) !== value) root.style.setProperty(APP_HEIGHT_VAR, value);
    return;
  }
  if (root.style.getPropertyValue(APP_HEIGHT_VAR)) root.style.removeProperty(APP_HEIGHT_VAR);
}

function applyState(win: Window) {
  const nextSize = sizeClassFor(win.innerWidth);
  const nextShort = win.innerHeight <= SHORT_MAX_HEIGHT;
  const nextTouch = matches(win, TOUCH_QUERY);
  const nextHover = matches(win, HOVER_QUERY);
  const nextSegments = readSegments(win);

  if (size.value !== nextSize) size.value = nextSize;
  if (short.value !== nextShort) short.value = nextShort;
  if (touch.value !== nextTouch) touch.value = nextTouch;
  if (hover.value !== nextHover) hover.value = nextHover;
  if (segments.value !== nextSegments) segments.value = nextSegments;

  const root = win.document.documentElement;
  if (root.dataset.size !== nextSize) root.dataset.size = nextSize;
  if (root.dataset.segments !== nextSegments) root.dataset.segments = nextSegments;
  toggleAttr(root, "data-short", nextShort);
  toggleAttr(root, "data-touch", nextTouch);
  toggleAttr(root, "data-hover", nextHover);

  writeAppHeight(root, appHeightFor(nextTouch, win.innerHeight, win.visualViewport?.height));
}

/** main.ts 挂载 App 之前同步调用一次，首帧就是正确布局；重复调用无副作用 */
export function installViewport(win: Window = window): () => void {
  if (uninstall) return uninstall;
  applyState(win);

  let frame = 0;
  // 折叠屏开合同一帧内会连续触发多次，合并到下一帧，避免出现中间级别
  const schedule = () => {
    if (frame) return;
    frame = win.requestAnimationFrame(() => {
      frame = 0;
      applyState(win);
    });
  };

  const queries = [TOUCH_QUERY, HOVER_QUERY, HORIZONTAL_SEGMENTS_QUERY, VERTICAL_SEGMENTS_QUERY]
    .filter(() => typeof win.matchMedia === "function")
    .map((query) => win.matchMedia(query));
  queries.forEach((query) => query.addEventListener?.("change", schedule));
  win.addEventListener("resize", schedule);
  // visualViewport 只在触屏时听：桌面拖窗口也会狂触发，再配合写 --app-height 容易卡死
  const viewport = win.visualViewport;
  const onViewport = () => {
    if (touch.value) schedule();
  };
  viewport?.addEventListener("resize", onViewport);
  viewport?.addEventListener("scroll", onViewport);

  let focusTimer = 0;
  const onFocusIn = (event: FocusEvent) => {
    if (!touch.value) return;
    const target = event.target;
    if (!(target instanceof HTMLElement) || !target.matches(EDITABLE_SELECTOR)) return;
    win.clearTimeout(focusTimer);
    focusTimer = win.setTimeout(() => target.scrollIntoView?.({ block: "nearest" }), FOCUS_SCROLL_DELAY_MS);
  };
  win.document.addEventListener("focusin", onFocusIn);

  uninstall = () => {
    queries.forEach((query) => query.removeEventListener?.("change", schedule));
    win.removeEventListener("resize", schedule);
    viewport?.removeEventListener("resize", onViewport);
    viewport?.removeEventListener("scroll", onViewport);
    win.document.removeEventListener("focusin", onFocusIn);
    win.cancelAnimationFrame(frame);
    win.clearTimeout(focusTimer);
    uninstall = null;
  };
  return uninstall;
}

/** 组件里读当前级别；只在结构需要变化时使用 */
export function useViewport() {
  return {
    size: readonly(size),
    short: readonly(short),
    touch: readonly(touch),
    hover: readonly(hover),
    segments: readonly(segments),
    isCompact: computed(() => size.value === SIZE_CLASS.compact),
    /** compact / medium：工作台单视图、列表详情单栏等 */
    isNarrow: computed(() => size.value === SIZE_CLASS.compact || size.value === SIZE_CLASS.medium),
    isDualSegment: computed(() => segments.value !== SEGMENTS.single),
  };
}
