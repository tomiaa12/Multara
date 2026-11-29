// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import { createApp, defineComponent, h, nextTick, ref, type Component } from "vue";
import { installViewport } from "../../ui/viewport";
import ContextMenu from "./ContextMenu.vue";
import UiModal from "./UiModal.vue";
import UiSelect from "./UiSelect.vue";
import UiSheet from "./UiSheet.vue";
import UiTooltip from "./UiTooltip.vue";

const settle = () => new Promise((resolve) => setTimeout(resolve, 20));

type Env = { width: number; height: number; touch?: boolean; hover?: boolean };
let stopViewport: (() => void) | null = null;

function setEnv({ width, height, touch = false, hover = true }: Env) {
  stopViewport?.();
  Object.defineProperty(window, "innerWidth", { configurable: true, value: width });
  Object.defineProperty(window, "innerHeight", { configurable: true, value: height });
  const matching = [touch && "(pointer: coarse)", hover && "(hover: hover)"].filter(Boolean);
  vi.spyOn(window, "matchMedia").mockImplementation(
    (query: string) =>
      ({
        matches: matching.includes(query),
        media: query,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }) as unknown as MediaQueryList,
  );
  stopViewport = installViewport(window);
}

const PHONE: Env = { width: 390, height: 844, touch: true, hover: false };
const DESKTOP: Env = { width: 1360, height: 860 };

const unmounts: Array<() => void> = [];

function mount(component: Component, props: Record<string, unknown> = {}, slot?: () => unknown) {
  const host = document.createElement("div");
  document.body.appendChild(host);
  const app = createApp({ render: () => h(component, props, slot ? { default: slot } : undefined) });
  app.mount(host);
  unmounts.push(() => {
    app.unmount();
    host.remove();
  });
  return { host, app };
}

const key = (name: string) => document.dispatchEvent(new KeyboardEvent("keydown", { key: name, bubbles: true, cancelable: true }));
const pointerdown = (target: Element) => target.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, cancelable: true }));

afterEach(async () => {
  unmounts.splice(0).forEach((unmount) => unmount());
  stopViewport?.();
  stopViewport = null;
  await settle();
  vi.restoreAllMocks();
  document.body.innerHTML = "";
  const root = document.documentElement;
  ["data-size", "data-short", "data-touch", "data-hover", "data-segments"].forEach((name) => root.removeAttribute(name));
});

describe("UiSheet", () => {
  it("Esc、点遮罩、系统返回都只 emit close；点面板内不关闭", async () => {
    setEnv(PHONE);
    const onClose = vi.fn();
    mount(UiSheet, { onClose }, () => h("button", { class: "inside" }, "内容"));
    await nextTick();

    const backdrop = document.querySelector(".ui-sheet-backdrop")!;
    expect(backdrop).toBeTruthy();
    expect(document.querySelector(".ui-sheet")?.getAttribute("role")).toBe("dialog");

    pointerdown(document.querySelector(".inside")!);
    expect(onClose).not.toHaveBeenCalled();

    pointerdown(backdrop);
    expect(onClose).toHaveBeenCalledTimes(1);

    key("Escape");
    expect(onClose).toHaveBeenCalledTimes(2);

    history.back();
    await settle();
    expect(onClose).toHaveBeenCalledTimes(3);
  });

  it("dismissable=false 时全部关闭途径失效，也没有拖动手柄", async () => {
    setEnv(PHONE);
    const onClose = vi.fn();
    mount(UiSheet, { onClose, dismissable: false });
    await nextTick();
    pointerdown(document.querySelector(".ui-sheet-backdrop")!);
    key("Escape");
    expect(onClose).not.toHaveBeenCalled();
    expect(document.querySelector(".ui-sheet-handle")).toBeNull();
  });

  it("重叠时 Esc 只关最上面一个", async () => {
    setEnv(PHONE);
    const lower = vi.fn();
    const upper = vi.fn();
    mount(UiSheet, { onClose: lower });
    mount(UiSheet, { onClose: upper });
    await nextTick();
    key("Escape");
    expect(upper).toHaveBeenCalledTimes(1);
    expect(lower).not.toHaveBeenCalled();
  });
});

