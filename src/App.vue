<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch, type Component } from "vue";
import { playEnter } from "./ui/motion";
import { RouterView, useRoute, useRouter } from "vue-router";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { onAppEvent } from "./dev/dev-events";
import { inTauri } from "./services/runtime-env";
import { isDesktopMac, isDesktopWindows } from "./utils/platform";
import { createDragFrame } from "./ui/drag-frame";
import { isEditCommand, runEditCommand } from "./ui/menu-edit";
import { SIZE_CLASS, useViewport, type SizeClass } from "./ui/viewport";
import { bindDismissableLayer } from "./components/ui/dismissable-layer";
import ShellAppBar from "./components/shell/ShellAppBar.vue";
import ShellBottomTabs from "./components/shell/ShellBottomTabs.vue";
import ShellMoreDrawer from "./components/shell/ShellMoreDrawer.vue";
import ShellTitlebar from "./components/shell/ShellTitlebar.vue";
import { EXPANDED_CRUMB_LIMIT, MEDIUM_CRUMB_LIMIT, SHELL_TAB_IDS } from "./components/shell/shell";
import { rememberAppRoute } from "./views/dashboard/last-app-route";
import { lastProjectsPath, rememberProjectsPath } from "./views/dashboard/last-projects-path";
import { flushStorage, readStorage, writeStorage } from "./utils/safe-storage";
import {
  BarChart3,
  Bot,
  Blocks,
  Boxes,
  FolderKanban,
  Inbox,
  ListTodo,
  FlaskConical,
  MessagesSquare,
  MonitorSmartphone,
  Network,
  Palette,
  PanelLeftClose,
  PanelLeftOpen,
  Settings,
  Sparkles,
  Users,
  GitBranch,
  Workflow,
} from "@lucide/vue";
import { startOsFileDrop } from "./components/chat/os-file-drop";
import DeviceFloat from "./components/workbench/DeviceFloat.vue";
import { backTarget, crumbs, markMenuNavigation } from "./stores/breadcrumbs";
import FloatingChat from "./components/FloatingChat.vue";
import CanvasFrameHost from "./components/CanvasFrameHost.vue";
import SessionRawDataHost from "./components/session-raw/SessionRawDataHost.vue";
import UpdateNotification from "./components/UpdateNotification.vue";
import { RunLogHost } from "./components/run-log";
import UnsavedChangesDialog from "./components/workbench/UnsavedChangesDialog.vue";
import UiConfirmDialog from "./components/ui/UiConfirmDialog.vue";
import UiToastHost from "./components/ui/UiToastHost.vue";
import {
  confirmDialog,
  finishConfirmDialog,
  getConfirmDialogRequest,
  onConfirmDialogChange,
} from "./components/ui/confirm-dialog";
import { closeFocusedSurface } from "./components/close-surface";
import {
  confirmLeaveUnsavedEditors,
  finishUnsavedPrompt,
  getUnsavedPrompt,
  hasUnsavedEditors,
  onUnsavedPromptChange,
} from "./components/workbench/unsaved-editor";
import { useAppStore } from "./stores/app";
import { useEditorStatusStore } from "./stores/editor-status";
import { applyThemeSetting } from "./theme";
import EditorLanguagePicker from "./components/workbench/EditorLanguagePicker.vue";
import ContextMenu, { type ContextMenuItem } from "./components/ui/ContextMenu.vue";
import { editorZoomLabel } from "./components/workbench/monaco-zoom";
import { isWorkbenchPath } from "./router";
import { requirementHomeMode } from "./views/dashboard/requirement-home-mode";
import { t } from "./i18n";
import { unreadBadgeLabel, unreadTotal, withoutDelegatedUnread } from "./domain/inbox";
import SideNav, { type SideNavItem } from "./components/SideNav.vue";
import TerminalActivity from "./components/workbench/TerminalActivity.vue";
import RunningStatus from "./components/RunningStatus.vue";
import { startRunningTerminalWatch } from "./stores/running-terminals";
import { startTestCtlWatch } from "./stores/test-ctl";
import { startSurfaceCtlWatch } from "./stores/surface-ctl";
import { startTerminalCtlWatch } from "./stores/terminal-ctl";
import TaskCreateDialog from "./views/TaskCreateDialog.vue";
import RemoteApprovalWait from "./components/remote/RemoteApprovalWait.vue";
import RemoteDisconnectDialog from "./components/remote/RemoteDisconnectDialog.vue";
import RemoteHostSwitcher from "./components/remote/RemoteHostSwitcher.vue";
import RemotePairingDialog from "./components/remote/RemotePairingDialog.vue";
import RemoteStatusItem from "./components/remote/RemoteStatusItem.vue";
import { useRemoteStore } from "./stores/remote";
import { REMOTE_PAGES } from "./domain/remote";

