// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import { effectScope, nextTick, ref } from "vue";
import { LIST_DETAIL_MODE, useListDetail } from "./list-detail";
import { installViewport } from "./viewport";

const settle = () => new Promise((resolve) => setTimeout(resolve, 20));

function setViewport(width: number, height: number, matching: string[] = []) {
  Object.defineProperty(window, "innerWidth", { configurable: true, value: width });
  Object.defineProperty(window, "innerHeight", { configurable: true, value: height });
  vi.spyOn(window, "matchMedia").mockImplementation(
    (query: string) =>
      ({
        matches: matching.includes(query),
        media: query,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }) as unknown as MediaQueryList,
  );
}

let stop: (() => void) | null = null;
let scope: ReturnType<typeof effectScope> | null = null;

/** 设置视口并立即同步状态（installViewport 会合并到 rAF，这里重装以便同步生效） */
function viewport(width: number, height: number, matching: string[] = []) {
  stop?.();
  setViewport(width, height, matching);
  stop = installViewport(window);
}

function create(selected: string | null = null, options?: Parameters<typeof useListDetail>[1]) {
  const selectedId = ref<string | null>(selected);
  scope = effectScope();
  const api = scope.run(() => useListDetail(selectedId, options))!;
  return { selectedId, ...api };
}

afterEach(async () => {
  scope?.stop();
  scope = null;
  stop?.();
  stop = null;
  await settle();
  vi.restoreAllMocks();
  const root = document.documentElement;
  ["data-size", "data-short", "data-touch", "data-hover", "data-segments"].forEach((name) => root.removeAttribute(name));
});

describe("useListDetail 模式", () => {
  it("expanded / large 并排，不论有没有选中", () => {
    viewport(900, 700);
    const { mode, selectedId } = create();
    expect(mode.value).toBe(LIST_DETAIL_MODE.split);
    selectedId.value = "a";
    expect(mode.value).toBe(LIST_DETAIL_MODE.split);

    viewport(1360, 860);
    expect(mode.value).toBe(LIST_DETAIL_MODE.split);
  });

  it("medium 默认单栏，声明 allowSplitOnMedium 才并排", () => {
    viewport(700, 900);
    expect(create().mode.value).toBe(LIST_DETAIL_MODE.list);
    scope?.stop();
    expect(create(null, { allowSplitOnMedium: true }).mode.value).toBe(LIST_DETAIL_MODE.split);
  });

  it("双分段（折叠屏半折叠）并排", () => {
    viewport(500, 800, ["(horizontal-viewport-segments: 2)"]);
    expect(create().mode.value).toBe(LIST_DETAIL_MODE.split);
  });

  it("单栏：无选中为 list，有选中为 detail", () => {
    viewport(390, 844);
    const { mode, selectedId } = create();
    expect(mode.value).toBe(LIST_DETAIL_MODE.list);
    selectedId.value = "a";
    expect(mode.value).toBe(LIST_DETAIL_MODE.detail);
  });

  it("手机横屏（展开 + 矮屏）退为单栏", () => {
    viewport(844, 390);
    const { mode, selectedId } = create();
    expect(mode.value).toBe(LIST_DETAIL_MODE.list);
    selectedId.value = "a";
    expect(mode.value).toBe(LIST_DETAIL_MODE.detail);
  });

  it("级别来回切换不清空选中项：详情页展开成并排再收回仍是同一项", () => {
    viewport(390, 844);
    const { mode, selectedId } = create("a");
    expect(mode.value).toBe(LIST_DETAIL_MODE.detail);

    viewport(1000, 700);
    expect(mode.value).toBe(LIST_DETAIL_MODE.split);
    expect(selectedId.value).toBe("a");

    viewport(390, 844);
    expect(mode.value).toBe(LIST_DETAIL_MODE.detail);
    expect(selectedId.value).toBe("a");
  });
});

describe("useListDetail 返回", () => {
  it("back() 清空选中回到列表", () => {
    viewport(390, 844);
    const { mode, selectedId, back } = create("a");
    back();
    expect(selectedId.value).toBeNull();
    expect(mode.value).toBe(LIST_DETAIL_MODE.list);
  });

  it("单栏进入详情推返回记录，系统返回回到列表且不离开页面", async () => {
    viewport(390, 844);
    const push = vi.spyOn(history, "pushState");
    const { mode, selectedId } = create();
    expect(push).not.toHaveBeenCalled();

    selectedId.value = "a";
    expect(push).toHaveBeenCalledTimes(1);
    expect(history.state?.multaraLayer).toBe(true);

    history.back();
    await settle();
    expect(selectedId.value).toBeNull();
    expect(mode.value).toBe(LIST_DETAIL_MODE.list);
    expect(history.state?.multaraLayer).toBeFalsy();
  });

  it("应用栏 back() 退出详情时消掉返回记录；在详情里换选中项不重复推记录", async () => {
    viewport(390, 844);
    const push = vi.spyOn(history, "pushState");
    const { selectedId, back } = create();
    selectedId.value = "a";
    selectedId.value = "b";
    expect(push).toHaveBeenCalledTimes(1);

    back();
    await settle();
    expect(history.state?.multaraLayer).toBeFalsy();
  });

  it("单栏详情切到并排时消掉返回记录，选中项保留", async () => {
    viewport(390, 844);
    const { selectedId } = create("a");
    expect(history.state?.multaraLayer).toBe(true);

    viewport(1000, 700);
    await settle();
    expect(history.state?.multaraLayer).toBeFalsy();
    expect(selectedId.value).toBe("a");
  });

  it("桌面（非触屏、非紧凑）单栏不推返回记录", async () => {
    viewport(700, 900);
    const push = vi.spyOn(history, "pushState");
    const { selectedId } = create();
    selectedId.value = "a";
    await nextTick();
    expect(push).not.toHaveBeenCalled();
  });

  it("作用域销毁时消掉返回记录", async () => {
    viewport(390, 844);
    create("a");
    expect(history.state?.multaraLayer).toBe(true);
    scope?.stop();
    await settle();
    expect(history.state?.multaraLayer).toBeFalsy();
  });
});