describe("UiModal 紧凑形态", () => {
  it("size=auto：含表单控件用全屏，否则底部弹层；sm / lg 强制指定", async () => {
    setEnv(PHONE);
    mount(UiModal, {}, () => h("div", { class: "modal" }, [h("input")]));
    mount(UiModal, {}, () => h("div", { class: "modal" }, "确认删除？"));
    mount(UiModal, { size: "lg" }, () => h("div", { class: "modal" }, "大内容"));
    mount(UiModal, { size: "sm" }, () => h("div", { class: "modal" }, [h("input")]));
    await nextTick();
    const forms = [...document.querySelectorAll(".modal-backdrop")].map((el) => el.getAttribute("data-compact-form"));
    expect(forms).toEqual(["full", "sheet", "full", "sheet"]);
  });

  it("Esc 与系统返回：有 click.self 走原回调，否则 emit close；返回键只关最上层", async () => {
    setEnv(PHONE);
    const onClose = vi.fn();
    const onSelfClick = vi.fn();
    mount(UiModal, { onClose }, () => h("div", { class: "modal" }, "A"));
    mount(UiModal, { onClick: onSelfClick, closeOnBackdrop: true }, () => h("div", { class: "modal" }, "B"));
    await nextTick();

    history.back();
    await settle();
    expect(onSelfClick).toHaveBeenCalledTimes(1);
    expect(onClose).not.toHaveBeenCalled();
  });

  it("closeOnEsc=false 的对话框不接管返回键", async () => {
    setEnv(PHONE);
    const push = vi.spyOn(history, "pushState");
    mount(UiModal, { closeOnEsc: false }, () => h("div", { class: "modal" }, "提交中"));
    await nextTick();
    expect(push).not.toHaveBeenCalled();
  });

  it("桌面不推返回记录", async () => {
    setEnv(DESKTOP);
    const push = vi.spyOn(history, "pushState");
    mount(UiModal, {}, () => h("div", { class: "modal" }, "A"));
    await nextTick();
    expect(push).not.toHaveBeenCalled();
  });
});

describe("ContextMenu", () => {
  const items = [{ id: "open", label: "打开" }, { type: "sep" as const }, { id: "delete", label: "删除" }];

  it("触屏：以底部弹层呈现同一份 items，点选项 emit select", async () => {
    setEnv(PHONE);
    const onSelect = vi.fn();
    mount(ContextMenu, { x: 10, y: 20, items, onSelect });
    await nextTick();

    expect(document.querySelector(".ui-sheet .context-menu.is-sheet")).toBeTruthy();
    const labels = [...document.querySelectorAll("[role=menuitem]")].map((el) => el.textContent?.trim());
    expect(labels).toEqual(["打开", "删除"]);

    (document.querySelectorAll("[role=menuitem]")[1] as HTMLElement).click();
    expect(onSelect).toHaveBeenCalledWith("delete");
  });

  it("桌面：原样浮层，没有底部弹层", async () => {
    setEnv(DESKTOP);
    mount(ContextMenu, { x: 10, y: 20, items });
    await nextTick();
    expect(document.querySelector(".ui-sheet")).toBeNull();
    expect(document.querySelector("body > .context-menu")).toBeTruthy();
  });

  it("长按已有 @contextmenu 的元素：与右键进同一个打开函数，弹出底部弹层", async () => {
    setEnv(PHONE);
    vi.useFakeTimers();
    const open = ref(false);
    const Caller = defineComponent({
      render: () =>
        h("div", [
          h("div", { class: "row", onContextmenu: (event: MouseEvent) => { event.preventDefault(); open.value = true; } }, "行"),
          open.value ? h(ContextMenu, { x: 0, y: 0, items, onClose: () => { open.value = false; } }) : null,
        ]),
    });
    mount(Caller);
    // ContextMenu 模块加载时已装好长按委托
    const row = document.querySelector(".row")!;
    row.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, pointerId: 1, pointerType: "touch", isPrimary: true }));
    vi.advanceTimersByTime(500);
    vi.useRealTimers();
    await nextTick();

    expect(open.value).toBe(true);
    expect(document.querySelector(".ui-sheet .context-menu")).toBeTruthy();

    // 新的按下会解除长按后的 click 吞咽窗口，避免影响后续用例
    pointerdown(document.body);
  });
});