const store = useAppStore();
const editorStatus = useEditorStatusStore();
const remote = useRemoteStore();
/** 远程模式下只保留主机开放给设备的入口；运行时、技能等属于主机本地配置。 */
const REMOTE_PRIMARY = new Set(["/projects", "/inbox", "/tasks", "/agents", "/squads"]);
const route = useRoute();

/* 切侧栏菜单：新页面淡入。不用 <Transition> 包 keep-alive —— 多根节点的页面在 out-in 下会白屏 */
const mainEl = ref<HTMLElement | null>(null);
watch(
  () => route.path,
  () =>
    void nextTick(() => {
      for (const child of mainEl.value?.children ?? []) {
        if (child instanceof HTMLElement && !child.className.startsWith("vs-overlay")) playEnter(child, "page");
      }
    }),
);
const router = useRouter();
const languageButton = ref<HTMLButtonElement | null>(null);
const languagePickerOpen = ref(false);
const languageAnchor = ref<DOMRect | null>(null);
const showEditorLanguage = computed(
  () => statusbarFull.value && isWorkbenchPath(route.path) && Boolean(editorStatus.languageLabel),
);
const showEditorStatus = computed(
  () => statusbarFull.value && isWorkbenchPath(route.path) && Boolean(editorStatus.fileKey),
);
const hideFloatingChat = computed(
  () =>
    isWorkbenchPath(route.path)
    || route.path === "/inbox"
    // 任务详情自带输入框和右侧工具条，气泡会叠在工具条上
    || route.path.startsWith("/tasks/")
    || (route.path === "/projects" && requirementHomeMode.value === "run"),
);
const statusMenu = ref<{ x: number; y: number; kind: "indent" | "eol" } | null>(null);
const indentMenuItems: ContextMenuItem[] = [
  { id: "spaces-2", label: t("indent.spaces", { n: 2 }) },
  { id: "spaces-4", label: t("indent.spaces", { n: 4 }) },
  { id: "spaces-8", label: t("indent.spaces", { n: 8 }) },
  { type: "sep" },
  { id: "tabs-4", label: t("indent.tabs", { n: 4 }) },
];
const eolMenuItems: ContextMenuItem[] = [
  { id: "LF", label: "LF" },
  { id: "CRLF", label: "CRLF" },
];
const backCrumb = computed(() => backTarget());
const workbenchProjectId = computed(() => {
  const match = route.path.match(/^\/projects\/([^/]+)/);
  return match?.[1] ?? null;
});
/** 所有需求工作台共用一个 keep-alive 槽。按 path 分槽会在下拉直切时同时挂两个完整工作台（Monaco + git + 聊天），直接卡死。 */
const viewCacheKey = computed(() =>
  workbenchProjectId.value ? "project-workspace" : route.path,
);

/* 尺寸级别只改外壳结构；<main> 与 keep-alive 始终在同一位置，切换级别不重建页面 */
const viewport = useViewport();
const isCompact = viewport.isCompact;
const isMedium = computed(() => viewport.size.value === SIZE_CLASS.medium);
/** 非大级别或矮屏：56px 图标栏，侧栏宽度 / 收起偏好不读不写 */
const isRail = computed(() => viewport.size.value !== SIZE_CLASS.large || viewport.short.value);
const showBottomTabs = computed(() => isCompact.value && !viewport.short.value);
const showStatusbar = computed(() => !isCompact.value && !viewport.short.value);
/** 中等级别状态栏只留运行状态与连接状态 */
const statusbarFull = computed(() => !isMedium.value);
const CRUMB_LIMITS: Partial<Record<SizeClass, number>> = {
  [SIZE_CLASS.expanded]: EXPANDED_CRUMB_LIMIT,
  [SIZE_CLASS.medium]: MEDIUM_CRUMB_LIMIT,
};
const titlebarCrumbs = computed(() => {
  const limit = CRUMB_LIMITS[viewport.size.value];
  return limit ? crumbs.value.slice(-limit) : crumbs.value;
});
const appBarTitle = computed(() => crumbs.value.at(-1)?.label ?? "Multara");
/** 展开级别（及矮屏大级别）图标栏可点开为覆盖抽屉；中等级别不可展开 */
const railDrawerOpen = ref(false);
const moreOpen = ref(false);
const sideNav = ref<InstanceType<typeof SideNav> | null>(null);
let stopRailDismiss: (() => void) | undefined;

