/**
 * 需求工作台按尺寸级别切换结构（docs/响应式布局-技术方案.md 5.5）：
 *   single：compact / medium，一次显示一个视图，三个区域常驻挂载只做显隐
 *   drawer：expanded，文件树改为覆盖抽屉
 *   panes：large，现有三栏
 */
import { computed, ref, watch, type Ref } from "vue";
import { pushBackEntry } from "../ui/dismissable-layer";
import { SIZE_CLASS, type SizeClass } from "../../ui/viewport";
import { readStorage, writeStorage } from "../../utils/safe-storage";

export const WORKBENCH_LAYOUT = { single: "single", drawer: "drawer", panes: "panes" } as const;
export type WorkbenchLayout = (typeof WORKBENCH_LAYOUT)[keyof typeof WORKBENCH_LAYOUT];

export const WORKBENCH_VIEW = {
  chat: "chat",
  files: "files",
  editor: "editor",
  changes: "changes",
  terminal: "terminal",
  device: "device",
} as const;
export type WorkbenchView = (typeof WORKBENCH_VIEW)[keyof typeof WORKBENCH_VIEW];
export const WORKBENCH_VIEWS = Object.values(WORKBENCH_VIEW);

/** 侧栏点开文件后多久内的编辑器激活算作这次点击打开的（读盘是异步的） */
export const SIDEBAR_OPEN_INTENT_MS = 5000;
/** 两个拖宽手柄的宽度，与 .panel-resize-handle 一致 */
const HANDLE_COLUMN = "4px";

const LAYOUT_BY_SIZE: Record<SizeClass, WorkbenchLayout> = {
  [SIZE_CLASS.compact]: WORKBENCH_LAYOUT.single,
  [SIZE_CLASS.medium]: WORKBENCH_LAYOUT.single,
  [SIZE_CLASS.expanded]: WORKBENCH_LAYOUT.drawer,
  [SIZE_CLASS.large]: WORKBENCH_LAYOUT.panes,
};

/** 两个视图共用侧栏区域，只切换其内部标签 */
const SIDEBAR_TAB_BY_VIEW: Partial<Record<WorkbenchView, "files" | "git">> = {
  [WORKBENCH_VIEW.files]: "files",
  [WORKBENCH_VIEW.changes]: "git",
};

export function workbenchLayoutFor(size: SizeClass): WorkbenchLayout {
  return LAYOUT_BY_SIZE[size] ?? WORKBENCH_LAYOUT.panes;
}

export function workbenchViewKey(projectId: string) {
  return `multara.workbench.view.${projectId}`;
}

function isWorkbenchView(value: unknown): value is WorkbenchView {
  return WORKBENCH_VIEWS.includes(value as WorkbenchView);
}

export function readWorkbenchView(projectId: string): WorkbenchView {
  const stored = projectId ? readStorage(workbenchViewKey(projectId)) : null;
  return isWorkbenchView(stored) ? stored : WORKBENCH_VIEW.chat;
}

/** 重启后不要回到上次的终端视图；没有会话时那一页是空的。 */
export function forgetPersistedTerminalViews() {
  if (typeof localStorage === "undefined") return;
  const stale: string[] = [];
  for (let index = 0; index < localStorage.length; index += 1) {
    const key = localStorage.key(index);
    if (!key?.startsWith("multara.workbench.view.")) continue;
    if (localStorage.getItem(key) === WORKBENCH_VIEW.terminal) stale.push(key);
  }
  for (const key of stale) localStorage.removeItem(key);
}

export function sidebarTabForView(view: WorkbenchView) {
  return SIDEBAR_TAB_BY_VIEW[view] ?? null;
}

/** 侧栏内部标签切换时，single 下同步到对应视图；搜索标签归在「文件」 */
export function viewForSidebarTab(tab: string): WorkbenchView {
  return tab === SIDEBAR_TAB_BY_VIEW.changes ? WORKBENCH_VIEW.changes : WORKBENCH_VIEW.files;
}

/** 列宽与模板里实际渲染的子元素一一对应：侧栏在抽屉 / 单视图下脱离网格，手柄可能不渲染 */
export function workbenchColumns(layout: WorkbenchLayout, handles: boolean, left: number, right: number) {
  if (layout === WORKBENCH_LAYOUT.single) return "minmax(0, 1fr)";
  const handle = handles ? [HANDLE_COLUMN] : [];
  const sidebar = layout === WORKBENCH_LAYOUT.panes ? [`${left}px`, ...handle] : [];
  return [...sidebar, "minmax(0, 1fr)", ...handle, `${right}px`].join(" ");
}

/** compact 未点「编辑」时锁成只读，domReadOnly 防止弹出软键盘；解锁后回到文件本身的只读状态 */
export function editorLockOptions(locked: boolean, baseReadOnly: boolean) {
  return { readOnly: locked || baseReadOnly, domReadOnly: locked };
}

export function useWorkbenchView(options: {
  size: Readonly<Ref<SizeClass>>;
  projectId: Readonly<Ref<string>>;
  canTerminal: Readonly<Ref<boolean>>;
}) {
  const layout = computed(() => workbenchLayoutFor(options.size.value));
  const isSingle = computed(() => layout.value === WORKBENCH_LAYOUT.single);
  const isDrawer = computed(() => layout.value === WORKBENCH_LAYOUT.drawer);
  const storedView = ref(readWorkbenchView(options.projectId.value));
  /** 没有终端权限时存着的终端视图按聊天显示，不改存储 */
  const activeView = computed(() =>
    storedView.value === WORKBENCH_VIEW.terminal && !options.canTerminal.value ? WORKBENCH_VIEW.chat : storedView.value,
  );
  const drawerOpen = ref(false);
  let releaseBack: (() => void) | null = null;
  let sidebarIntentAt = Number.NEGATIVE_INFINITY;

  function dropBackEntry() {
    releaseBack?.();
    releaseBack = null;
  }

  function commit(view: WorkbenchView) {
    storedView.value = view;
    if (options.projectId.value) writeStorage(workbenchViewKey(options.projectId.value), view);
  }

  /** 用户在视图标签上切换：不留返回记录 */
  function setView(view: WorkbenchView) {
    dropBackEntry();
    commit(view);
  }

  /** 从别的视图跳过来（聊天里点文件、侧栏打开文件）：系统返回回到原视图 */
  function reveal(view: WorkbenchView) {
    if (!isSingle.value || activeView.value === view) return;
    const previous = activeView.value;
    dropBackEntry();
    commit(view);
    releaseBack = pushBackEntry(() => {
      releaseBack = null;
      commit(previous);
    });
  }

  function noteSidebarIntent() {
    sidebarIntentAt = Date.now();
  }

  /** 编辑器激活了新标签：刚在侧栏点过才算侧栏打开的，切到编辑器并收起抽屉 */
  function onEditorActivated() {
    const fromSidebar = Date.now() - sidebarIntentAt < SIDEBAR_OPEN_INTENT_MS;
    sidebarIntentAt = Number.NEGATIVE_INFINITY;
    if (!fromSidebar) return;
    drawerOpen.value = false;
    reveal(WORKBENCH_VIEW.editor);
  }

  watch(options.projectId, (id) => {
    dropBackEntry();
    storedView.value = readWorkbenchView(id);
  });
  watch(layout, () => {
    drawerOpen.value = false;
    if (!isSingle.value) dropBackEntry();
  });

  return {
    layout,
    isSingle,
    isDrawer,
    activeView,
    drawerOpen,
    setView,
    reveal,
    noteSidebarIntent,
    onEditorActivated,
    dispose: dropBackEntry,
  };
}
