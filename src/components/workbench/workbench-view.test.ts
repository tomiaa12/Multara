// @vitest-environment node
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { nextTick, ref } from "vue";
import { SIZE_CLASS, type SizeClass } from "../../ui/viewport";

const backEntries: Array<{ onBack: () => void; released: boolean }> = [];
vi.mock("../ui/dismissable-layer", () => ({
  pushBackEntry: (onBack: () => void) => {
    const entry = { onBack, released: false };
    backEntries.push(entry);
    return () => {
      entry.released = true;
    };
  },
}));

const {
  WORKBENCH_LAYOUT,
  WORKBENCH_VIEW,
  editorLockOptions,
  forgetPersistedTerminalViews,
  readWorkbenchView,
  sidebarTabForView,
  useWorkbenchView,
  viewForSidebarTab,
  workbenchColumns,
  workbenchLayoutFor,
  workbenchViewKey,
} = await import("./workbench-view");

function memoryStorage() {
  const items = new Map<string, string>();
  return {
    get length() {
      return items.size;
    },
    key: (index: number) => [...items.keys()][index] ?? null,
    getItem: (key: string) => items.get(key) ?? null,
    setItem: (key: string, value: string) => void items.set(key, value),
    removeItem: (key: string) => void items.delete(key),
  };
}

function setup(size: SizeClass = SIZE_CLASS.compact, projectId = "p1", canTerminal = true) {
  const state = { size: ref(size), projectId: ref(projectId), canTerminal: ref(canTerminal) };
  return { ...state, view: useWorkbenchView(state) };
}