watch(railDrawerOpen, (open) => {
  stopRailDismiss?.();
  stopRailDismiss = open
    ? bindDismissableLayer({
      contains: (target) => Boolean((sideNav.value?.$el as HTMLElement | undefined)?.contains(target)),
      onDismiss: () => {
        railDrawerOpen.value = false;
      },
    })
    : undefined;
});
// 抽屉位置依赖布局，切换级别后直接关闭（需求 4.3）
watch([() => viewport.size.value, () => viewport.short.value], () => {
  railDrawerOpen.value = false;
  moreOpen.value = false;
});

function goBack() {
  if (backCrumb.value) void router.push(backCrumb.value.fullPath);
}
const SIDEBAR_COLLAPSED_KEY = "multara.sidebar-collapsed";
const SIDEBAR_WIDTH_KEY = "multara.sidebar-width";
/** 收起态固定宽（与 layout.css 一致） */
const SIDEBAR_COLLAPSED_WIDTH = 56;
const SIDEBAR_DEFAULT_WIDTH = 208;
const SIDEBAR_MIN_WIDTH = 160;
const SIDEBAR_MAX_WIDTH = 400;
/** 拖到此宽度以下视为收起 */
const SIDEBAR_COLLAPSE_THRESHOLD = 120;
/** 收起态向右拖过此宽度则展开 */
const SIDEBAR_EXPAND_THRESHOLD = 88;

function clampSidebarWidth(width: number) {
  return Math.min(SIDEBAR_MAX_WIDTH, Math.max(SIDEBAR_MIN_WIDTH, Math.round(width)));
}

function readStoredSidebarWidth() {
  const raw = Number(readStorage(SIDEBAR_WIDTH_KEY));
  if (!Number.isFinite(raw)) return SIDEBAR_DEFAULT_WIDTH;
  return clampSidebarWidth(raw);
}

const sidebarCollapsed = ref(readStorage(SIDEBAR_COLLAPSED_KEY) === "true");
const sidebarWidth = ref(readStoredSidebarWidth());
const sidebarResizing = ref(false);
const shellSidebarPx = computed(() =>
  sidebarCollapsed.value || isRail.value ? SIDEBAR_COLLAPSED_WIDTH : sidebarWidth.value,
);
const navCollapsed = computed(() => (isRail.value ? !railDrawerOpen.value : sidebarCollapsed.value));
const documentTheme = ref<"light" | "dark">(document.documentElement.dataset.theme === "light" ? "light" : "dark");
let themeObserver: MutationObserver | undefined;

function persistSidebar() {
  writeStorage(SIDEBAR_COLLAPSED_KEY, String(sidebarCollapsed.value));
  writeStorage(SIDEBAR_WIDTH_KEY, String(sidebarWidth.value));
}

function toggleSidebar() {
  if (isRail.value) {
    railDrawerOpen.value = !railDrawerOpen.value;
    return;
  }
  sidebarCollapsed.value = !sidebarCollapsed.value;
  persistSidebar();
}

