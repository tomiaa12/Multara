// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createRouter, createWebHashHistory } from "vue-router";
import { bindDismissableLayer, pushBackEntry } from "./dismissable-layer";

/** history.go 的 popstate 是异步派发的，等它落地 */
const settle = () => new Promise((resolve) => setTimeout(resolve, 20));
const onLayerRecord = () => Boolean(history.state?.multaraLayer);

function setTouch(on: boolean) {
  if (on) document.documentElement.setAttribute("data-touch", "");
  else document.documentElement.removeAttribute("data-touch");
}

function createTestRouter() {
  const view = { render: () => null };
  const router = createRouter({
    history: createWebHashHistory(),
    routes: ["/a", "/b", "/c"].map((path) => ({ path, component: view })),
  });
  const guard = vi.fn();
  const after = vi.fn();
  router.beforeEach(guard);
  router.afterEach(after);
  return { router, guard, after };
}

let releases: Array<() => void> = [];
const open = (onBack = vi.fn()) => {
  const release = pushBackEntry(onBack);
  releases.push(release);
  return { release, onBack };
};

beforeEach(() => {
  window.location.hash = "";
});

afterEach(async () => {
  vi.restoreAllMocks();
  releases.forEach((release) => release());
  releases = [];
  await settle();
  setTouch(false);
  document.documentElement.removeAttribute("data-size");
});

describe("pushBackEntry 启用条件", () => {
  it("桌面（非触屏、非紧凑）不推记录，返回空释放函数", () => {
    const push = vi.spyOn(history, "pushState");
    const { release, onBack } = open();
    expect(push).not.toHaveBeenCalled();
    expect(onLayerRecord()).toBe(false);
    release();
    expect(onBack).not.toHaveBeenCalled();
  });

  it("触屏或紧凑级别才推记录，且不改 URL", () => {
    window.location.hash = "#/a";
    const push = vi.spyOn(history, "pushState");
    setTouch(true);
    open();
    expect(push).toHaveBeenCalledTimes(1);
    expect(push).toHaveBeenCalledWith({ multaraLayer: true }, "");
    expect(onLayerRecord()).toBe(true);
    expect(window.location.hash).toBe("#/a");

    setTouch(false);
    document.documentElement.dataset.size = "compact";
    open();
    expect(push).toHaveBeenCalledTimes(2);
  });
});

describe("系统返回关闭浮层", () => {
  beforeEach(() => setTouch(true));

  it("连续打开多个：每次返回只关栈顶一个，按相反顺序", async () => {
    const first = open();
    const second = open();
    const third = open();

    history.back();
    await settle();
    expect(third.onBack).toHaveBeenCalledTimes(1);
    expect(second.onBack).not.toHaveBeenCalled();

    history.back();
    await settle();
    expect(second.onBack).toHaveBeenCalledTimes(1);
    expect(first.onBack).not.toHaveBeenCalled();

    history.back();
    await settle();
    expect(first.onBack).toHaveBeenCalledTimes(1);
    expect(onLayerRecord()).toBe(false);
  });

  it("返回键关闭后再主动释放是空操作，不会多退一步", async () => {
    window.location.hash = "#/a";
    const entry = open();
    history.back();
    await settle();
    entry.release();
    await settle();
    expect(entry.onBack).toHaveBeenCalledTimes(1);
    expect(window.location.hash).toBe("#/a");
  });

  it("bindDismissableLayer 的 closeOnBack 在返回键时调用 onDismiss，解绑后不再响应", async () => {
    const onDismiss = vi.fn();
    const unbind = bindDismissableLayer({ contains: () => false, onDismiss, outsidePointer: false, loseFocus: false, closeOnBack: true });
    history.back();
    await settle();
    expect(onDismiss).toHaveBeenCalledTimes(1);
    unbind();

    const onDismissAgain = vi.fn();
    const unbindAgain = bindDismissableLayer({ contains: () => false, onDismiss: onDismissAgain, outsidePointer: false, loseFocus: false, closeOnBack: true });
    unbindAgain();
    await settle();
    expect(onDismissAgain).not.toHaveBeenCalled();
    expect(onLayerRecord()).toBe(false);
  });
});

describe("主动关闭", () => {
  beforeEach(() => setTouch(true));

  it("关闭栈顶：消掉自己推的记录，不触发 onBack", async () => {
    const { release, onBack } = open();
    expect(onLayerRecord()).toBe(true);
    release();
    await settle();
    expect(onLayerRecord()).toBe(false);
    expect(onBack).not.toHaveBeenCalled();
  });

  it("先关下层、上层还开着：记录留着，上层关闭时一并退掉", async () => {
    const lower = open();
    const upper = open();
    lower.release();
    await settle();
    expect(onLayerRecord()).toBe(true);
    expect(upper.onBack).not.toHaveBeenCalled();

    upper.release();
    await settle();
    expect(onLayerRecord()).toBe(false);
    expect(lower.onBack).not.toHaveBeenCalled();
    expect(upper.onBack).not.toHaveBeenCalled();
  });

  it("下层已主动关闭时，返回键关上层后自动跳过下层留下的记录", async () => {
    const lower = open();
    const upper = open();
    lower.release();
    history.back();
    await settle();
    expect(upper.onBack).toHaveBeenCalledTimes(1);
    expect(lower.onBack).not.toHaveBeenCalled();
    expect(onLayerRecord()).toBe(false);
  });
});

describe("与 hash 路由的交互", () => {
  beforeEach(() => setTouch(true));

  async function startAtB() {
    const ctx = createTestRouter();
    await ctx.router.push("/a");
    await ctx.router.push("/b");
    ctx.guard.mockClear();
    ctx.after.mockClear();
    return ctx;
  }

  it("打开多个浮层再用返回键逐个关闭：路由、hash 不变，守卫与 afterEach 不触发", async () => {
    const { router, guard, after } = await startAtB();
    const first = open();
    const second = open();
    expect(window.location.hash).toBe("#/b");

    history.back();
    await settle();
    history.back();
    await settle();

    expect(second.onBack).toHaveBeenCalledTimes(1);
    expect(first.onBack).toHaveBeenCalledTimes(1);
    expect(router.currentRoute.value.path).toBe("/b");
    expect(window.location.hash).toBe("#/b");
    expect(guard).not.toHaveBeenCalled();
    expect(after).not.toHaveBeenCalled();
  });

  it("主动关闭浮层：路由不变，之后返回键仍能回到上一个页面", async () => {
    const { router, guard } = await startAtB();
    const { release } = open();
    release();
    await settle();
    expect(router.currentRoute.value.path).toBe("/b");
    expect(guard).not.toHaveBeenCalled();

    router.back();
    await settle();
    expect(router.currentRoute.value.path).toBe("/a");
  });

  it("浮层开着时路由跳走再关闭浮层：不会多退一步回到旧页面", async () => {
    const { router } = await startAtB();
    const { release } = open();
    await router.push("/c");
    release();
    await settle();
    expect(router.currentRoute.value.path).toBe("/c");
  });

  it("上面场景留下的失效记录：返回键直接跳过，回到跳走前的页面", async () => {
    const { router } = await startAtB();
    const { release } = open();
    await router.push("/c");
    release();
    await settle();

    router.back();
    await settle();
    expect(router.currentRoute.value.path).toBe("/b");
    expect(onLayerRecord()).toBe(false);
  });
});
