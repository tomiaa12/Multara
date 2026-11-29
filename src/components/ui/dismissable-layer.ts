/**
 * 浮层统一关闭：点击层外，或窗口失焦 / 页面隐藏时调用 onDismiss；
 * 触屏 / 紧凑级别下还接管系统返回键（见 pushBackEntry）。
 * 被 UiSelect、TagPicker、ContextMenu、建议菜单等 Teleport 浮层复用。
 */
import { SIZE_CLASS } from "../../ui/viewport";

export type DismissableLayerOptions = {
  /** 点击落在这些根节点内不算「外部」 */
  contains: (target: Node) => boolean;
  onDismiss: () => void;
  /** 默认 true：监听 pointerdown 捕获 */
  outsidePointer?: boolean;
  /** 默认 true：窗口 blur / 页面 hidden */
  loseFocus?: boolean;
  /** 默认 false：系统返回键关闭（仅 data-touch / compact 下有返回记录） */
  closeOnBack?: boolean;
};

export function bindDismissableLayer({
  contains,
  onDismiss,
  outsidePointer = true,
  loseFocus = true,
  closeOnBack = false,
}: DismissableLayerOptions) {
  function onPointerDown(event: PointerEvent) {
    const target = event.target;
    if (!(target instanceof Node) || contains(target)) return;
    onDismiss();
  }

  function onWindowBlur() {
    onDismiss();
  }

  function onVisibilityChange() {
    if (document.visibilityState === "hidden") onDismiss();
  }

  if (outsidePointer) document.addEventListener("pointerdown", onPointerDown, true);
  if (loseFocus) {
    window.addEventListener("blur", onWindowBlur);
    document.addEventListener("visibilitychange", onVisibilityChange);
  }
  const releaseBack = closeOnBack ? pushBackEntry(onDismiss) : undefined;

  return () => {
    if (outsidePointer) document.removeEventListener("pointerdown", onPointerDown, true);
    if (loseFocus) {
      window.removeEventListener("blur", onWindowBlur);
      document.removeEventListener("visibilitychange", onVisibilityChange);
    }
    releaseBack?.();
  };
}

/* ── 系统返回 ──────────────────────────────────────────────────
 * 浮层 / 单栏详情等「再按返回应先退回上一层」的界面，打开时推一条空 history 记录，
 * 系统返回（安卓返回键、iOS 边缘手势、浏览器后退）弹掉它并回调 onBack，页面不会被离开。
 *
 * 记录只带 state、不带 URL，hash 不变；popstate 在捕获阶段拦下，vue-router 不会收到，
 * 所以不会触发导航守卫和 afterEach。每个入口一条记录，按栈顺序弹出。
 */
const BACK_STATE_KEY = "multaraLayer";

type BackEntry = {
  onBack: () => void;
  /** 已主动关闭但记录不在栈顶（上层还开着），记录留着，等上层关闭时一并跳过 */
  released: boolean;
  /** 推入时的地址；路由已被换掉（replace）时不能再 back */
  href: string;
};

const backStack: BackEntry[] = [];
/** 自己发起的 history.go 会触发 popstate，计数后忽略 */
let ignoredPops = 0;

/** 只在触屏或紧凑级别启用，桌面不推记录 */
export function backEntriesEnabled() {
  const root = document.documentElement;
  return root.hasAttribute("data-touch") || root.dataset.size === SIZE_CLASS.compact;
}

function isLayerState(state: unknown) {
  return Boolean((state as Record<string, unknown> | null)?.[BACK_STATE_KEY]);
}

function goBack(steps: number) {
  ignoredPops += 1;
  history.go(-steps);
}

/** 弹出栈顶后，紧挨着的已释放入口留下的记录也要一起退掉；返回要退的总步数 */
function popTop() {
  backStack.pop();
  let steps = 1;
  while (backStack.at(-1)?.released) {
    backStack.pop();
    steps += 1;
  }
  return steps;
}

function release(entry: BackEntry) {
  if (!backStack.includes(entry)) return;
  if (backStack.at(-1) !== entry) {
    entry.released = true;
    return;
  }
  const steps = popTop();
  // 栈顶记录仍是自己推的才退；期间路由已跳走则留下，由 popstate 的「失效记录」分支跳过
  if (isLayerState(history.state) && location.href === entry.href) goBack(steps);
}

function onPopState(event: PopStateEvent) {
  if (ignoredPops > 0) {
    ignoredPops -= 1;
    event.stopImmediatePropagation();
    return;
  }
  if (!backStack.length) {
    // 落到没有入口的自家记录（前进键、路由跳走后再后退）：拦下并继续退，不计入忽略——
    // 再退一步落到的是真实路由记录，要让 vue-router 收到这次 popstate 完成导航
    if (!isLayerState(event.state)) return;
    event.stopImmediatePropagation();
    history.go(-1);
    return;
  }
  event.stopImmediatePropagation();
  const entry = backStack.at(-1)!;
  const extra = popTop() - 1;
  if (extra) goBack(extra);
  entry.onBack();
}

// 模块加载即注册 + 捕获阶段，保证先于 vue-router 的 popstate 监听
if (typeof window !== "undefined") window.addEventListener("popstate", onPopState, true);

/**
 * 推一条返回记录；系统返回时调用 onBack。返回释放函数：界面主动关闭时调用，
 * 会消掉自己推的记录；幂等，onBack 触发后再调用无副作用。
 * 非触屏且非紧凑级别返回空函数。
 */
export function pushBackEntry(onBack: () => void): () => void {
  if (!backEntriesEnabled()) return () => undefined;
  history.pushState({ [BACK_STATE_KEY]: true }, "");
  const entry: BackEntry = { onBack, released: false, href: location.href };
  backStack.push(entry);
  return () => release(entry);
}