function beginSidebarResize(event: PointerEvent) {
  const handle = event.currentTarget;
  if (!(handle instanceof HTMLElement) || event.button !== 0) return;
  event.preventDefault();
  handle.setPointerCapture(event.pointerId);
  sidebarResizing.value = true;
  document.body.classList.add("is-resizing-panels");
  const startX = event.clientX;
  const originCollapsed = sidebarCollapsed.value;
  const startWidth = originCollapsed ? SIDEBAR_COLLAPSED_WIDTH : sidebarWidth.value;
  const drag = createDragFrame();

  const move = (moveEvent: PointerEvent) => {
    const next = startWidth + (moveEvent.clientX - startX);
    drag.schedule(() => {
      if (sidebarCollapsed.value) {
        if (next < SIDEBAR_EXPAND_THRESHOLD) return;
        sidebarCollapsed.value = false;
        sidebarWidth.value = clampSidebarWidth(Math.max(next, SIDEBAR_MIN_WIDTH));
        return;
      }
      if (next < SIDEBAR_COLLAPSE_THRESHOLD) {
        sidebarCollapsed.value = true;
        return;
      }
      sidebarWidth.value = clampSidebarWidth(next);
    });
  };

  const finish = () => {
    handle.removeEventListener("pointermove", move);
    handle.removeEventListener("pointerup", finish);
    handle.removeEventListener("pointercancel", finish);
    drag.flush();
    if (handle.hasPointerCapture(event.pointerId)) handle.releasePointerCapture(event.pointerId);
    document.body.classList.remove("is-resizing-panels");
    sidebarResizing.value = false;
    persistSidebar();
  };

  handle.addEventListener("pointermove", move);
  handle.addEventListener("pointerup", finish);
  handle.addEventListener("pointercancel", finish);
}

async function toggleTheme() {
  const next = documentTheme.value === "light" ? "dark" : "light";
  applyThemeSetting(next);
  documentTheme.value = next;
  try {
    await store.saveSettings({ theme: next });
  } catch {
    // 主题已在界面上生效；持久化失败时下次启动沿用旧值。
  }
}
/** 只在 Tauri 窗口里成立：网页设备（含上报为 Mac 的 iPad）不加红绿灯留白、不画窗口按钮 */
const isMacOS = isDesktopMac();
const isWindows = isDesktopWindows();
const maximized = ref(false);
const unsavedPrompt = ref(getUnsavedPrompt());
const confirmRequest = ref(getConfirmDialogRequest());
let closing = false;
let forceQuit = false;
let stopWindowResize: (() => void) | undefined;
let stopWindowClose: (() => void) | undefined;
let stopUnsavedPrompt: (() => void) | undefined;
let stopConfirmDialog: (() => void) | undefined;
let stopMenuWordWrap: (() => void) | undefined;
let stopMenuAutoSaveOnFocusLoss: (() => void) | undefined;
let stopMenuClose: (() => void) | undefined;
let stopMenuEdit: (() => void) | undefined;

function onPageUnload(event: BeforeUnloadEvent) {
  if (!hasUnsavedEditors()) return;
  event.preventDefault();
  event.returnValue = "";
}

async function currentWindow() {
  return getCurrentWindow();
}

async function minimizeWindow() {
  if (!inTauri()) return;
  try {
    await (await currentWindow()).minimize();
  } catch {
    // Browser preview has no native window chrome.
  }
}

async function toggleMaximizeWindow() {
  if (!isWindows) return;
  try {
    const window = await currentWindow();
    await window.toggleMaximize();
    maximized.value = await window.isMaximized();
  } catch {
    // Browser preview has no native window chrome.
  }
}

function toggleLanguagePicker() {
  if (languagePickerOpen.value) {
    languagePickerOpen.value = false;
    languageAnchor.value = null;
    return;
  }
  languageAnchor.value = languageButton.value?.getBoundingClientRect() ?? null;
  languagePickerOpen.value = Boolean(languageAnchor.value);
}

function onSelectLanguage(id: string) {
  editorStatus.choose(id);
  languagePickerOpen.value = false;
  languageAnchor.value = null;
}

function openStatusMenu(kind: "indent" | "eol", event: MouseEvent) {
  const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
  statusMenu.value = { x: rect.left, y: rect.top, kind };
}

function onStatusMenuSelect(id: string) {
  const kind = statusMenu.value?.kind;
  statusMenu.value = null;
  if (kind === "eol" && (id === "LF" || id === "CRLF")) {
    editorStatus.requestDocument({ type: "eol", eol: id });
  }
  if (kind === "indent") {
    if (id === "tabs-4") editorStatus.requestDocument({ type: "indent", insertSpaces: false, tabSize: 4 });
    if (id === "spaces-2") editorStatus.requestDocument({ type: "indent", insertSpaces: true, tabSize: 2 });
    if (id === "spaces-4") editorStatus.requestDocument({ type: "indent", insertSpaces: true, tabSize: 4 });
    if (id === "spaces-8") editorStatus.requestDocument({ type: "indent", insertSpaces: true, tabSize: 8 });
  }
}