beforeEach(() => {
  vi.stubGlobal("localStorage", memoryStorage());
  backEntries.length = 0;
});
afterEach(() => {
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

describe("workbench 布局", () => {
  it("compact / medium 单视图，expanded 抽屉，large 三栏", () => {
    expect(workbenchLayoutFor(SIZE_CLASS.compact)).toBe(WORKBENCH_LAYOUT.single);
    expect(workbenchLayoutFor(SIZE_CLASS.medium)).toBe(WORKBENCH_LAYOUT.single);
    expect(workbenchLayoutFor(SIZE_CLASS.expanded)).toBe(WORKBENCH_LAYOUT.drawer);
    expect(workbenchLayoutFor(SIZE_CLASS.large)).toBe(WORKBENCH_LAYOUT.panes);
  });

  it("列宽与渲染的子元素对应，三栏带手柄时与原模板一致", () => {
    expect(workbenchColumns(WORKBENCH_LAYOUT.panes, true, 240, 320)).toBe("240px 4px minmax(0, 1fr) 4px 320px");
    expect(workbenchColumns(WORKBENCH_LAYOUT.panes, false, 240, 320)).toBe("240px minmax(0, 1fr) 320px");
    expect(workbenchColumns(WORKBENCH_LAYOUT.drawer, true, 240, 320)).toBe("minmax(0, 1fr) 4px 320px");
    expect(workbenchColumns(WORKBENCH_LAYOUT.drawer, false, 240, 320)).toBe("minmax(0, 1fr) 320px");
    expect(workbenchColumns(WORKBENCH_LAYOUT.single, true, 240, 320)).toBe("minmax(0, 1fr)");
  });

  it("侧栏标签与视图互相映射", () => {
    expect(sidebarTabForView(WORKBENCH_VIEW.files)).toBe("files");
    expect(sidebarTabForView(WORKBENCH_VIEW.changes)).toBe("git");
    expect(sidebarTabForView(WORKBENCH_VIEW.chat)).toBeNull();
    expect(viewForSidebarTab("git")).toBe(WORKBENCH_VIEW.changes);
    expect(viewForSidebarTab("search")).toBe(WORKBENCH_VIEW.files);
  });

  it("只读锁：锁住时 domReadOnly，解锁后回到文件自身的只读", () => {
    expect(editorLockOptions(true, false)).toEqual({ readOnly: true, domReadOnly: true });
    expect(editorLockOptions(false, false)).toEqual({ readOnly: false, domReadOnly: false });
    expect(editorLockOptions(false, true)).toEqual({ readOnly: true, domReadOnly: false });
  });
});

describe("视图记忆", () => {
  it("默认聊天，非法存储值回落聊天", () => {
    expect(readWorkbenchView("p1")).toBe(WORKBENCH_VIEW.chat);
    localStorage.setItem(workbenchViewKey("p1"), "bogus");
    expect(readWorkbenchView("p1")).toBe(WORKBENCH_VIEW.chat);
    expect(readWorkbenchView("")).toBe(WORKBENCH_VIEW.chat);
  });

  it("按需求分别存储，切需求时读对应的", async () => {
    const { view, projectId } = setup();
    view.setView(WORKBENCH_VIEW.files);
    expect(localStorage.getItem(workbenchViewKey("p1"))).toBe(WORKBENCH_VIEW.files);
    projectId.value = "p2";
    await nextTick();
    expect(view.activeView.value).toBe(WORKBENCH_VIEW.chat);
    projectId.value = "p1";
    await nextTick();
    expect(view.activeView.value).toBe(WORKBENCH_VIEW.files);
  });

  it("重启后丢掉上次停在终端的视图", () => {
    localStorage.setItem(workbenchViewKey("p1"), WORKBENCH_VIEW.terminal);
    localStorage.setItem(workbenchViewKey("p2"), WORKBENCH_VIEW.editor);
    forgetPersistedTerminalViews();
    expect(localStorage.getItem(workbenchViewKey("p1"))).toBeNull();
    expect(readWorkbenchView("p1")).toBe(WORKBENCH_VIEW.chat);
    expect(readWorkbenchView("p2")).toBe(WORKBENCH_VIEW.editor);
  });

  it("没有终端权限时终端视图按聊天显示，不改存储", () => {
    localStorage.setItem(workbenchViewKey("p1"), WORKBENCH_VIEW.terminal);
    const { view, canTerminal } = setup(SIZE_CLASS.compact, "p1", false);
    expect(view.activeView.value).toBe(WORKBENCH_VIEW.chat);
    canTerminal.value = true;
    expect(view.activeView.value).toBe(WORKBENCH_VIEW.terminal);
  });

  it("切换级别不清空当前视图", async () => {
    const { view, size } = setup();
    view.setView(WORKBENCH_VIEW.editor);
    size.value = SIZE_CLASS.large;
    await nextTick();
    size.value = SIZE_CLASS.medium;
    await nextTick();
    expect(view.activeView.value).toBe(WORKBENCH_VIEW.editor);
  });
});

describe("跳转与系统返回", () => {
  it("single 下跳到编辑器推返回记录，返回回到原视图", () => {
    const { view } = setup();
    view.reveal(WORKBENCH_VIEW.editor);
    expect(view.activeView.value).toBe(WORKBENCH_VIEW.editor);
    expect(backEntries).toHaveLength(1);
    backEntries[0].onBack();
    expect(view.activeView.value).toBe(WORKBENCH_VIEW.chat);
  });

  it("已在目标视图或非 single 时不跳转、不推记录", () => {
    const large = setup(SIZE_CLASS.large).view;
    large.reveal(WORKBENCH_VIEW.editor);
    expect(large.activeView.value).toBe(WORKBENCH_VIEW.chat);
    const compact = setup().view;
    compact.reveal(WORKBENCH_VIEW.chat);
    expect(backEntries).toHaveLength(0);
  });

  it("手动点标签释放未用的返回记录", () => {
    const { view } = setup();
    view.reveal(WORKBENCH_VIEW.editor);
    view.setView(WORKBENCH_VIEW.files);
    expect(backEntries[0].released).toBe(true);
  });

  it("离开 single 释放返回记录、收起抽屉", async () => {
    const { view, size } = setup();
    view.reveal(WORKBENCH_VIEW.editor);
    size.value = SIZE_CLASS.expanded;
    await nextTick();
    expect(backEntries[0].released).toBe(true);
    view.drawerOpen.value = true;
    size.value = SIZE_CLASS.large;
    await nextTick();
    expect(view.drawerOpen.value).toBe(false);
  });

  it("侧栏点开后激活的编辑器切到编辑器视图；过期或无点击不切", () => {
    vi.useFakeTimers();
    const { view } = setup();
    view.setView(WORKBENCH_VIEW.files);
    view.onEditorActivated();
    expect(view.activeView.value).toBe(WORKBENCH_VIEW.files);
    view.noteSidebarIntent();
    vi.advanceTimersByTime(100);
    view.onEditorActivated();
    expect(view.activeView.value).toBe(WORKBENCH_VIEW.editor);
    backEntries[0].onBack();
    expect(view.activeView.value).toBe(WORKBENCH_VIEW.files);
    view.noteSidebarIntent();
    vi.advanceTimersByTime(10_000);
    view.onEditorActivated();
    expect(view.activeView.value).toBe(WORKBENCH_VIEW.files);
  });

  it("抽屉里点开文件后收起抽屉", () => {
    const { view } = setup(SIZE_CLASS.expanded);
    view.drawerOpen.value = true;
    view.noteSidebarIntent();
    view.onEditorActivated();
    expect(view.drawerOpen.value).toBe(false);
    expect(backEntries).toHaveLength(0);
  });
});