describe("UiTooltip", () => {
  const trigger = () => document.querySelector(".ds-tooltip-trigger")!;
  const tip = () => document.querySelector("[role=tooltip]");

  it("无悬停：悬停不弹，点击切换，点外部关闭", async () => {
    setEnv(PHONE);
    mount(UiTooltip, { content: "需要权限" }, () => h("span", { class: "label" }, "锁定"));
    await settle();

    trigger().dispatchEvent(new MouseEvent("mouseenter"));
    await settle();
    expect(tip()).toBeNull();

    (document.querySelector(".label") as HTMLElement).click();
    await settle();
    expect(tip()?.textContent).toBe("需要权限");

    (document.querySelector(".label") as HTMLElement).click();
    await settle();
    expect(tip()).toBeNull();

    (document.querySelector(".label") as HTMLElement).click();
    await settle();
    pointerdown(document.body);
    await settle();
    expect(tip()).toBeNull();
  });

  it("无悬停：点在可用按钮上留给按钮自己，不弹；禁用按钮的点击落在触发器上才弹", async () => {
    setEnv(PHONE);
    mount(UiTooltip, { content: "没有权限" }, () => [h("button", { class: "ok" }, "好"), h("button", { class: "no", disabled: true }, "不可用")]);
    await settle();

    (document.querySelector(".ok") as HTMLElement).click();
    await settle();
    expect(tip()).toBeNull();

    // 禁用按钮 pointer-events:none，真实点击会落在触发器上
    trigger().dispatchEvent(new MouseEvent("click", { bubbles: true }));
    await settle();
    expect(tip()).not.toBeNull();
  });

  it("有悬停（桌面）：悬停延迟后弹出，点击不切换", async () => {
    setEnv(DESKTOP);
    vi.useFakeTimers();
    mount(UiTooltip, { content: "提示" }, () => h("span", { class: "label" }, "文字"));
    trigger().dispatchEvent(new MouseEvent("click", { bubbles: true }));
    vi.advanceTimersByTime(1000);
    await nextTick();
    expect(tip()).toBeNull();

    trigger().dispatchEvent(new MouseEvent("mouseenter"));
    vi.advanceTimersByTime(500);
    vi.useRealTimers();
    await settle();
    expect(tip()).not.toBeNull();
  });
});

describe("UiSelect", () => {
  const options = Array.from({ length: 10 }, (_, index) => ({ value: `v${index}`, label: `选项${index}` }));
  const trigger = () => document.querySelector(".ds-select-trigger") as HTMLElement;

  it("紧凑：菜单进 UiSheet，搜索框在最前，选择后关闭", async () => {
    setEnv(PHONE);
    const onChange = vi.fn();
    mount(UiSelect, { options, modelValue: "v0", onChange });
    await nextTick();

    trigger().click();
    await nextTick();
    const popover = document.querySelector(".ui-sheet .ds-select-popover.is-sheet")!;
    expect(popover).toBeTruthy();
    expect(popover.firstElementChild?.classList.contains("ds-select-search")).toBe(true);

    (document.querySelectorAll(".ds-select-option")[3] as HTMLElement).click();
    await nextTick();
    expect(onChange).toHaveBeenCalledWith("v3");
    expect(document.querySelector(".ui-sheet")).toBeNull();
  });

  it("紧凑：点遮罩关闭菜单，且不触发选择", async () => {
    setEnv(PHONE);
    const onChange = vi.fn();
    mount(UiSelect, { options, onChange });
    await nextTick();
    trigger().click();
    await nextTick();

    pointerdown(document.querySelector(".ui-sheet-backdrop")!);
    await nextTick();
    expect(document.querySelector(".ui-sheet")).toBeNull();
    expect(onChange).not.toHaveBeenCalled();
  });

  it("桌面：仍是锚点浮层，没有底部弹层", async () => {
    setEnv(DESKTOP);
    mount(UiSelect, { options });
    await nextTick();
    trigger().click();
    await nextTick();
    expect(document.querySelector(".ui-sheet")).toBeNull();
    expect(document.querySelector(".ds-select-popover.is-floating")).toBeTruthy();
  });
});