watch(
  () => route.path,
  () => {
    languagePickerOpen.value = false;
    languageAnchor.value = null;
    statusMenu.value = null;
    railDrawerOpen.value = false;
    moreOpen.value = false;
  },
);

async function quitWindow() {
  forceQuit = true;
  await flushStorage();
  const windowRef = await currentWindow();
  try {
    await windowRef.destroy();
  } catch {
    try {
      await windowRef.close();
    } catch {
      forceQuit = false;
    }
  }
}

let closeShortcutBusy = false;

async function handleCloseShortcut() {
  if (closeShortcutBusy || closing) return;
  closeShortcutBusy = true;
  try {
    const handled = await closeFocusedSurface();
    if (!handled) await closeWindow();
  } finally {
    closeShortcutBusy = false;
  }
}

function onCloseShortcut(event: KeyboardEvent) {
  if (event.isComposing || event.altKey || event.shiftKey) return;
  if (!(event.metaKey || event.ctrlKey) || event.code !== "KeyW") return;
  event.preventDefault();
  event.stopPropagation();
  void handleCloseShortcut();
}

function onTaskCreateShortcut(event: KeyboardEvent) {
  if (event.isComposing || !event.altKey || event.metaKey || event.ctrlKey || event.shiftKey) return;
  if (event.code !== "KeyC") return;
  const target = event.target;
  if (target instanceof HTMLElement && target.closest("input, textarea, select, [contenteditable='true']")) return;
  event.preventDefault();
  if (remote.locked("taskCreate")) return;
  store.openTaskCreate("todo", { omitSource: true });
}

async function closeWindow() {
  if (closing || !inTauri()) return;
  closing = true;
  try {
    if (hasUnsavedEditors()) {
      if (!(await confirmLeaveUnsavedEditors())) return;
    } else if (!(await confirmDialog(t("app.closeConfirm"), { type: "warning", primary: t("app.close") }))) {
      return;
    }
    await quitWindow();
  } catch {
    // Browser preview has no native window chrome.
  } finally {
    closing = false;
  }
}

const projectsNavTo = ref(lastProjectsPath());

watch(
  () => route.path,
  (path) => {
    rememberAppRoute(path);
    rememberProjectsPath(path);
    if (path === "/projects" || path.startsWith("/projects/")) projectsNavTo.value = path;
  },
  { immediate: true },
);

const primary = computed(() => [
  { to: projectsNavTo.value, match: "/projects", label: t("nav.projects"), icon: FolderKanban },
  { to: "/inbox", label: t("nav.inbox"), icon: Inbox },
  {
    to: "/tasks",
    label: t("nav.tasks"),
    icon: ListTodo,
    action: remote.locked("taskCreate") ? undefined : { tip: t("tasks.createShortcut"), run: () => store.openTaskCreate() },
  },
  ...(import.meta.env.DEV
    ? [{ to: "/workflows", label: t("nav.workflows"), icon: GitBranch }]
    : []),
  { to: "/testing", label: t("nav.testing"), icon: FlaskConical },
  { to: "/automation", label: t("nav.automation"), icon: Workflow },
  { to: "/agents", label: t("nav.agents"), icon: Bot },
  { to: "/squads", label: t("nav.squads"), icon: Users },
  { to: "/stats", label: t("nav.stats"), icon: BarChart3 },
].filter(
  (item) =>
    !remote.isRemote ||
    REMOTE_PRIMARY.has(item.match ?? item.to) ||
    REMOTE_PAGES.some((page) => item.to === `/${page}` && remote.pageVisible(page)),
));

const inboxUnread = computed(() =>
  unreadTotal(withoutDelegatedUnread(store.data?.inbox ?? [], store.data?.tasks ?? [])),
);

function isNavActive(item: { to: string; match?: string }) {
  const base = item.match ?? item.to;
  return route.path === base || route.path.startsWith(`${base}/`);
}

const navGroups = computed(() => [
  {
    label: t("app.navGroup.workspace"),
    items: primary.value.map((item) => ({
      id: item.match ?? item.to,
      label: item.label,
      icon: item.icon,
      to: item.to,
      active: isNavActive(item),
      badge: item.to === "/inbox" && inboxUnread.value ? unreadBadgeLabel(inboxUnread.value) : undefined,
      title: navCollapsed.value ? item.label : undefined,
      action: "action" in item ? item.action : undefined,
    })),
  },
  {
    label: t("app.navGroup.config"),
    items: config.value.map((item) => ({
      id: item.to,
      label: item.label,
      icon: item.icon,
      to: item.to,
      active: isNavActive(item),
      badge: item.to === "/remote" && remote.pendingCount ? unreadBadgeLabel(remote.pendingCount) : undefined,
      title: navCollapsed.value ? item.label : undefined,
    })),
  },
]);

/* 紧凑级别：底部标签与「更多」抽屉都从 navGroups 取，与侧栏同源 */
const tabItems = computed(() => {
  const items = navGroups.value.flatMap((group) => group.items);
  return SHELL_TAB_IDS.flatMap((id) => items.filter((item) => item.id === id));
});
const drawerGroups = computed(() =>
  navGroups.value
    .map((group) => ({ ...group, items: group.items.filter((item) => !SHELL_TAB_IDS.includes(item.id)) }))
    .filter((group) => group.items.length),
);
const moreActive = computed(() => moreOpen.value || !tabItems.value.some((item) => item.active));
const moreBadge = computed(() => (remote.pendingCount ? unreadBadgeLabel(remote.pendingCount) : undefined));

function onNavSelect(item: SideNavItem) {
  if (item.to) markMenuNavigation(router, item.to);
}

const config = computed(() => [
  { to: "/runtimes", label: t("nav.runtimes"), icon: Boxes },
  { to: "/skills", label: t("nav.skills"), icon: Sparkles },
  { to: "/mcp", label: t("nav.mcp"), icon: Network },
  { to: "/extensions", label: t("nav.extensions"), icon: Blocks },
  ...(import.meta.env.DEV
    ? [{ to: "/preview", label: t("nav.preview"), icon: Palette }]
    : []),
  { to: "/channels", label: t("nav.channels"), icon: MessagesSquare },
  { to: "/remote", label: t("nav.remote"), icon: MonitorSmartphone },
  { to: "/settings", label: t("nav.settings"), icon: Settings },
].filter((item) => !remote.isRemote || item.to === "/remote"));

async function restoreImmersiveTitlebar() {
  if (!isWindows) return;
  try {
    await (await currentWindow()).setDecorations(false);
  } catch {
    // Browser preview has no native window chrome.
  }
}

onMounted(async () => {
  startOsFileDrop();
  startRunningTerminalWatch();
  startTerminalCtlWatch();
  startSurfaceCtlWatch();
  startTestCtlWatch();
  store.initialize();
  void remote.start();
  // 设置页、store 初始化都会直接改 data-theme，这里统一监听以同步标题栏图标。
  themeObserver = new MutationObserver(() => {
    documentTheme.value = document.documentElement.dataset.theme === "light" ? "light" : "dark";
  });
  themeObserver.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
  window.addEventListener("beforeunload", onPageUnload);
  window.addEventListener("keydown", onCloseShortcut, true);
  window.addEventListener("keydown", onTaskCreateShortcut);
  stopUnsavedPrompt = onUnsavedPromptChange(() => {
    unsavedPrompt.value = getUnsavedPrompt();
  });
  stopConfirmDialog = onConfirmDialogChange(() => {
    confirmRequest.value = getConfirmDialogRequest();
  });
  try {
    stopMenuClose = await onAppEvent("menu-close", () => {
      void handleCloseShortcut();
    });
    stopMenuEdit = await onAppEvent<string>("menu-edit", ({ payload }) => {
      if (isEditCommand(payload)) runEditCommand(payload);
    });
    stopMenuWordWrap = await onAppEvent<boolean>("menu-word-wrap", async ({ payload }) => {
      try {
        await store.saveSettings({ wordWrap: String(payload) });
      } catch {
        // 菜单勾选已变；持久化失败时下次启动沿用旧值。
      }
    });
    stopMenuAutoSaveOnFocusLoss = await onAppEvent<boolean>("menu-auto-save-on-focus-loss", async ({ payload }) => {
      try {
        await store.saveSettings({ autoSaveOnFocusLoss: String(payload) });
      } catch {
        // 菜单勾选已变；持久化失败时下次启动沿用旧值。
      }
    });
  } catch {
    // Browser preview has no native menu.
  }
  if (!inTauri()) return;
  try {
    const windowRef = await currentWindow();
    stopWindowClose = await windowRef.onCloseRequested(async (event) => {
      if (forceQuit) return;
      event.preventDefault();
      await closeWindow();
    });
  } catch {
    // Browser preview has no native window chrome.
  }
  if (!isWindows) return;
  try {
    const window = await currentWindow();
    await restoreImmersiveTitlebar();
    maximized.value = await window.isMaximized();
    stopWindowResize = await window.onResized(async () => {
      maximized.value = await window.isMaximized();
    });
    const unlistenFocus = await window.onFocusChanged((focused) => {
      if (focused) void restoreImmersiveTitlebar();
    });
    const previous = stopWindowResize;
    stopWindowResize = () => {
      previous?.();
      unlistenFocus();
    };
  } catch {
    // Browser preview has no native window chrome.
  }
});
onBeforeUnmount(() => {
  themeObserver?.disconnect();
  window.removeEventListener("beforeunload", onPageUnload);
  window.removeEventListener("keydown", onCloseShortcut, true);
  window.removeEventListener("keydown", onTaskCreateShortcut);
  stopUnsavedPrompt?.();
  stopConfirmDialog?.();
  stopMenuClose?.();
  stopMenuEdit?.();
  stopMenuWordWrap?.();
  stopMenuAutoSaveOnFocusLoss?.();
  stopWindowClose?.();
  stopWindowResize?.();
  stopRailDismiss?.();
});
</script>

<template>
  <div
    class="app-shell"
    :class="{
      'is-macos': isMacOS,
      'is-windows': isWindows,
      'is-sidebar-collapsed': sidebarCollapsed || isRail,
      'is-sidebar-resizing': sidebarResizing,
    }"
    :style="{ '--shell-sidebar': `${shellSidebarPx}px` }"
  >
    <ShellAppBar
      v-if="isCompact"
      :title="appBarTitle"
      :back-crumb="backCrumb ?? null"
      :project-id="workbenchProjectId"
      :show-menu="!showBottomTabs"
      :menu-badge="moreBadge"
      @back="goBack"
      @menu="moreOpen = true"
    />
    <ShellTitlebar
      v-else
      :crumbs="titlebarCrumbs"
      :back-crumb="backCrumb ?? null"
      :project-id="workbenchProjectId"
      :theme="documentTheme"
      :window-controls="isWindows"
      :maximized="maximized"
      @back="goBack"
      @toggle-theme="toggleTheme"
      @minimize="minimizeWindow"
      @toggle-maximize="toggleMaximizeWindow"
      @close="closeWindow"
    />

    <SideNav
      v-if="!isCompact"
      ref="sideNav"
      :class="{ 'is-shell-overlay': railDrawerOpen }"
      :groups="navGroups"
      :collapsed="navCollapsed"
      :fixed-width="isRail"
      :aria-label="t('app.mainNav')"
      @select="onNavSelect"
      @resize-start="beginSidebarResize"
    >
      <template #footer>
        <RemoteHostSwitcher :collapsed="navCollapsed" />
        <UiTooltip
          v-if="!isMedium"
          placement="right"
          :content="navCollapsed ? t('app.expandSidebar') : t('app.collapseSidebar')"
        ><button
          type="button"
          class="nav-item sidebar-collapse"
          @click="toggleSidebar"
        >
          <PanelLeftOpen v-if="navCollapsed" :size="16" />
          <PanelLeftClose v-else :size="16" />
          <span class="nav-item-label">{{ t("app.collapseSidebar") }}</span>
        </button></UiTooltip>
      </template>
    </SideNav>

    <main ref="mainEl" class="main-content vs-scroll">
      <div v-if="store.loading" class="empty">{{ t("app.loading") }}</div>
      <div v-else-if="store.error" class="error-card">{{ store.error }}</div>
      <RouterView v-else v-slot="{ Component }">
        <!-- 按 path 缓存页面，切侧栏菜单不丢滚动/表单；上限防止无限涨内存 -->
        <keep-alive :max="24">
          <component :is="Component" :key="viewCacheKey" />
        </keep-alive>
      </RouterView>
    </main>
    <ShellBottomTabs
      v-if="showBottomTabs"
      :items="tabItems"
      :more-active="moreActive"
      :more-badge="moreBadge"
      @select="onNavSelect"
      @more="moreOpen = !moreOpen"
    />
    <ShellMoreDrawer
      :open="moreOpen"
      :groups="drawerGroups"
      :theme="documentTheme"
      :can-create-task="!remote.locked('taskCreate')"
      @close="moreOpen = false"
      @select="onNavSelect"
      @toggle-theme="toggleTheme"
      @create-task="store.openTaskCreate()"
    />

    <!-- 工作台、收件箱、任务详情自带聊天：只隐藏不销毁，避免切走后再开气泡回到最早提问 -->
    <FloatingChat :hidden="hideFloatingChat" />
    <!-- Canvas 页面的 iframe 都在这一层（keep-alive 外面），切走页面也保持连接 -->
    <CanvasFrameHost />
    <SessionRawDataHost />
    <UpdateNotification />
    <UiToastHost />
    <UnsavedChangesDialog
      v-if="unsavedPrompt"
      :title="unsavedPrompt.title"
      :message="unsavedPrompt.message"
      @save="finishUnsavedPrompt('save')"
      @discard="finishUnsavedPrompt('discard')"
      @cancel="finishUnsavedPrompt('cancel')"
    />
    <UiConfirmDialog
      v-if="confirmRequest"
      :request="confirmRequest"
      @resolve="finishConfirmDialog"
    />
    <RemoteDisconnectDialog />
    <TaskCreateDialog
      v-if="store.taskCreateOpen"
      :initial-status="store.taskCreateStatus"
      :lock-status="store.taskCreateLockStatus"
      @close="store.closeTaskCreate()"
    />
    <footer v-if="showStatusbar" class="statusbar">
      <div class="statusbar-end">
        <UiTooltip
          v-if="showEditorStatus && editorStatus.blameLabel"
          :content="editorStatus.blameTitle"
        >
          <span class="statusbar-item">{{ editorStatus.blameLabel }}</span>
        </UiTooltip>
        <UiTooltip :content="t('app.gotoLine')"><button
          v-if="showEditorStatus"
          type="button"
          class="statusbar-item"
         
          @click="editorStatus.requestDocument({ type: 'goto' })"
        >
          {{ editorStatus.positionLabel }}
        </button></UiTooltip>
        <UiTooltip v-if="showEditorStatus" :content="t('app.encoding')">
          <span class="statusbar-item">{{ editorStatus.encoding }}</span>
        </UiTooltip>
        <UiTooltip :content="t('app.eol')"><button
          v-if="showEditorStatus"
          type="button"
          class="statusbar-item"
         
          @click="openStatusMenu('eol', $event)"
        >
          {{ editorStatus.eol }}
        </button></UiTooltip>
        <UiTooltip :content="t('app.indent')"><button
          v-if="showEditorStatus"
          type="button"
          class="statusbar-item"
         
          @click="openStatusMenu('indent', $event)"
        >
          {{ editorStatus.indentText }}
        </button></UiTooltip>
        <UiTooltip :content="t('app.languageMode')"><button
          v-if="showEditorLanguage"
          ref="languageButton"
          type="button"
          class="statusbar-item"
         
          @click="toggleLanguagePicker"
        >
          {{ editorStatus.languageLabel }}
        </button></UiTooltip>
        <UiTooltip v-if="showEditorStatus" :content="editorZoomLabel">
          <span class="statusbar-item">{{ editorZoomLabel }}</span>
        </UiTooltip>
        <TerminalActivity v-if="statusbarFull" />
        <RunningStatus />
        <RemoteStatusItem />
      </div>
    </footer>
    <RemotePairingDialog v-if="remote.can('remoteAdmin')" />
    <RemoteApprovalWait />
    <EditorLanguagePicker
      v-if="languagePickerOpen && languageAnchor"
      :languages="editorStatus.languages"
      :current-id="editorStatus.languageId"
      :has-override="editorStatus.hasOverride"
      :anchor="languageAnchor"
      @select="onSelectLanguage"
      @close="languagePickerOpen = false"
    />
    <ContextMenu
      v-if="statusMenu"
      :x="statusMenu.x"
      :y="statusMenu.y - 8"
      :items="statusMenu.kind === 'indent' ? indentMenuItems : eolMenuItems"
      @select="onStatusMenuSelect"
      @close="statusMenu = null"
    />
    <RunLogHost />
    <DeviceFloat />
  </div>
</template>
