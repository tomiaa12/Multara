<script setup lang="ts">
import { appStorage } from "../../utils/safe-storage";
import { computed, nextTick, onActivated, onBeforeUnmount, onDeactivated, onMounted, ref, watch } from "vue";
import { useRoute } from "vue-router";
import { createDragFrame } from "../../ui/drag-frame";
import { vMotion } from "../../ui/motion";
import type { EditorSelectionContext, FileContent, Workspace } from "../../domain/types";
import type * as Monaco from "monaco-editor";
import { useInboxEditor } from "./use-inbox-editor";
import { t } from "../../i18n";
import * as backend from "../../services/backend";
import type { TerminalProfile } from "../../services/backend";
import * as explorerBackend from "../../services/explorer-backend";
import { detectIndent } from "../../editor/eol";
import { currentDocumentTheme, monacoThemeName } from "../../editor/monaco-workspace";
import { parseExplorerSettings } from "../../components/workbench/explorer/explorer-settings";
import { createRefreshScheduler } from "../../components/workbench/refresh-scheduler";
import SourceControlPanel from "../../components/SourceControlPanel.vue";
import ScmHistoryListView from "../../components/scm/ScmHistoryListView.vue";
import UiPaneView from "../../components/ui/UiPaneView.vue";
import CommitMultiDiffEditor, { type CommitDiffFile } from "../../components/scm/CommitMultiDiffEditor.vue";
import { stubCommitDiffFile } from "../../components/scm/commit-multi-diff-load";
import GitDiffEditor from "../../components/scm/GitDiffEditor.vue";
import FileTypeIcon from "../../components/FileTypeIcon.vue";
import Codicon from "../../components/ui/Codicon.vue";
import ContextMenu, { type ContextMenuItem } from "../../components/ui/ContextMenu.vue";
import UiButton from "../../components/ui/UiButton.vue";
import UiTooltip from "../../components/ui/UiTooltip.vue";
import EditorTabButton from "../../components/workbench/EditorTabButton.vue";
import EditorWithDiff from "../../components/workbench/EditorWithDiff.vue";
import MediaPreview from "../../components/workbench/MediaPreview.vue";
import MarkdownPreview from "../../components/workbench/MarkdownPreview.vue";
import MarkdownSourceSwitch from "../../components/workbench/MarkdownSourceSwitch.vue";
import { isMarkdownFile } from "../../components/workbench/markdown-source";
import SearchView from "../../components/workbench/SearchView.vue";
import TerminalPanel from "../../components/workbench/TerminalPanel.vue";
import { terminalSelectionContext } from "../../components/workbench/terminal-selection";
import WorkspaceFileTree from "../../components/workbench/WorkspaceFileTree.vue";
import WorkspaceExplorer from "../../components/workbench/WorkspaceExplorer.vue";
import type { ExplorerItem } from "../../components/workbench/explorer/use-explorer";
import { fileNameOf, joinWorkPath, workspaceMode, workspaceModeHint, workspaceModeLabel, workspaceSubtitle } from "../../components/workbench/workspace-mode";
import { fileUrlFromPath } from "./inbox-browser-links";
import { railGitWorkspaces } from "../../components/scm/merge-targets";
import { isPreviewMedia, loadScmDiff, scmDiffId, scmOpensAsFile } from "../../components/workbench/scm-diff";
import type { ScmOpenChangesPayload, ScmOpenTarget } from "../../components/workbench/scm-groups";
import { isAbsoluteFsPath, matchLongestWorkspaceRoot, normalizeFsPath } from "../../components/workbench/workspace-file-location";
import { isCanvasEnabled } from "../../components/chat/genui/block";
import { splitWorkspacePaths } from "../../components/chat/workspace-path";
import { Brain } from "@lucide/vue";
import ProjectMemoryPanel from "../../components/workbench/ProjectMemoryPanel.vue";
import WorkspaceWorkbench from "../../components/WorkspaceWorkbench.vue";
import { useAppStore } from "../../stores/app";
import {
  handleBrowserTabCtl,
  registerSurfaceCtl,
  type BrowserTabHost,
  type SurfaceCtlPayload,
  type SurfaceCtlResult,
} from "../../stores/surface-ctl";
import {
  activeTerminalSessionId,
  killTerminalSession,
  openTerminalSession,
  patchTerminalSession,
  reorderTerminalSessions,
  selectTerminalSession,
  terminalSessions,
} from "../../stores/terminal-sessions";
import { readProjectTerminalOpen, writeProjectTerminalOpen } from "../../stores/terminal-layout";
import { allowTerminalFocus, resolveTerminalRevealTab } from "../../stores/terminal-reveal";
import { inboxBrowserLinks } from "./inbox-browser-links";
import { placeEditorTab } from "./editor-tabs";
import DevicePanel from "../../components/workbench/DevicePanel.vue";
import { deviceFloat, floatDevice, takeDockedDevice } from "../../stores/device-float";
import DeviceIcon from "../../components/workbench/DeviceIcon.vue";
import { devicePlatformOf, deviceTabIcon } from "../../components/workbench/device-tab-icon";
import InboxBrowser from "./InboxBrowser.vue";
import InboxCanvas from "./InboxCanvas.vue";
import WorkflowOutcome from "../../components/workflow/WorkflowOutcome.vue";
import UncommittedChanges from "./UncommittedChanges.vue";
import TaskIssueSide from "../TaskIssueSide.vue";
import {
  INBOX_FILES_OPEN_KEY,
  INBOX_FILES_WIDTH_KEY,
  INBOX_PANEL_WIDTH_KEY,
  INBOX_SURFACES_KEY,
  INBOX_FILES_MIN_WIDTH,
  INBOX_TOOL_MIN_WIDTH,
  createInboxSurfaceTab,
  readInboxFilesWidth,
  readInboxPanelWidth,
  readInboxSurfaces,
  type InboxSurfaceId,
  type InboxSurfaceTab,
} from "./inbox-tool";

type EditorTab = {
  key: string;
  workspaceId: string;
  path: string;
  name: string;
  pinned: boolean;
  content: string;
  original: string;
  language: string;
  readOnly: boolean;
  emptyFiles?: boolean;
  diff: { id: string; original: string; modified: string; binary: boolean; language: string } | null;
  commitFiles: CommitDiffFile[] | null;
  commitTargets?: ScmOpenTarget[] | null;
  commitId: string;
};

const TERMINAL_MIN_HEIGHT = 120;
const TERMINAL_HEIGHT_KEY = "multara.panel.terminalHeight";

const props = withDefaults(defineProps<{
  projectId?: string;
  workspaces: Workspace[];
  workspaceId: string;
  sessionId: string;
  /** 需求才有更改和文件，任务才有属性侧栏。工作流运行页用产物、需求、浏览器和终端。 */
  kind: "project" | "task" | "chat" | "workflow";
  taskId: string | null;
  runId?: string;
  workflowId?: string;
  /** 除 sessionId 外，这些会话的界面操作也落到这套侧栏。 */
  extraSessionIds?: string[];
  /** 悬浮按钮挂到哪个容器。 */
  floatHostSelector?: string;
  /** 内嵌浏览器诊断日志里的来源，例如收件箱、执行。 */
  logLabel?: string;
  manageUnsaved?: boolean;
}>(), { manageUnsaved: true });

const emit = defineEmits<{
  "pick-workspace": [id: string];
  layout: [payload: { content: boolean; files: boolean; width: number; terminal: boolean }];
  mergeFocus: [payload: { inboxItemId: string | null; workspaceId: string; sessionId: string }];
  addToChat: [context: EditorSelectionContext];
}>();

const store = useAppStore();
const panelWidth = ref(readInboxPanelWidth());
const gitBarOpen = ref(false);
type GitSideDiff = { id: string; original: string; modified: string; binary: boolean; language: string };
const gitPreview = ref<{
  workspaceId: string;
  path: string;
  language: string;
  content: string;
  original: string;
  readOnly: boolean;
  diff: GitSideDiff | null;
  commitFiles: CommitDiffFile[] | null;
  commitTargets?: ScmOpenTarget[] | null;
  commitId: string;
} | null>(null);
const filesWidth = ref(readInboxFilesWidth());
const markdownModes = ref<Record<string, "preview" | "source">>({});
const filePreview = ref<{
  workspaceId: string;
  path: string;
  language: string;
  content: string;
  original: string;
  readOnly: boolean;
  media?: FileContent["media"];
  diff: GitSideDiff | null;
} | null>(null);
const filePreviewMedia = computed(() => {
  const media = filePreview.value?.media;
  return isPreviewMedia(media) ? media : "";
});
const fileLine = ref(0);
const fileHistoryEpoch = 0;
const lineHistoryView = ref<{ setExpanded: (value: boolean) => void } | null>(null);
const fileHistoryView = ref<{ setExpanded: (value: boolean) => void } | null>(null);
let fileCursor: { dispose: () => void } | null = null;
const useWorkbenchEditor = computed(() => props.kind !== "workflow");
const workbenchEditor = ref<{
  openEditorFile: (workspaceId: string, path: string, options?: { pin?: boolean; start?: number; end?: number }) => Promise<void>;
  openSourceControlChange: (target: ScmOpenTarget) => Promise<void>;
  openSourceControlChanges: (payload: ScmOpenChangesPayload) => Promise<void>;
  compareWithSaved: (item: ExplorerItem) => Promise<void>;
  compareTreeFiles: (left: ExplorerItem, right: ExplorerItem) => Promise<void>;
  closeAllEditorTabs: () => Promise<unknown> | unknown;
  confirmLeave: () => Promise<boolean>;
} | null>(null);
const workbenchOpen = ref(false);
const workbenchHadTabs = ref(false);
const workbenchFile = ref<{ workspaceId: string; path: string } | null>(null);
const fileHistoryWorkspaceId = computed(() => {
  if (useWorkbenchEditor.value && workbenchFile.value?.workspaceId) return workbenchFile.value.workspaceId;
  const tab = activeEditor.value;
  if (tab && !tab.emptyFiles && tab.workspaceId) return tab.workspaceId;
  return filePreview.value?.workspaceId
    || props.workspaces.find((item) => item.kind === "git")?.id
    || "";
});
const historyPath = computed(() => {
  if (useWorkbenchEditor.value && workbenchFile.value?.path) return workbenchFile.value.path;
  const tab = activeEditor.value;
  if (tab && !tab.emptyFiles && tab.path) return tab.path;
  return filePreview.value?.path || "";
});
const filesWanted = ref(false);
const filesTabOpen = ref(false);
const filesHostActive = ref(false);
const railTabsEl = ref<HTMLElement | null>(null);
let railTabsObserver: ResizeObserver | null = null;
const memoryTab = ref(false);
const memoryProjectId = computed(() => props.projectId ?? railProjectId.value);
const memoryActive = computed(() => memoryTab.value && filesHostActive.value);
const railProjectId = computed(
  () => props.workspaces.find((item) => item.id === props.workspaceId)?.projectId
    ?? props.workspaces[0]?.projectId
    ?? "",
);
const gitWorkspaces = computed(() => railGitWorkspaces(
  props.workspaces,
  store.data?.workspaces ?? [],
  store.data?.mergeSessions,
));
const terminalOpen = ref(readProjectTerminalOpen("inbox", railProjectId.value));
const surfaces = ref<InboxSurfaceTab[]>(props.kind === "workflow" || props.kind === "task" ? [] : readInboxSurfaces());
const editorTabs = ref<EditorTab[]>([]);
const activeEditorKey = ref("");
const activeSurfaceKey = ref("");
const browserRequest = ref("");
const browserRequestTarget = ref("");
const terminalHeight = ref(readTerminalHeight());
const profiles = ref<TerminalProfile[]>([]);
const defaultProfile = ref(appStorage.getItem("multara.terminal.defaultProfile") || "");
const terminalPick = ref(false);
const terminalPickQuery = ref("");
const terminalPickIndex = ref(0);
const terminalPickInput = ref<HTMLInputElement | null>(null);
const terminalPickEl = ref<HTMLElement | null>(null);
const pendingTerminalProfile = ref<string | undefined>();
const terminalPickChoices = computed(() => {
  const query = terminalPickQuery.value.trim().toLowerCase();
  return props.workspaces.filter((item) => {
    if (!query) return true;
    const path = item.workPath || item.sourcePath;
    return item.name.toLowerCase().includes(query) || path.toLowerCase().includes(query);
  });
});

const workspace = computed(() => props.workspaces.find((item) => item.id === props.workspaceId) ?? props.workspaces[0] ?? null);
const openWorkspaceIds = ref(new Set<string>());
const links = computed(() => inboxBrowserLinks(store.messages[props.sessionId]));
const activeEditor = computed(() => editorTabs.value.find((tab) => tab.key === activeEditorKey.value) ?? null);
const activeSurface = computed(() => surfaces.value.find((item) => item.key === activeSurfaceKey.value) ?? null);
const hostTabActive = computed(() => Boolean(activeSurface.value) || filesHostActive.value);
const fileTabActive = computed(() => {
  if (hostTabActive.value) return false;
  if (useWorkbenchEditor.value) return workbenchOpen.value;
  return Boolean(activeEditor.value);
});
const filesVisible = computed(() => fileTabActive.value && filesWanted.value);
const gitSideVisible = computed(() =>
  useWorkbenchEditor.value
  && fileTabActive.value
  && gitBarOpen.value
  && !filesVisible.value,
);
const hostSideVisible = computed(() => filesHostActive.value || filesVisible.value || gitSideVisible.value);
const contentVisible = computed(() => {
  if (activeSurface.value || filesTabOpen.value) return true;
  if (useWorkbenchEditor.value) return workbenchOpen.value || filesWanted.value;
  return Boolean(activeEditor.value);
});
const stageOpen = computed(() => contentVisible.value);
const sessions = computed(() => {
  const ids = new Set(props.workspaces.map((item) => item.id));
  return terminalSessions.value.filter((item) => ids.has(item.workspaceId));
});
const activeTerminalId = computed(() => {
  if (sessions.value.some((item) => item.id === activeTerminalSessionId.value)) return activeTerminalSessionId.value;
  return sessions.value[0]?.id ?? "";
});
const theme = computed(() => monacoThemeName(currentDocumentTheme()));
const indent = computed(() => detectIndent(
  isPreviewMedia(filePreview.value?.media) ? "" : (activeEditor.value?.content || filePreview.value?.content || ""),
));

const shownMarkdown = computed(() => {
  const tab = activeEditor.value;
  if (!tab) return null;
  if (tab.emptyFiles) {
    const preview = filePreview.value;
    if (!preview || preview.diff || !isMarkdownFile(preview)) return null;
    return preview;
  }
  if (tab.diff || tab.commitFiles?.length || !isMarkdownFile(tab)) return null;
  return tab;
});

const markdownMode = computed(() => {
  const file = shownMarkdown.value;
  if (!file) return "source";
  return markdownModes.value[`${file.workspaceId}\n${file.path}`] ?? "source";
});

function setMarkdownMode(mode: "preview" | "source") {
  const file = shownMarkdown.value;
  if (!file) return;
  markdownModes.value = { ...markdownModes.value, [`${file.workspaceId}\n${file.path}`]: mode };
}

function openMarkdownLink(path: string) {
  const file = shownMarkdown.value;
  if (!file?.workspaceId) return;
  void openFile(file.workspaceId, path, true);
}
const gitIndent = computed(() => detectIndent(gitPreview.value?.content ?? ""));
const stickyScroll = computed(() => store.data?.settings.stickyScroll !== "false");
const wordWrap = computed(() => store.data?.settings.wordWrap === "true");

/** 与编码模式一致：磁盘变更后刷新右侧 Git / 更改。 */
type GitRefreshable = { refresh: () => Promise<void> };
const sourceControlPanel = ref<GitRefreshable | null>(null);
const sourceControlSidebar = ref<GitRefreshable | null>(null);
const uncommittedChanges = ref<GitRefreshable | null>(null);
/** 组件在 surfaces 的 v-for 里，用函数 ref 避免 Vue 3.5 把 ref 收成数组。 */
function bindSourceControlPanel(el: unknown) {
  sourceControlPanel.value = (el as GitRefreshable | null) ?? null;
}
function bindSourceControlSidebar(el: unknown) {
  sourceControlSidebar.value = (el as GitRefreshable | null) ?? null;
}
function bindUncommittedChanges(el: unknown) {
  uncommittedChanges.value = (el as GitRefreshable | null) ?? null;
}
const gitWatchOwner = `inbox-git-${Math.random().toString(36).slice(2)}`;
const watcherExcludes = computed(() =>
  Object.entries(parseExplorerSettings(store.data?.settings.explorerSettings).watcherExclude)
    .filter(([, enabled]) => enabled === true)
    .map(([pattern]) => pattern)
    .sort(),
);

const visibleGitPanel = computed(() => {
  if (!railActive.value || !stageOpen.value) return null;
  if (gitSideVisible.value) return sourceControlSidebar.value;
  if (activeSurface.value?.kind === "changes") return sourceControlPanel.value;
  if (activeSurface.value?.kind === "uncommitted") return uncommittedChanges.value;
  return null;
});

async function refreshGitViews() {
  if (document.visibilityState !== "hidden") await visibleGitPanel.value?.refresh();
}

const gitChangeRefreshScheduler = createRefreshScheduler(refreshGitViews, {
  isFocused: () => document.visibilityState !== "hidden",
});
let gitWatchUnlisten: (() => void) | null = null;
let gitWatchDisposed = false;

const FLOAT_EDGE = 0;
const FLOAT_DRAG_THRESHOLD = 4;
const FLOAT_KEY = "multara.inbox.float";
const floatTop = ref<number | null>(readFloatTop());
const floatEl = ref<HTMLElement | null>(null);
const floatDragging = ref(false);
let floatDrag: { y: number; top: number; moved: boolean } | null = null;
let floatHostObserver: ResizeObserver | null = null;

function readFloatTop() {
  try {
    const raw = JSON.parse(appStorage.getItem(FLOAT_KEY) || "null");
    if (typeof raw === "number") return raw;
    if (raw && typeof raw.y === "number") return raw.y;
  } catch {
    return null;
  }
  return null;
}

function floatHost() {
  return document.querySelector(props.floatHostSelector || ".inbox-detail.chat-surface");
}

function floatHeader(host: HTMLElement) {
  const direct = host.querySelector(":scope > .chat-surface-header, :scope > .run-header");
  if (direct instanceof HTMLElement) return direct;
  const nested = host.querySelector(".chat-surface-header");
  if (nested instanceof HTMLElement) return nested;
  return null;
}

function headerOffset(host: HTMLElement) {
  return floatHeader(host)?.offsetHeight ?? 0;
}

function clampFloatTop(top: number, host: HTMLElement, nav: HTMLElement) {
  const min = headerOffset(host);
  const max = Math.max(min, host.clientHeight - nav.offsetHeight);
  return Math.min(Math.max(min, top), max);
}

function keepFloatInside() {
  const host = floatHost();
  const nav = floatEl.value;
  if (!(host instanceof HTMLElement) || !nav) return;
  const next = clampFloatTop(floatTop.value ?? headerOffset(host), host, nav);
  if (next === floatTop.value) return;
  floatTop.value = next;
  appStorage.setItem(FLOAT_KEY, JSON.stringify(next));
}

const floatStyle = computed(() => {
  const host = floatHost();
  const min = host instanceof HTMLElement ? headerOffset(host) : 0;
  let top = floatTop.value === null ? min : Math.max(min, floatTop.value);
  const nav = floatEl.value;
  if (host instanceof HTMLElement && nav) top = clampFloatTop(top, host, nav);
  const dockedToPage = props.floatHostSelector === ".task-detail-page";
  const right = dockedToPage && stageOpen.value ? panelWidth.value : FLOAT_EDGE;
  return { top: `${top}px`, right: `${right}px` };
});

function floatNav(event: PointerEvent) {
  const handle = event.currentTarget;
  if (!(handle instanceof HTMLElement)) return null;
  const nav = handle.parentElement;
  if (!(nav instanceof HTMLElement)) return null;
  return { handle, nav };
}

function onFloatDown(event: PointerEvent) {
  if (event.button !== 0) return;
  const nodes = floatNav(event);
  const host = floatHost();
  if (!nodes || !(host instanceof HTMLElement)) return;
  event.preventDefault();
  floatEl.value = nodes.nav;
  const hostRect = host.getBoundingClientRect();
  const navRect = nodes.nav.getBoundingClientRect();
  floatDrag = {
    y: event.clientY,
    top: navRect.top - hostRect.top,
    moved: false,
  };
  nodes.handle.setPointerCapture(event.pointerId);
}

function onFloatMove(event: PointerEvent) {
  const nodes = floatNav(event);
  const host = floatHost();
  if (!floatDrag || !nodes || !(host instanceof HTMLElement)) return;
  event.preventDefault();
  const dy = event.clientY - floatDrag.y;
  if (!floatDrag.moved && Math.abs(dy) < FLOAT_DRAG_THRESHOLD) return;
  floatDrag.moved = true;
  floatDragging.value = true;
  document.body.classList.add("is-dragging-inbox-float");
  window.getSelection()?.removeAllRanges();
  floatTop.value = clampFloatTop(floatDrag.top + dy, host, nodes.nav);
}

function onFloatUp() {
  if (floatDrag?.moved && floatTop.value !== null) appStorage.setItem(FLOAT_KEY, JSON.stringify(floatTop.value));
  floatDrag = null;
  floatDragging.value = false;
  document.body.classList.remove("is-dragging-inbox-float");
}

function watchFloatHost() {
  floatHostObserver?.disconnect();
  floatHostObserver = null;
  const host = floatHost();
  if (!(host instanceof HTMLElement)) return;
  floatHostObserver = new ResizeObserver(() => keepFloatInside());
  floatHostObserver.observe(host);
  const header = floatHeader(host);
  if (header) floatHostObserver.observe(header);
  keepFloatInside();
}

const surfaceLabel: Record<InboxSurfaceId, string> = {
  changes: "workbench.git",
  uncommitted: "inbox.tool.uncommitted",
  browser: "inbox.tool.browser",
  device: "workbench.deviceTab",
  search: "workbench.search",
  details: "tasks.propertiesPanel",
  canvas: "canvas.surface",
  requirements: "workflow.outcome.tasks",
};

function surfaceAllowed(id: InboxSurfaceId) {
  if (id === "canvas") {
    return isCanvasEnabled(store.data?.settings);
  }
  if (id === "requirements") return props.kind === "workflow";
  if (id === "details") return props.kind === "task";
  if (id === "changes" || id === "uncommitted") return props.kind === "project";
  return true;
}

const visibleSurfaces = computed(() => surfaces.value.filter((item) => surfaceAllowed(item.kind)));

const ADD_TABS = [
  { id: "browser", label: "inbox.tool.browser", icon: "globe" },
  { id: "device", label: "workbench.deviceTab", icon: "device-mobile" },
  { id: "search", label: "workbench.search", icon: "search" },
] as const;

function addTerminalSelectionToChat(payload: { text: string; startLine: number; endLine: number }) {
  const tab = sessions.value.find((item) => item.id === activeTerminalId.value);
  const context = terminalSelectionContext(payload, tab, {
    workspaceId: props.workspaceId,
    title: t("workbench.terminalTab"),
  });
  if (context) emit("addToChat", context);
}

function readTerminalHeight() {
  const stored = Number(appStorage.getItem(TERMINAL_HEIGHT_KEY));
  if (stored >= TERMINAL_MIN_HEIGHT) return stored;
  return 240;
}

/** keep-alive 缓存时后台实例不抢布局 / 预览；真正销毁才走 onBeforeUnmount。 */
const railActive = ref(true);
watch(visibleGitPanel, (panel, _, onCleanup) => {
  if (!panel) return;
  const requestRefresh = () => gitChangeRefreshScheduler.request();
  requestRefresh();
  const poll = window.setInterval(requestRefresh, 5000);
  window.addEventListener("focus", requestRefresh);
  onCleanup(() => {
    window.clearInterval(poll);
    window.removeEventListener("focus", requestRefresh);
  });
}, { flush: "post" });


const fileEditor = useInboxEditor({
  files: () => useWorkbenchEditor.value ? [] : [
    ...editorTabs.value.filter((tab) => !tab.emptyFiles && !tab.diff && !tab.commitFiles),
    ...(filePreview.value && !filePreview.value.diff ? [filePreview.value] : []),
    ...(gitPreview.value && !gitPreview.value.diff && !gitPreview.value.commitFiles ? [gitPreview.value] : []),
  ],
  sessionId: () => props.sessionId,
  active: () => railActive.value,
  attach: (context) => emit("addToChat", context),
  saved: () => gitChangeRefreshScheduler.request(),
  manageUnsaved: props.manageUnsaved,
});
const editorError = fileEditor.error;

function writeLayout() {
  appStorage.setItem(INBOX_PANEL_WIDTH_KEY, String(panelWidth.value));
  appStorage.setItem(INBOX_FILES_WIDTH_KEY, String(filesWidth.value));
  if (props.kind !== "workflow" && props.kind !== "task") {
    appStorage.setItem(INBOX_FILES_OPEN_KEY, filesWanted.value ? "1" : "0");
    appStorage.setItem(INBOX_SURFACES_KEY, JSON.stringify(surfaces.value.map((item) => ({
      kind: item.kind,
      deviceId: item.deviceId,
      deviceName: item.deviceName,
      devicePlatform: item.devicePlatform,
    }))));
    appStorage.setItem("multara.inbox.activeSurface", activeSurface.value?.kind ?? "");
  }
  if (railProjectId.value) {
    writeProjectTerminalOpen("inbox", railProjectId.value, terminalOpen.value);
  }
  if (!railActive.value) return;
  emit("layout", {
    content: stageOpen.value,
    files: false,
    width: panelWidth.value,
    terminal: terminalOpen.value && sessions.value.length > 0,
  });
  void nextTick(keepFloatInside);
}

function applyGitWatch() {
  const ids = railActive.value ? props.workspaces.map((item) => item.id) : [];
  void explorerBackend
    .watchWorkspaces(gitWatchOwner, ids, watcherExcludes.value)
    .catch(() => undefined);
}

function tabDirty(tab: EditorTab) {
  if (tab.emptyFiles) return Boolean(filePreview.value && fileEditor.dirty(filePreview.value));
  return !tab.diff && !tab.commitFiles && tab.content !== tab.original;
}

function clearHostTab() {
  filesHostActive.value = false;
  activeSurfaceKey.value = "";
}

function scrollActiveRailTabIntoView() {
  const el = railTabsEl.value;
  if (!el) return;
  const active = el.querySelector<HTMLElement>(".editor-tab.active");
  if (!active) return;
  const item = active.closest(".ds-tooltip-trigger");
  const target = item instanceof HTMLElement ? item : active;
  const view = el.getBoundingClientRect();
  const rect = target.getBoundingClientRect();
  if (rect.left < view.left) el.scrollLeft -= view.left - rect.left;
  else if (rect.right > view.right) el.scrollLeft += rect.right - view.right;
}

function revealActiveRailTab() {
  void nextTick(() => scrollActiveRailTabIntoView());
}

function bindRailTabs() {
  const el = railTabsEl.value;
  railTabsObserver?.disconnect();
  railTabsObserver = null;
  if (!el) return;
  railTabsObserver = new ResizeObserver(() => scrollActiveRailTabIntoView());
  railTabsObserver.observe(el);
}

function activateEditor(tab: EditorTab) {
  activeEditorKey.value = tab.key;
  clearHostTab();
  writeLayout();
  revealActiveRailTab();
}

function onSelectFileTab() {
  clearHostTab();
  writeLayout();
  void nextTick(() => explorerPane.value?.revealOpenedFile());
}

const explorerPane = ref<{
  revealOpenedFile: () => Promise<void>;
  revealEntry: (workspaceId: string, path: string, isDirectory: boolean) => Promise<void>;
  handleDragOver: (event: DragEvent) => void;
  handleDrop: (event: DragEvent) => Promise<void>;
  handleNativeOsDrop: (event: Event) => void;
  onExplorerKeydown: (event: KeyboardEvent) => void;
} | null>(null);
const searchView = ref<{ findIn: (workspaceId: string, include: string) => void; focusSearch: () => void } | null>(null);
const tabMenu = ref<{ x: number; y: number; tab: EditorTab } | null>(null);

const explorerActiveFile = computed(() => {
  if (useWorkbenchEditor.value) return workbenchFile.value;
  const tab = activeEditor.value;
  if (!tab || tab.emptyFiles || !tab.workspaceId || !tab.path || tab.diff || tab.commitFiles) return null;
  return { workspaceId: tab.workspaceId, path: tab.path };
});

const explorerOpenFiles = computed(() => {
  if (useWorkbenchEditor.value) return workbenchFile.value ? [workbenchFile.value] : [];
  return editorTabs.value
    .filter((tab) => !tab.emptyFiles && tab.workspaceId && tab.path && !tab.diff && !tab.commitFiles)
    .map((tab) => ({ workspaceId: tab.workspaceId, path: tab.path }));
});

function onExplorerError(message: string) {
  fileEditor.error.value = message;
}

function bindSearchView(el: unknown) {
  searchView.value = (el as { findIn: (workspaceId: string, include: string) => void; focusSearch: () => void } | null) ?? null;
}

function explorerDirtyCount(workspaceId: string, path: string) {
  return editorTabs.value.filter((tab) =>
    tab.workspaceId === workspaceId
    && (tab.path === path || tab.path.startsWith(`${path}/`))
    && tabDirty(tab),
  ).length;
}

function closeEditorsUnder(workspaceId: string, path: string) {
  const next = editorTabs.value.filter((tab) => {
    if (tab.workspaceId !== workspaceId) return true;
    if (!path) return false;
    return tab.path !== path && !tab.path.startsWith(`${path}/`);
  });
  editorTabs.value = next;
  if (!next.some((tab) => tab.key === activeEditorKey.value)) {
    activeEditorKey.value = next.at(-1)?.key ?? "";
  }
  writeLayout();
}

function attachExplorerPath(item: { workspaceId: string; path: string; isDirectory?: boolean }) {
  const context = store.addComposerContext({
    workspaceId: item.workspaceId,
    path: item.path,
    startLine: 0,
    endLine: 0,
    text: "",
    isDirectory: item.isDirectory,
  });
  emit("addToChat", context);
}

async function findInExplorerFolder(workspaceId: string, folder: string) {
  openSurface("search", "singleton");
  await nextTick();
  searchView.value?.findIn(workspaceId, folder ? `./${folder}` : "");
}

async function openExplorerTerminal(workspace: Workspace, relative: string) {
  allowTerminalFocus();
  terminalOpen.value = true;
  writeLayout();
  const cwd = joinWorkPath(workspace.workPath || workspace.sourcePath, relative);
  await openTerminalSession({
    workspaceId: workspace.id,
    cwd,
    title: relative ? `${workspace.name} · ${fileNameOf(relative)}` : workspace.name,
    projectId: workspace.projectId,
  });
}

async function detachExplorerWorkspace(workspace: Workspace) {
  try {
    await store.detachWorkspace(workspace.id);
    closeEditorsUnder(workspace.id, "");
  } catch (cause) {
    fileEditor.error.value = cause instanceof Error ? cause.message : String(cause);
  }
}

function revealSideFromHostTab() {
  if (filesHostActive.value) {
    filesWanted.value = true;
    gitBarOpen.value = false;
    return;
  }
  if (activeSurface.value?.kind === "changes") {
    gitBarOpen.value = true;
    filesWanted.value = false;
  }
}

async function withWorkbenchEditor(
  run: (editor: NonNullable<typeof workbenchEditor.value>) => Promise<unknown> | unknown,
) {
  if (!useWorkbenchEditor.value) return false;
  revealSideFromHostTab();
  workbenchOpen.value = true;
  clearHostTab();
  await nextTick();
  const editor = workbenchEditor.value;
  if (!editor) return false;
  await run(editor);
  writeLayout();
  return true;
}

function onWorkbenchEditorOpen(open: boolean) {
  if (open) {
    workbenchHadTabs.value = true;
    workbenchOpen.value = true;
  } else if (workbenchHadTabs.value && !filesWanted.value && !filesTabOpen.value && !surfaces.value.length) {
    workbenchOpen.value = false;
    workbenchHadTabs.value = false;
  }
  writeLayout();
}

async function compareExplorerFiles(left: ExplorerItem, right: ExplorerItem) {
  if (await withWorkbenchEditor((editor) => editor.compareTreeFiles(left, right))) return;
  try {
    const [original, modified] = await Promise.all([
      backend.readWorkspaceFile(left.workspaceId, left.path),
      backend.readWorkspaceFile(right.workspaceId, right.path),
    ]);
    const id = `compare:${left.key}\n${right.key}`;
    placeGitTab({
      key: `git:${id}`,
      workspaceId: right.workspaceId,
      path: right.path,
      name: `${left.name} ↔ ${right.name}`,
      pinned: true,
      content: modified.content,
      original: modified.content,
      language: modified.language,
      readOnly: true,
      diff: {
        id,
        original: original.content,
        modified: modified.content,
        binary: false,
        language: modified.language,
      },
      commitFiles: null,
      commitId: "",
    });
  } catch (cause) {
    fileEditor.error.value = cause instanceof Error ? cause.message : String(cause);
  }
}

async function compareExplorerSaved(item: ExplorerItem) {
  if (await withWorkbenchEditor((editor) => editor.compareWithSaved(item))) return;
  const tab = editorTabs.value.find((entry) => entry.workspaceId === item.workspaceId && entry.path === item.path);
  try {
    const saved = await backend.readWorkspaceFile(item.workspaceId, item.path);
    const current = tab?.content ?? saved.content;
    const id = `saved:${item.key}`;
    placeGitTab({
      key: `git:${id}`,
      workspaceId: item.workspaceId,
      path: item.path,
      name: `${item.name} ↔ ${item.name}`,
      pinned: true,
      content: current,
      original: current,
      language: saved.language,
      readOnly: true,
      diff: {
        id,
        original: saved.content,
        modified: current,
        binary: false,
        language: saved.language,
      },
      commitFiles: null,
      commitId: "",
    });
  } catch (cause) {
    fileEditor.error.value = cause instanceof Error ? cause.message : String(cause);
  }
}

function openExplorerTimeline(workspaceId: string, path: string) {
  void openFile(workspaceId, path, true);
  filesWanted.value = true;
  void nextTick(() => fileHistoryView.value?.setExpanded(true));
}

function insertExplorerPathInTerminal(workspaceId: string, path: string) {
  const tab = sessions.value.find((item) => item.id === activeTerminalId.value);
  if (!tab) {
    store.reportComposerNotice(t("workbench.openTerminalFirst"), "", props.sessionId);
    return;
  }
  const workspace = props.workspaces.find((item) => item.id === workspaceId);
  const full = workspace ? joinWorkPath(workspace.workPath || workspace.sourcePath, path) : path;
  const quoted = /\s/.test(full) ? `"${full}"` : full;
  void backend.terminalWrite(tab.id, quoted);
}

function openTabMenu(tab: EditorTab, event: MouseEvent) {
  event.preventDefault();
  event.stopPropagation();
  tabMenu.value = { x: event.clientX, y: event.clientY, tab };
}

const tabMenuItems = computed<ContextMenuItem[]>(() => {
  const tab = tabMenu.value?.tab;
  if (!tab) return [];
  const index = editorTabs.value.indexOf(tab);
  return [
    { id: "close", label: t("common.close") },
    { id: "close-others", label: t("workbench.closeOthers"), disabled: editorTabs.value.length < 2 },
    { id: "close-right", label: t("workbench.closeRight"), disabled: index < 0 || index >= editorTabs.value.length - 1 },
    { id: "close-saved", label: t("workbench.closeSaved"), disabled: editorTabs.value.every((item) => tabDirty(item)) },
    { id: "close-all", label: t("workbench.closeAll"), disabled: editorTabs.value.length === 0 },
    { type: "sep" },
    { id: "save", label: t("common.save"), disabled: !tabDirty(tab) },
    { id: "pin", label: t("workbench.pin"), disabled: tab.pinned || Boolean(tab.emptyFiles) },
    { id: "reveal", label: t("workbench.revealInExplorer"), disabled: Boolean(tab.emptyFiles) || !tab.workspaceId },
    { type: "sep" },
    { id: "copy-path", label: t("workbench.copyPath"), disabled: Boolean(tab.emptyFiles) },
    { id: "copy-relative", label: t("workbench.copyRel"), disabled: Boolean(tab.emptyFiles) },
  ];
});

async function onTabMenuSelect(id: string) {
  const tab = tabMenu.value?.tab;
  tabMenu.value = null;
  if (!tab) return;
  if (id === "close") void closeEditor(tab);
  if (id === "close-others") {
    for (const item of [...editorTabs.value]) {
      if (item.key !== tab.key) await closeEditor(item);
    }
    activateEditor(tab);
  }
  if (id === "close-right") {
    const index = editorTabs.value.findIndex((item) => item.key === tab.key);
    for (const item of editorTabs.value.slice(index + 1)) await closeEditor(item);
  }
  if (id === "close-saved") {
    for (const item of [...editorTabs.value]) {
      if (!tabDirty(item)) await closeEditor(item);
    }
  }
  if (id === "close-all") {
    for (const item of [...editorTabs.value]) await closeEditor(item);
  }
  if (id === "save") {
    const file = tab.emptyFiles ? filePreview.value : tab;
    if (file) void fileEditor.save(file);
  }
  if (id === "pin") tab.pinned = true;
  if (id === "reveal") {
    filesWanted.value = true;
    void nextTick(() => explorerPane.value?.revealEntry(tab.workspaceId, tab.path, false));
  }
  if (id === "copy-path") {
    const workspace = props.workspaces.find((item) => item.id === tab.workspaceId);
    const full = workspace ? joinWorkPath(workspace.workPath || workspace.sourcePath, tab.path) : tab.path;
    void navigator.clipboard.writeText(full);
  }
  if (id === "copy-relative") void navigator.clipboard.writeText(tab.path);
}

function selectSurface(key: string) {
  filesHostActive.value = false;
  activeSurfaceKey.value = key;
  if (useWorkbenchEditor.value) workbenchOpen.value = true;
  writeLayout();
  revealActiveRailTab();
}

function selectFilesTab() {
  filesTabOpen.value = true;
  filesWanted.value = true;
  filesHostActive.value = true;
  activeSurfaceKey.value = "";
  if (useWorkbenchEditor.value) workbenchOpen.value = true;
  writeLayout();
  revealActiveRailTab();
}

async function closeFilesTab() {
  filesTabOpen.value = false;
  filesHostActive.value = false;
  filesWanted.value = false;
  if (!surfaces.value.length && !workbenchHadTabs.value) workbenchOpen.value = false;
  else if (!activeSurfaceKey.value && surfaces.value.length) activeSurfaceKey.value = surfaces.value.at(-1)?.key ?? "";
  writeLayout();
}

/** fresh：始终新开；singleton：同 kind 只保留一个并切过去。 */
function openSurface(kind: InboxSurfaceId, mode: "fresh" | "singleton") {
  if (mode === "singleton") {
    const existing = surfaces.value.find((item) => item.kind === kind && !item.deviceId);
    if (existing) {
      filesHostActive.value = false;
      activeSurfaceKey.value = existing.key;
      if (useWorkbenchEditor.value) workbenchOpen.value = true;
      writeLayout();
      return;
    }
  }
  const tab = createInboxSurfaceTab(kind);
  surfaces.value = [...surfaces.value, tab];
  filesHostActive.value = false;
  activeSurfaceKey.value = tab.key;
  if (useWorkbenchEditor.value) workbenchOpen.value = true;
  writeLayout();
}

const chatFiles = computed(() => {
  if (props.kind !== "chat") return [];
  const seen = new Set<string>();
  const paths: string[] = [];
  for (const message of store.messages[props.sessionId] ?? []) {
    if (!message.content) continue;
    for (const segment of splitWorkspacePaths(message.content)) {
      const path = segment.path?.trim();
      if (!path || seen.has(path)) continue;
      seen.add(path);
      paths.push(path);
    }
  }
  return paths;
});

async function openScratchFile(path: string): Promise<boolean> {
  if (isAbsoluteFsPath(path)) return false;
  try {
    const file = await backend.readSessionScratchFile(props.sessionId, path);
    if (useWorkbenchEditor.value) {
      await withWorkbenchEditor((editor) => editor.openEditorFile("", file.path || path, { pin: true }));
      return true;
    }
    place({
      key: `scratch\n${props.sessionId}\n${path}`,
      workspaceId: "",
      path: file.path || path,
      name: fileNameOf(path),
      pinned: true,
      content: file.content,
      original: file.content,
      language: file.language,
      readOnly: true,
      diff: null,
      commitFiles: null,
      commitId: "",
    });
    closeEmptyFilesTab();
    return true;
  } catch {
    return false;
  }
}

async function openChatFile(path: string) {
  filesWanted.value = true;
  if (await openScratchFile(path)) return;
  const resolved = resolveRevealPath(path);
  if (!resolved) {
    store.reportComposerNotice(t("workbench.fileNotFound", { path }), path, props.sessionId);
    return;
  }
  if (!resolved.workspaceId) {
    void openFile("", resolved.path, true);
    return;
  }
  openWorkspaceFile(resolved.workspaceId, resolved.path);
}

async function openWorkflowFile(path: string) {
  if (!props.runId) return;
  showFiles();
  const key = `wf\n${path}`;
  const existing = editorTabs.value.find((tab) => tab.key === key);
  if (existing) {
    activateEditor(existing);
    closeEmptyFilesTab();
    return;
  }
  const file = await backend.readWorkflowFile(props.runId, path);
  place({
    key,
    workspaceId: "",
    path: file.path || path,
    name: fileNameOf(path),
    pinned: true,
    content: file.content,
    original: file.content,
    language: file.language,
    readOnly: true,
    diff: null,
    commitFiles: null,
    commitId: "",
  });
  closeEmptyFilesTab();
}

function toggleMemory() {
  if (memoryActive.value) {
    void closeFilesTab();
    return;
  }
  memoryTab.value = true;
  selectFilesTab();
}

function showFiles() {
  memoryTab.value = false;
  filesWanted.value = true;
  if (useWorkbenchEditor.value) {
    selectFilesTab();
    return;
  }
  const existing = editorTabs.value.find((tab) => tab.emptyFiles);
  if (existing) {
    activateEditor(existing);
    return;
  }
  const tab: EditorTab = {
    key: "files-empty",
    workspaceId: "",
    path: "",
    name: "",
    pinned: true,
    emptyFiles: true,
    content: "",
    original: "",
    language: "",
    readOnly: true,
    diff: null,
    commitFiles: null,
    commitId: "",
  };
  editorTabs.value = [...editorTabs.value, tab];
  activateEditor(tab);
}

function tabTip(tab: EditorTab) {
  if (tab.emptyFiles) return t("workbench.files");
  if (tab.pinned) return tab.path;
  return `${tab.path} · ${t("workbench.tabPreview")}`;
}

function toggleFiles() {
  filesWanted.value = !filesWanted.value;
  if (filesWanted.value) gitBarOpen.value = false;
  writeLayout();
}

function toggleGitSide() {
  gitBarOpen.value = !gitBarOpen.value;
  if (gitBarOpen.value) filesWanted.value = false;
  writeLayout();
}

async function openTerminalFor(target: Workspace) {
  allowTerminalFocus();
  const profile = pendingTerminalProfile.value;
  terminalPick.value = false;
  pendingTerminalProfile.value = undefined;
  terminalOpen.value = true;
  writeLayout();
  const cwd = target.workPath || target.sourcePath;
  await openTerminalSession({
    workspaceId: target.id,
    cwd,
    title: target.name,
    projectId: target.projectId,
    profile,
  });
}

async function openNewTerminalPicker(alwaysShow = false) {
  if (!props.workspaces.length) return;
  if (!alwaysShow && props.workspaces.length === 1) {
    await openTerminalFor(props.workspaces[0]!);
    return;
  }
  terminalPick.value = true;
  terminalPickQuery.value = "";
  terminalPickIndex.value = 0;
  await nextTick();
  terminalPickInput.value?.focus();
}

function confirmTerminalPick() {
  const choice = terminalPickChoices.value[terminalPickIndex.value] ?? terminalPickChoices.value[0];
  if (choice) void openTerminalFor(choice);
}

function moveTerminalPick(delta: number) {
  const count = terminalPickChoices.value.length;
  if (!count) return;
  terminalPickIndex.value = (terminalPickIndex.value + delta + count) % count;
}

function onTerminalPickOutside(event: PointerEvent) {
  if (!terminalPick.value || terminalPickQuery.value.trim()) return;
  const root = terminalPickEl.value;
  if (root && event.target instanceof Node && root.contains(event.target)) return;
  terminalPick.value = false;
}

async function toggleTerminal() {
  allowTerminalFocus();
  if (terminalOpen.value && sessions.value.length) {
    terminalPick.value = false;
    terminalOpen.value = false;
    writeLayout();
    return;
  }
  await openNewTerminalPicker();
}

const addMenu = ref<{ x: number; y: number } | null>(null);
const addMenuItems = computed<ContextMenuItem[]>(() => {
  const items: ContextMenuItem[] = [];
  if (props.kind === "project") {
    items.push(
      { id: "changes", label: t("workbench.git"), icon: "source-control" },
      { id: "uncommitted", label: t("inbox.tool.uncommitted"), icon: "diff-multiple" },
      { id: "files", label: t("workbench.files"), icon: "files" },
    );
  }
  for (const item of ADD_TABS) {
    items.push({ id: item.id, label: t(item.label), icon: item.icon });
  }
  return items;
});

function openAddMenu(event: MouseEvent) {
  const button = event.currentTarget;
  if (!(button instanceof HTMLElement)) return;
  const rect = button.getBoundingClientRect();
  addMenu.value = { x: rect.left, y: rect.bottom };
}

function onDeviceFloat(device: { id: string; name: string; platform: "ios" | "android" }) {
  const surface = surfaces.value.find((item) => item.kind === "device" && item.deviceId === device.id);
  if (surface) closeSurface(surface.key);
  void nextTick(() => floatDevice(device));
}

const route = useRoute();

watch(() => deviceFloat.pendingDock, () => {
  if (route.path !== "/inbox") return;
  const device = takeDockedDevice();
  if (!device) return;
  openDeviceScreen(device);
}, { flush: "post" });

function openDeviceScreen(device: { id: string; name: string; platform?: "ios" | "android" }) {
  const platform = devicePlatformOf(device);
  const existing = surfaces.value.find((item) => item.kind === "device" && item.deviceId === device.id);
  if (existing) {
    existing.deviceName = device.name;
    existing.devicePlatform = platform;
    filesHostActive.value = false;
    activeSurfaceKey.value = existing.key;
    if (useWorkbenchEditor.value) workbenchOpen.value = true;
    writeLayout();
    return;
  }
  const tab = createInboxSurfaceTab("device");
  tab.deviceId = device.id;
  tab.deviceName = device.name;
  tab.devicePlatform = platform;
  surfaces.value = [...surfaces.value, tab];
  filesHostActive.value = false;
  activeSurfaceKey.value = tab.key;
  if (useWorkbenchEditor.value) workbenchOpen.value = true;
  writeLayout();
}

function onAddMenu(id: string) {
  addMenu.value = null;
  if (id === "changes") void openGitList();
  if (id === "uncommitted") openUncommitted();
  if (id === "files") showFiles();
  if (id === "browser" || id === "search") openSurface(id, "fresh");
  if (id === "device") openSurface(id, "singleton");
}

async function closeSurface(key: string) {
  const closing = surfaces.value.find((item) => item.key === key);
  if (closing?.kind === "changes" && gitPreview.value && !(await fileEditor.confirmFiles([gitPreview.value]))) return;
  if (closing?.kind === "changes") {
    gitPreview.value = null;
    gitBarOpen.value = true;
  }
  const next = surfaces.value.filter((item) => item.key !== key);
  surfaces.value = next;
  if (activeSurfaceKey.value === key) {
    activeSurfaceKey.value = next.at(-1)?.key ?? "";
    if (!activeSurfaceKey.value && filesTabOpen.value) filesHostActive.value = true;
  }
  if (!next.length && !filesTabOpen.value && !workbenchHadTabs.value) workbenchOpen.value = false;
  writeLayout();
}

function openUncommitted() {
  openSurface("uncommitted", "singleton");
}

function openWorkspaceFile(workspaceId: string, path: string, startLine?: number) {
  filesWanted.value = true;
  if (startLine && startLine > 0) fileLine.value = startLine;
  if (useWorkbenchEditor.value) {
    void withWorkbenchEditor((editor) => editor.openEditorFile(workspaceId, path, {
      pin: true,
      start: startLine && startLine > 0 ? startLine : undefined,
      end: startLine && startLine > 0 ? startLine : undefined,
    }));
    return;
  }
  void openFile(workspaceId, path, true);
}

function resolveRevealPath(path: string, workspaceId?: string): { workspaceId: string; path: string } | null {
  const normalized = normalizeFsPath(path);
  if (
    workspaceId
    && props.workspaces.some((item) => item.id === workspaceId)
    && !isAbsoluteFsPath(normalized)
  ) {
    return { workspaceId, path };
  }
  const absolute = matchLongestWorkspaceRoot(normalized, props.workspaces.map((item) => ({
    id: item.id,
    name: item.name,
    roots: [item.workPath || item.sourcePath].filter((root): root is string => Boolean(root)),
  })));
  if (absolute) return absolute;
  // 工作区外的明确绝对路径：空 workspaceId，后面用 readExternalFile 只读打开。
  if (isAbsoluteFsPath(normalized)) {
    return { workspaceId: "", path: normalized };
  }
  const fallback = workspaceId || props.workspaceId || props.workspaces[0]?.id;
  if (!fallback) return null;
  return { workspaceId: fallback, path };
}

async function onFileReveal() {
  const request = store.fileReveal;
  if (!request) return;
  const nonce = request.nonce;
  filesWanted.value = true;
  if (await openScratchFile(request.path)) return;
  if (store.fileReveal?.nonce !== nonce) return;
  const resolved = resolveRevealPath(request.path, request.workspaceId);
  if (!resolved || store.fileReveal?.nonce !== nonce) return;
  if (!resolved.workspaceId) {
    const opened = await openFile("", resolved.path, true);
    if (!opened && store.fileReveal?.nonce === nonce) {
      store.reportComposerNotice(
        t("workbench.fileNotFound", { path: resolved.path }),
        resolved.path,
        store.activeSessionId,
      );
    }
    return;
  }
  openWorkspaceFile(resolved.workspaceId, resolved.path, request.startLine);
}

function railOwnsSession(sessionId?: string) {
  if (!sessionId) return true;
  return sessionId === props.sessionId || (props.extraSessionIds ?? []).includes(sessionId);
}

function onBrowserReveal() {
  const request = store.browserReveal;
  if (!request?.url || !railOwnsSession(request.sessionId)) return;
  showBrowser(request.url);
}

function onTerminalReveal() {
  const request = store.terminalReveal;
  if (!request) return;
  const workspaceIds = new Set(props.workspaces.map((item) => item.id));
  const tab = resolveTerminalRevealTab(sessions.value, workspaceIds, request);
  if (!tab) return;
  if (request.workspaceId && props.workspaces.some((item) => item.id === request.workspaceId)) {
    emit("pick-workspace", request.workspaceId);
  }
  terminalOpen.value = true;
  activeTerminalSessionId.value = tab.id;
  writeLayout();
}

async function openGitList() {
  if (gitPreview.value && !(await fileEditor.confirmFiles([gitPreview.value]))) return;
  gitPreview.value = null;
  openSurface("changes", "singleton");
}

async function closeEditor(tab: EditorTab) {
  const files = tab.emptyFiles && filePreview.value ? [filePreview.value] : [tab];
  if (!(await fileEditor.confirmFiles(files))) return;
  if (tab.emptyFiles) filePreview.value = null;
  const next = editorTabs.value.filter((item) => item.key !== tab.key);
  editorTabs.value = next;
  if (activeEditorKey.value === tab.key) {
    activeEditorKey.value = next.at(-1)?.key ?? "";
    if (activeEditorKey.value) activeSurfaceKey.value = "";
  }
  writeLayout();
}

function place(tab: EditorTab) {
  editorTabs.value = placeEditorTab(editorTabs.value, tab, tabDirty);
  activateEditor(tab);
}

async function openFile(workspaceId: string, path: string, pin = false): Promise<boolean> {
  if (useWorkbenchEditor.value) {
    const resolved = resolveRevealPath(path, workspaceId);
    if (resolved) ({ workspaceId, path } = resolved);
    return withWorkbenchEditor((editor) => editor.openEditorFile(workspaceId, path, { pin }));
  }
  const resolved = resolveRevealPath(path, workspaceId);
  if (resolved) ({ workspaceId, path } = resolved);
  const key = `${workspaceId}\n${path}`;
  const existing = editorTabs.value.find((tab) => tab.key === key);
  if (existing) {
    if (pin) existing.pinned = true;
    activateEditor(existing);
    closeEmptyFilesTab();
    return true;
  }
  let file: FileContent;
  try {
    file = workspaceId
      ? await backend.readWorkspaceFile(workspaceId, path)
      : await backend.readExternalFile(path);
  } catch {
    if (!workspaceId) return false;
    file = { workspaceId, path, content: "", language: "plaintext", size: 0, readOnly: true };
  }
  place({
    key,
    workspaceId,
    path,
    name: fileNameOf(path),
    pinned: pin,
    content: file.content,
    original: file.content,
    language: file.language,
    readOnly: Boolean(file.readOnly) || !workspaceId,
    diff: null,
    commitFiles: null,
    commitId: "",
  });
  closeEmptyFilesTab();
  return true;
}

function onFileTreeRenamed(payload: { workspaceId: string; from: string; to: string }) {
  const fromKey = `${payload.workspaceId}\n${payload.from}`;
  const toKey = `${payload.workspaceId}\n${payload.to}`;
  const fromPrefix = `${payload.from}/`;
  for (const tab of editorTabs.value) {
    const previousKey = tab.key;
    if (tab.key === fromKey) {
      tab.key = toKey;
      tab.path = payload.to;
      tab.name = fileNameOf(payload.to);
      if (activeEditorKey.value === previousKey) activeEditorKey.value = toKey;
      continue;
    }
    if (!tab.path.startsWith(fromPrefix)) continue;
    tab.path = `${payload.to}${tab.path.slice(payload.from.length)}`;
    tab.key = `${tab.workspaceId}\n${tab.path}`;
    tab.name = fileNameOf(tab.path);
    if (activeEditorKey.value === previousKey) activeEditorKey.value = tab.key;
  }
  if (filePreview.value?.workspaceId === payload.workspaceId && filePreview.value.path === payload.from) {
    filePreview.value = { ...filePreview.value, path: payload.to };
  }
}

function closeEmptyFilesTab() {
  if (filePreview.value && fileEditor.dirty(filePreview.value)) return;
  if (!editorTabs.value.some((tab) => tab.emptyFiles)) return;
  filePreview.value = null;
  editorTabs.value = editorTabs.value.filter((tab) => !tab.emptyFiles);
  if (activeEditorKey.value === "files-empty") {
    activeEditorKey.value = editorTabs.value.at(-1)?.key ?? "";
  }
}

async function previewInFiles(workspaceId: string, path: string) {
  if (useWorkbenchEditor.value) {
    await openFile(workspaceId, path, false);
    return;
  }
  if (/\.pdf$/i.test(path)) {
    const workspace = props.workspaces.find((item) => item.id === workspaceId);
    const root = workspace?.workPath || workspace?.sourcePath || "";
    showBrowser(fileUrlFromPath(root ? joinWorkPath(root, path) : path));
    return;
  }
  showFiles();
  if (filePreview.value && !(await fileEditor.confirmFiles([filePreview.value]))) return;
  const opened = editorTabs.value.find((tab) => tab.key === `${workspaceId}\n${path}`);
  if (opened) {
    await closeEditor(opened);
    if (editorTabs.value.includes(opened)) return;
  }
  const filesTab = editorTabs.value.find((tab) => tab.emptyFiles);
  if (filesTab) activateEditor(filesTab);
  let file: FileContent;
  try {
    file = await backend.readWorkspaceFile(workspaceId, path);
  } catch {
    file = { workspaceId, path, content: "", language: "plaintext", size: 0, readOnly: true };
  }
  filePreview.value = {
    workspaceId,
    path,
    language: file.language,
    content: file.content,
    original: file.content,
    readOnly: Boolean(file.readOnly),
    media: file.media,
    diff: null,
  };
}

async function readSide(workspaceId: string, path: string) {
  try {
    const file = await backend.readWorkspaceFile(workspaceId, path);
    return { content: file.content, language: file.language, media: file.media };
  } catch (cause) {
    if (cause instanceof backend.FileMissingError) return null;
    throw cause;
  }
}

function diffReaders(workspaceId: string) {
  return {
    readWorktree: (path: string) => readSide(workspaceId, path),
    readIndex: async (path: string) => {
      const file = await backend.gitIndexFile(workspaceId, path);
      return { content: file.content, binary: file.binary };
    },
    readRevision: async (revision: string, path: string) => {
      const file = await backend.gitRevisionFile(workspaceId, revision, path);
      return { content: file.content, binary: file.binary };
    },
  };
}

function ensureChanges() {
  gitBarOpen.value = true;
  const existing = surfaces.value.find((item) => item.kind === "changes");
  if (existing) {
    activeSurfaceKey.value = existing.key;
    writeLayout();
    return;
  }
  openSurface("changes", "singleton");
}

async function showGitFile(workspaceId: string, path: string) {
  if (gitPreview.value && !(await fileEditor.confirmFiles([gitPreview.value]))) return;
  let file: FileContent;
  try {
    file = await backend.readWorkspaceFile(workspaceId, path);
  } catch {
    file = { workspaceId, path, content: "", language: "plaintext", size: 0, readOnly: true };
  }
  const media = isPreviewMedia(file.media);
  // 媒体文件不要塞进 Monaco，否则 data URL 当文本会卡死。
  if (media) {
    gitPreview.value = {
      workspaceId,
      path,
      language: file.language,
      content: "",
      original: "",
      readOnly: true,
      diff: {
        id: `${workspaceId}:media:${path}`,
        original: "",
        modified: "",
        binary: true,
        language: file.language,
      },
      commitFiles: null,
      commitId: "",
    };
    return;
  }
  gitPreview.value = {
    workspaceId,
    path,
    language: file.language,
    content: file.content,
    original: file.content,
    readOnly: Boolean(file.readOnly),
    diff: null,
    commitFiles: null,
    commitId: "",
  };
}

async function showGitDiff(target: ScmOpenTarget) {
  if (gitPreview.value && !(await fileEditor.confirmFiles([gitPreview.value]))) return true;
  const loaded = await loadScmDiff(target, diffReaders(target.workspaceId));
  const same = !loaded.binary && loaded.original === loaded.modified;
  if (same) return false;
  gitPreview.value = {
    workspaceId: target.workspaceId,
    path: target.path,
    language: loaded.language,
    content: loaded.modified,
    original: loaded.modified,
    readOnly: true,
    diff: {
      id: scmDiffId(target),
      original: loaded.original,
      modified: loaded.modified,
      binary: loaded.binary,
      language: loaded.language,
    },
    commitFiles: null,
    commitId: "",
  };
  return true;
}

function placeGitTab(tab: EditorTab) {
  const existing = editorTabs.value.find((item) => item.key === tab.key);
  if (existing) {
    existing.diff = tab.diff;
    existing.commitFiles = existing.commitFiles?.length && existing.commitId === tab.commitId
      ? existing.commitFiles
      : tab.commitFiles;
    existing.commitTargets = tab.commitTargets;
    existing.commitId = tab.commitId;
    existing.content = tab.content;
    existing.original = tab.original;
    existing.language = tab.language;
    existing.readOnly = tab.readOnly;
    existing.pinned = true;
    activateEditor(existing);
    return;
  }
  place(tab);
}

async function openInGit(workspaceId: string, path: string) {
  await openFile(workspaceId, path, true);
}

async function openChangeInGit(target: ScmOpenTarget) {
  if (useWorkbenchEditor.value) {
    await withWorkbenchEditor((editor) => editor.openSourceControlChange(target));
    return;
  }
  if (target.group === "commit") {
    await showGitCommit(target);
    return;
  }
  if (scmOpensAsFile(target.group, target.status)) {
    await openFile(target.workspaceId, target.path, true);
    return;
  }
  try {
    const loaded = await loadScmDiff(target, diffReaders(target.workspaceId));
    const id = scmDiffId(target);
    placeGitTab({
      key: `git:${id}`,
      workspaceId: target.workspaceId,
      path: target.path,
      name: loaded.tabName || fileNameOf(target.path),
      pinned: true,
      content: loaded.modified,
      original: loaded.modified,
      language: loaded.language,
      readOnly: true,
      diff: {
        id,
        original: loaded.original,
        modified: loaded.modified,
        binary: loaded.binary,
        language: loaded.language,
      },
      commitFiles: null,
      commitId: "",
    });
  } catch {
    await openFile(target.workspaceId, target.path, true);
  }
}

function openConflictCompare(
  source: { workspaceId: string; path: string; language: string } | null | undefined,
  payload: { current: string; incoming: string },
) {
  if (!source?.workspaceId) return;
  const name = fileNameOf(source.path);
  const title = t("scm.diff.merge.compare", { name });
  const id = `merge-compare:${source.workspaceId}:${source.path}`;
  place({
    key: `git:${id}`,
    workspaceId: source.workspaceId,
    path: source.path,
    name: title,
    pinned: true,
    content: payload.incoming,
    original: payload.incoming,
    language: source.language,
    readOnly: true,
    diff: {
      id,
      original: payload.current,
      modified: payload.incoming,
      binary: false,
      language: source.language,
    },
    commitFiles: null,
    commitId: "",
  });
}

async function showGitCommit(target: ScmOpenTarget) {
  try {
    const loaded = await loadScmDiff(target, diffReaders(target.workspaceId));
    const id = scmDiffId(target);
    placeGitTab({
      key: `git:${id}`,
      workspaceId: target.workspaceId,
      path: target.path,
      name: fileNameOf(target.path),
      pinned: true,
      content: loaded.modified,
      original: loaded.modified,
      language: loaded.language,
      readOnly: true,
      diff: {
        id,
        original: loaded.original,
        modified: loaded.modified,
        binary: loaded.binary,
        language: loaded.language,
      },
      commitFiles: null,
      commitId: "",
    });
  } catch {
    await openFile(target.workspaceId, target.path, true);
  }
}

async function loadInboxCommitDiffFile(
  file: CommitDiffFile,
  targets: ScmOpenTarget[] | null | undefined,
): Promise<CommitDiffFile> {
  const target = targets?.find((item) => item.path === file.path);
  if (!target) throw new Error(file.path);
  const loaded = await loadScmDiff(target, diffReaders(target.workspaceId));
  return {
    ...file,
    original: loaded.original,
    modified: loaded.modified,
    language: loaded.language,
    binary: loaded.binary,
    loaded: true,
  };
}

function patchInboxCommitFiles(
  host: { commitFiles: CommitDiffFile[] | null },
  files: CommitDiffFile[],
) {
  host.commitFiles = files;
}

function patchInboxCommitFile(
  host: { commitFiles: CommitDiffFile[] | null },
  file: CommitDiffFile,
) {
  if (!host.commitFiles) return;
  host.commitFiles = host.commitFiles.map((item) => (item.path === file.path ? file : item));
}

async function openChanges(payload: ScmOpenChangesPayload) {
  if (useWorkbenchEditor.value) {
    await withWorkbenchEditor((editor) => editor.openSourceControlChanges(payload));
    return;
  }
  if (!payload.targets.length) return;
  try {
    const files = payload.targets.map((target) => stubCommitDiffFile(target));
    const commitId = `${payload.workspaceId}:commit-multi:${payload.commit}`;
    placeGitTab({
      key: `git:${commitId}`,
      workspaceId: payload.workspaceId,
      path: files[0]?.path ?? payload.commit,
      name: payload.commit.slice(0, 7) || fileNameOf(files[0]?.path ?? ""),
      pinned: true,
      content: "",
      original: "",
      language: files[0]?.language || "plaintext",
      readOnly: true,
      diff: null,
      commitFiles: files,
      commitTargets: payload.targets,
      commitId,
    });
  } catch {
    const first = payload.targets[0];
    if (first) await showGitCommit(first);
  }
}

function onEditorChange(content: string, fromUser: boolean) {
  const tab = activeEditor.value;
  if (!tab || tab.readOnly || !fromUser) return;
  tab.content = content;
  if (tab.content !== tab.original) tab.pinned = true;
}

async function applySearchReplace(workspaceId: string, path: string, content: string) {
  const tab = editorTabs.value.find((item) => item.workspaceId === workspaceId && item.path === path && !item.diff);
  if (tab && tabDirty(tab)) return false;
  await backend.writeWorkspaceFile(workspaceId, path, content);
  if (tab) {
    tab.content = content;
    tab.original = content;
  }
  return true;
}

async function createTerminal(profile?: string) {
  if (typeof profile === "string") pendingTerminalProfile.value = profile;
  await openNewTerminalPicker();
}

async function splitTerminal() {
  const active = sessions.value.find((item) => item.id === activeTerminalId.value);
  const current = workspace.value;
  if (!active || !current) {
    await createTerminal();
    return;
  }
  await openTerminalSession({
    workspaceId: active.workspaceId,
    cwd: active.cwd,
    title: active.title,
    projectId: current.projectId,
    profile: active.profileId,
    groupId: active.groupId || active.id,
  });
}

function selectTerminal(id: string) {
  const tab = sessions.value.find((item) => item.id === id);
  const owner = props.workspaces.find((item) => item.id === tab?.workspaceId);
  if (!tab || !owner) return;
  if (!tab.pending) {
    selectTerminalSession(id);
    return;
  }
  void openTerminalSession({
    workspaceId: owner.id,
    cwd: tab.cwd,
    title: tab.title,
    projectId: owner.projectId,
  });
}

function beginPanelResize(event: PointerEvent) {
  if (!stageOpen.value) return;
  event.preventDefault();
  const startX = event.clientX;
  const startWidth = panelWidth.value;
  const max = Math.round(window.innerWidth * 0.5);
  document.body.classList.add("is-resizing-panels");
  const drag = createDragFrame();
  const move = (moveEvent: PointerEvent) => {
    const next = Math.min(max, Math.max(INBOX_TOOL_MIN_WIDTH, startWidth - (moveEvent.clientX - startX)));
    drag.schedule(() => {
      panelWidth.value = next;
      keepFloatInside();
    });
  };
  const finish = () => {
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", finish);
    window.removeEventListener("pointercancel", finish);
    drag.flush();
    document.body.classList.remove("is-resizing-panels");
    writeLayout();
  };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", finish);
  window.addEventListener("pointercancel", finish);
}

/** 右侧侧栏拖左缘缩小；左侧侧栏（invert）拖右缘缩小。 */
function beginFilesResize(event: PointerEvent, invert = false) {
  event.preventDefault();
  event.stopPropagation();
  const startX = event.clientX;
  const startWidth = filesWidth.value;
  const max = panelWidth.value;
  document.body.classList.add("is-resizing-panels");
  const drag = createDragFrame();
  const move = (moveEvent: PointerEvent) => {
    const delta = moveEvent.clientX - startX;
    const next = Math.min(max, Math.max(INBOX_FILES_MIN_WIDTH, invert ? startWidth + delta : startWidth - delta));
    drag.schedule(() => {
      filesWidth.value = next;
    });
  };
  const finish = () => {
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", finish);
    window.removeEventListener("pointercancel", finish);
    drag.flush();
    document.body.classList.remove("is-resizing-panels");
    writeLayout();
  };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", finish);
  window.addEventListener("pointercancel", finish);
}

function beginTerminalResize(event: PointerEvent) {
  const startY = event.clientY;
  const start = terminalHeight.value;
  const limit = Math.round(window.innerHeight * 0.7);
  const drag = createDragFrame();
  const move = (moveEvent: PointerEvent) => {
    const next = Math.min(limit, Math.max(TERMINAL_MIN_HEIGHT, start + startY - moveEvent.clientY));
    drag.schedule(() => {
      terminalHeight.value = next;
    });
  };
  const finish = () => {
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", finish);
    drag.flush();
    appStorage.setItem(TERMINAL_HEIGHT_KEY, String(terminalHeight.value));
  };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", finish);
}

function onKeydown(event: KeyboardEvent) {
  const ctrl = event.metaKey || event.ctrlKey;
  if (!railActive.value || !ctrl || event.altKey || event.shiftKey || event.code !== "Backquote") return;
  if (!props.workspaces.length || event.isComposing) return;
  event.preventDefault();
  event.stopPropagation();
  if (!event.repeat) void openNewTerminalPicker(true);
}

function closeTerminal() {
  terminalOpen.value = false;
  writeLayout();
}

async function killTerminal(id: string) {
  await killTerminalSession(id);
  if (!sessions.value.length) closeTerminal();
}

function setDefaultProfile(id: string) {
  defaultProfile.value = id;
  appStorage.setItem("multara.terminal.defaultProfile", id);
}

function showBrowser(url: string) {
  const current = activeSurface.value?.kind === "browser" ? activeSurface.value : null;
  const existing = current ?? surfaces.value.find((item) => item.kind === "browser") ?? null;
  if (!existing) openSurface("browser", "fresh");
  const target = existing?.key ?? activeSurfaceKey.value;
  browserRequestTarget.value = target;
  browserRequest.value = `${Date.now()}\n${url}`;
  if (existing) {
    filesHostActive.value = false;
    activeSurfaceKey.value = existing.key;
    if (useWorkbenchEditor.value) workbenchOpen.value = true;
    writeLayout();
  }
}

function openTerminalPath(payload: { path: string; isDirectory: boolean }) {
  const match = props.workspaces.find((item) => {
    const root = item.workPath || item.sourcePath;
    return payload.path === root || payload.path.startsWith(`${root}/`);
  });
  if (!match) return;
  const root = match.workPath || match.sourcePath;
  const relative = payload.path.slice(root.length).replace(/^\//, "");
  if (payload.isDirectory) {
    emit("pick-workspace", match.id);
    filesWanted.value = true;
    activeSurfaceKey.value = "";
    writeLayout();
    return;
  }
  void openFile(match.id, relative, true);
}

async function closeStage() {
  if (useWorkbenchEditor.value && workbenchEditor.value && !(await workbenchEditor.value.confirmLeave())) return false;
  if (!(await fileEditor.confirmFiles())) return false;
  if (useWorkbenchEditor.value) await workbenchEditor.value?.closeAllEditorTabs();
  workbenchOpen.value = false;
  workbenchHadTabs.value = false;
  workbenchFile.value = null;
  surfaces.value = [];
  filePreview.value = null;
  gitPreview.value = null;
  editorTabs.value = [];
  activeEditorKey.value = "";
  activeSurfaceKey.value = "";
  filesWanted.value = false;
  filesTabOpen.value = false;
  filesHostActive.value = false;
  writeLayout();
  return true;
}

async function closeAll() {
  if (!(await closeStage())) return false;
  terminalOpen.value = false;
  writeLayout();
  return true;
}

defineExpose({
  closeAll,
  closeStage,
  openDetails: () => openSurface("details", "singleton"),
  openWorkspaceFile,
  confirmUnsaved: fileEditor.confirmFiles,
  dirtyFiles: fileEditor.dirtyFiles,
});

watch(() => store.fileReveal?.nonce, () => {
  if (!railActive.value) return;
  void onFileReveal();
});
watch(() => store.browserReveal?.nonce, () => {
  if (!railActive.value) return;
  onBrowserReveal();
});
watch(() => store.terminalReveal?.nonce, () => {
  if (!railActive.value) return;
  onTerminalReveal();
});

// 首个会话在 terminalOpen 之后才创建，布局里的 terminal 要等会话数变化再报一次。
watch([stageOpen, panelWidth, terminalOpen, () => sessions.value.length], () => writeLayout(), { immediate: true });

watch(railProjectId, (id) => {
  if (!id) return;
  terminalOpen.value = readProjectTerminalOpen("inbox", id);
});

watch(() => sessions.value.length, (count, previous) => {
  if (previous && !count && terminalOpen.value) {
    terminalOpen.value = false;
    writeLayout();
  }
});

watch(() => props.kind, (kind) => {
  if (kind !== "task" && activeSurface.value?.kind === "details") activeSurfaceKey.value = "";
  if (kind !== "project" && (activeSurface.value?.kind === "changes" || activeSurface.value?.kind === "uncommitted")) {
    activeSurfaceKey.value = "";
  }
});

function workspaceExpanded(id: string) {
  return openWorkspaceIds.value.has(id);
}

function toggleWorkspaceSection(id: string) {
  const next = new Set(openWorkspaceIds.value);
  if (next.has(id)) next.delete(id);
  else next.add(id);
  openWorkspaceIds.value = next;
}

watch(() => props.workspaces.map((item) => item.id).join("\n"), () => {
  const next = new Set(openWorkspaceIds.value);
  for (const item of props.workspaces) next.add(item.id);
  openWorkspaceIds.value = next;
}, { immediate: true });

watch(
  [
    () => props.workspaces.map((item) => item.id).join("\0"),
    () => watcherExcludes.value.join("\0"),
  ],
  () => {
    applyGitWatch();
  },
  { immediate: true },
);

void explorerBackend
  .onFsChanged((change) => {
    if (!railActive.value) return;
    if (!props.workspaces.some((item) => item.id === change.workspaceId)) return;
    if (change.git || change.overflow || change.paths.length > 0) {
      gitChangeRefreshScheduler.request();
    }
  })
  .then((stop) => {
    if (gitWatchDisposed) stop();
    else gitWatchUnlisten = stop;
  });

watch(() => props.sessionId, () => {
  // keep-alive 下每个需求各有实例；同需求换会话时才清编辑器。
  if (!railActive.value) return;
  editorTabs.value = [];
  filePreview.value = null;
  gitPreview.value = null;
  activeEditorKey.value = "";
  workbenchOpen.value = false;
  workbenchHadTabs.value = false;
  workbenchFile.value = null;
  filesTabOpen.value = false;
  filesHostActive.value = false;
  writeLayout();
});

function switchHistoryKind(kind: "file" | "line") {
  if (kind === "line") lineHistoryView.value?.setExpanded(true);
  else fileHistoryView.value?.setExpanded(true);
}

function onFileEditorMount(editor: Monaco.editor.IStandaloneCodeEditor) {
  fileEditor.bind(editor, () => activeEditor.value?.emptyFiles ? filePreview.value : activeEditor.value);
  fileCursor?.dispose();
  fileLine.value = editor.getPosition()?.lineNumber ?? 1;
  fileCursor = editor.onDidChangeCursorPosition((event) => {
    fileLine.value = event.position.lineNumber;
  });
}

async function openHistoryInFiles(target: ScmOpenTarget) {
  if (useWorkbenchEditor.value) {
    await withWorkbenchEditor((editor) => editor.openSourceControlChange(target));
    return;
  }
  if (filePreview.value && !(await fileEditor.confirmFiles([filePreview.value]))) return;
  showFiles();
  try {
    const loaded = await loadScmDiff(target, diffReaders(target.workspaceId));
    filePreview.value = {
      workspaceId: target.workspaceId,
      path: target.path,
      language: loaded.language,
      content: loaded.modified,
      original: loaded.modified,
      readOnly: true,
      diff: {
        id: scmDiffId(target),
        original: loaded.original,
        modified: loaded.modified,
        binary: loaded.binary,
        language: loaded.language,
      },
    };
  } catch {
    await previewInFiles(target.workspaceId, target.path);
  }
}

const browserTabUrls = new Map<string, string>();

const browserTabHost: BrowserTabHost = {
  list: () => surfaces.value
    .filter((tab) => tab.kind === "browser")
    .map((tab) => ({
      tabId: tab.key,
      url: browserTabUrls.get(tab.key) ?? "",
      active: activeSurfaceKey.value === tab.key && !filesHostActive.value,
    })),
  open: (url, tabId) => {
    if (!tabId) openSurface("browser", "fresh");
    const target = tabId || activeSurfaceKey.value;
    browserTabUrls.set(target, url);
    browserRequestTarget.value = target;
    browserRequest.value = `${Date.now()}\n${url}`;
    selectSurface(target);
    return target;
  },
  select: selectSurface,
  close: async (tabId) => {
    browserTabUrls.delete(tabId);
    await closeSurface(tabId);
  },
};

async function handleSurfaceCtl(payload: SurfaceCtlPayload): Promise<SurfaceCtlResult> {
  const browserTab = await handleBrowserTabCtl(payload, browserTabHost);
  if (browserTab) return browserTab;
  if (payload.method === "list") {
    const workspaceIds = new Set(props.workspaces.map((item) => item.id));
    return {
      ok: true,
      value: {
        tabs: [
          ...editorTabs.value.filter((tab) => !tab.emptyFiles).map((tab) => ({ kind: "file", title: tab.name, path: tab.path })),
          ...surfaces.value.map((tab) => ({ kind: tab.kind, title: tab.kind })),
        ],
        browsers: browserTabHost.list(),
        terminals: props.workspaces.length
          ? terminalSessions.value
              .filter((item) => workspaceIds.has(item.workspaceId))
              .map((item) => ({ id: item.id, title: item.title, cwd: item.cwd, live: item.live }))
          : [],
      },
    };
  }
  if (payload.method === "open-file") {
    const path = payload.path?.trim();
    if (!path) return { ok: false, reason: "invalid", message: "缺少路径" };
    if (props.kind === "workflow") await openWorkflowFile(path);
    else await openChatFile(path);
    return { ok: true, value: { path } };
  }
  return { ok: false, reason: "unsupported" };
}

let unregisterSurface: (() => void) | null = null;

onMounted(() => {
  unregisterSurface = registerSurfaceCtl({
    priority: 2,
    matches: (sessionId) => railActive.value && (sessionId === props.sessionId || (props.extraSessionIds ?? []).includes(sessionId)),
    handle: handleSurfaceCtl,
  });
  void nextTick(() => {
    watchFloatHost();
    bindRailTabs();
  });
  void backend.terminalProfiles().then((list) => {
    profiles.value = list ?? [];
  }).catch(() => {
    profiles.value = [];
  });
});

onActivated(() => {
  railActive.value = true;
  window.addEventListener("keydown", onKeydown, true);
  applyGitWatch();
  writeLayout();
  void nextTick(() => {
    watchFloatHost();
    bindRailTabs();
  });
});

watch(railTabsEl, () => bindRailTabs());
watch([activeEditorKey, activeSurfaceKey, filesHostActive], () => revealActiveRailTab());

watch(terminalPick, (open) => {
  if (open) window.addEventListener("pointerdown", onTerminalPickOutside, true);
  else {
    pendingTerminalProfile.value = undefined;
    window.removeEventListener("pointerdown", onTerminalPickOutside, true);
  }
});

onDeactivated(() => {
  railActive.value = false;
  terminalPick.value = false;
  window.removeEventListener("keydown", onKeydown, true);
  void explorerBackend.watchWorkspaces(gitWatchOwner, [], watcherExcludes.value).catch(() => undefined);
  floatHostObserver?.disconnect();
  floatHostObserver = null;
  fileCursor?.dispose();
  fileCursor = null;
});

onBeforeUnmount(() => {
  unregisterSurface?.();
  unregisterSurface = null;
  railTabsObserver?.disconnect();
  railTabsObserver = null;
  railActive.value = false;
  gitWatchDisposed = true;
  gitWatchUnlisten?.();
  gitWatchUnlisten = null;
  gitChangeRefreshScheduler.dispose();
  void explorerBackend.watchWorkspaces(gitWatchOwner, [], watcherExcludes.value).catch(() => undefined);
  fileCursor?.dispose();
  fileCursor = null;
  terminalPick.value = false;
  window.removeEventListener("keydown", onKeydown, true);
  window.removeEventListener("pointerdown", onTerminalPickOutside, true);
  floatHostObserver?.disconnect();
  floatHostObserver = null;
  document.body.classList.remove("is-dragging-inbox-float");
});
</script>

<template>
  <section
    v-motion="{ enter: 'fade' }"
    v-if="stageOpen"
    class="inbox-stage"
    data-workspace-drop="workbench"
    @keydown.capture="fileEditor.keydown"
    @dragover.capture="explorerPane?.handleDragOver($event)"
    @drop.capture="explorerPane?.handleDrop($event)"
  >
    <div
      class="inbox-tool-resize"
      role="separator"
      aria-orientation="vertical"
      :aria-label="t('inbox.tool.resize')"
      tabindex="0"
      @pointerdown="beginPanelResize"
    />
    <div class="inbox-stage-main">
      <header v-if="!useWorkbenchEditor" class="editor-tabbar">
        <div class="inbox-tabbar-main">
        <div ref="railTabsEl" class="editor-tabs vs-scroll">
          <EditorTabButton
            v-for="tab in useWorkbenchEditor ? [] : editorTabs"
            :key="tab.key"
            :tip="tabTip(tab)"
            :name="tab.emptyFiles ? t('workbench.files') : tab.name"
            :active="!activeSurface && tab.key === activeEditorKey"
            :preview="!tab.pinned"
            :dirty="tabDirty(tab)"
            @select="activateEditor(tab)"
            @pin="tab.pinned = true"
            @close="closeEditor(tab)"
            @contextmenu="openTabMenu(tab, $event)"
          >
            <Codicon v-if="tab.emptyFiles" name="files" :size="16" />
            <FileTypeIcon v-else :name="tab.name" />
          </EditorTabButton>
          <EditorTabButton
            v-for="tab in visibleSurfaces"
            :key="tab.key"
            :tip="tab.deviceName || t(surfaceLabel[tab.kind])"
            :name="tab.deviceName || t(surfaceLabel[tab.kind])"
            :active="activeSurfaceKey === tab.key"
            :close-tip="t('inbox.tool.close')"
            @select="selectSurface(tab.key)"
            @close="closeSurface(tab.key)"
          >
            <Codicon v-if="tab.kind === 'details'" name="symbol-property" :size="16" />
            <Codicon v-else-if="tab.kind === 'browser'" name="globe" :size="16" />
            <DeviceIcon v-else-if="tab.kind === 'device'" :name="deviceTabIcon(tab.deviceId ? { id: tab.deviceId, platform: tab.devicePlatform } : 'list')" :size="16" />
            <Codicon v-else-if="tab.kind === 'search'" name="search" :size="16" />
            <Codicon v-else-if="tab.kind === 'changes'" name="source-control" :size="16" />
            <Codicon v-else-if="tab.kind === 'uncommitted'" name="diff-multiple" :size="16" />
            <Codicon v-else-if="tab.kind === 'canvas'" name="dashboard" :size="16" />
          </EditorTabButton>
        </div>
        <div class="inbox-tool-add">
          <UiButton variant="ghost" size="icon" :tip="t('inbox.tool.add')" @click="openAddMenu">
            <Codicon name="add" :size="16" />
          </UiButton>
          <UiButton
            variant="ghost"
            size="icon"
            :tip="t('inbox.tool.closeStage')"
            @click="closeStage"
          >
            <Codicon name="close" :size="16" />
          </UiButton>
        </div>
        </div>
        <div v-if="fileTabActive || activeSurface?.kind === 'changes'" class="inbox-tabbar-actions">
          <UiButton
            v-if="fileTabActive"
            variant="ghost"
            size="icon"
            class="editor-add-tab"
            :tip="t('workbench.files')"
            :aria-pressed="filesVisible"
            :aria-label="t('workbench.files')"
            @click="toggleFiles"
          >
            <Codicon name="list-selection" :size="16" />
          </UiButton>
          <UiButton
            v-if="activeSurface?.kind === 'changes'"
            variant="ghost"
            size="icon"
            class="editor-add-tab"
            :tip="t('workbench.git')"
            :aria-pressed="gitBarOpen"
            :aria-label="t('workbench.git')"
            @click="gitBarOpen = !gitBarOpen"
          >
            <Codicon name="source-control" :size="16" />
          </UiButton>
        </div>
      </header>
      <div class="inbox-stage-body" :class="{ 'has-files': filesVisible && !useWorkbenchEditor }">
        <WorkspaceWorkbench
          v-if="useWorkbenchEditor"
          class="inbox-workbench"
          embedded
          :project-id="railProjectId"
          :workspace-list="workspaces"
          :host-tab-active="hostTabActive"
          :style="{ '--editor-host-side-width': `${filesWidth}px` }"
          ref="workbenchEditor"
          @add-to-chat="emit('addToChat', $event)"
          @editor-open="onWorkbenchEditorOpen"
          @active-file="workbenchFile = $event"
          @select-file-tab="onSelectFileTab"
          @add-tab="openAddMenu"
        >
          <template #host-tabs>
            <EditorTabButton
              v-if="filesTabOpen"
              :tip="memoryTab ? t('projectMemory.title') : t('workbench.files')"
              :name="memoryTab ? t('agent.cap.memory') : t('workbench.files')"
              :active="filesHostActive"
              :close-tip="t('inbox.tool.close')"
              @select="selectFilesTab"
              @close="closeFilesTab"
            >
              <Brain v-if="memoryTab" :size="16" />
              <Codicon v-else name="files" :size="16" />
            </EditorTabButton>
            <EditorTabButton
              v-for="tab in visibleSurfaces"
              :key="tab.key"
              :tip="tab.deviceName || t(surfaceLabel[tab.kind])"
              :name="tab.deviceName || t(surfaceLabel[tab.kind])"
              :active="activeSurfaceKey === tab.key"
              :close-tip="t('inbox.tool.close')"
              @select="selectSurface(tab.key)"
              @close="closeSurface(tab.key)"
            >
              <Codicon v-if="tab.kind === 'details'" name="symbol-property" :size="16" />
              <Codicon v-else-if="tab.kind === 'browser'" name="globe" :size="16" />
              <DeviceIcon v-else-if="tab.kind === 'device'" :name="deviceTabIcon(tab.deviceId ? { id: tab.deviceId, platform: tab.devicePlatform } : 'list')" :size="16" />
              <Codicon v-else-if="tab.kind === 'search'" name="search" :size="16" />
              <Codicon v-else-if="tab.kind === 'changes'" name="source-control" :size="16" />
              <Codicon v-else-if="tab.kind === 'uncommitted'" name="diff-multiple" :size="16" />
              <Codicon v-else-if="tab.kind === 'canvas'" name="dashboard" :size="16" />
            </EditorTabButton>
          </template>
          <template #host-actions>
            <UiButton
              v-if="fileTabActive"
              variant="ghost"
              size="icon"
              class="editor-add-tab"
              :tip="t('workbench.files')"
              :aria-pressed="filesVisible"
              :aria-label="t('workbench.files')"
              @click="toggleFiles"
            >
              <Codicon name="list-selection" :size="16" />
            </UiButton>
            <UiButton
              v-if="fileTabActive && kind === 'project'"
              variant="ghost"
              size="icon"
              class="editor-add-tab"
              :tip="t('workbench.git')"
              :aria-pressed="gitSideVisible"
              :aria-label="t('workbench.git')"
              @click="toggleGitSide"
            >
              <Codicon name="source-control" :size="16" />
            </UiButton>
            <UiButton
              variant="ghost"
              size="icon"
              :tip="t('inbox.tool.closeStage')"
              @click="closeStage"
            >
              <Codicon name="close" :size="16" />
            </UiButton>
          </template>
          <template #host-body>
            <div
              v-for="tab in visibleSurfaces"
              :key="tab.key"
              v-show="!filesHostActive && activeSurfaceKey === tab.key"
              class="inbox-surface-pane"
            >
              <DevicePanel
                v-if="tab.kind === 'device'"
                :mode="tab.deviceId ? 'screen' : 'list'"
                :device-id="tab.deviceId || ''"
                :active="activeSurfaceKey === tab.key"
                @open-device="openDeviceScreen"
                @close="closeSurface(tab.key)"
                @float="onDeviceFloat"
              />
              <InboxBrowser
                v-else-if="tab.kind === 'browser'"
                :links="links"
                :session-id="sessionId"
                :active="railActive && !filesHostActive && activeSurfaceKey === tab.key"
                :browser-id="tab.key"
                :open-url="browserRequestTarget === tab.key ? browserRequest : ''"
                :log-label="logLabel"
                @navigate="browserTabUrls.set(tab.key, $event)"
              />
              <UncommittedChanges
                v-else-if="tab.kind === 'uncommitted'"
                :ref="bindUncommittedChanges"
                :project-id="workspace?.projectId ?? ''"
                :theme="theme"
                :side-width="filesWidth"
                @resize-side="beginFilesResize"
                @attach-file="attachExplorerPath"
              />
              <SearchView
                v-else-if="tab.kind === 'search'"
                :ref="bindSearchView"
                :workspaces="workspaces"
                :preview="false"
                :active="activeSurfaceKey === tab.key"
                :apply-replace="applySearchReplace"
                @open="(workspaceId, path) => openFile(workspaceId, path)"
              />
              <TaskIssueSide
                v-else-if="tab.kind === 'details' && taskId"
                :task-id="taskId"
              />
              <div
                v-else-if="tab.kind === 'requirements' && workflowId"
                class="inbox-requirements"
              >
                <WorkflowOutcome tasks-only :workflow-id="workflowId" :run-id="runId" />
              </div>
              <InboxCanvas
                v-else-if="tab.kind === 'canvas'"
                :session-id="sessionId"
              />
              <SourceControlPanel
                v-else-if="tab.kind === 'changes'"
                :ref="bindSourceControlPanel"
                :project-id="workspace?.projectId ?? ''"
                :workspaces="gitWorkspaces"
                :show-file-history="false"
                :active-path="workbenchFile?.path || ''"
                @open-change="openChangeInGit"
                @open-changes="openChanges"
                @open-file="(target) => openInGit(target.workspaceId, target.path)"
                @merge-focus="emit('mergeFocus', $event)"
                @attach-file="attachExplorerPath"
              />
            </div>
          </template>
          <template #host-side>
            <aside
              class="inbox-files-pane editor-host-side-pane"
              :class="{ 'is-fill': filesHostActive, 'is-open': hostSideVisible }"
              :style="filesHostActive || !hostSideVisible ? undefined : { width: `${filesWidth}px` }"
            >
              <div
                v-if="hostSideVisible && !filesHostActive"
                class="inbox-files-resize"
                role="separator"
                aria-orientation="vertical"
                :aria-label="t('inbox.tool.resize')"
                @pointerdown="beginFilesResize"
              />
              <ProjectMemoryPanel v-if="memoryActive" :key="memoryProjectId" :project-id="memoryProjectId" />
              <SourceControlPanel
                v-else-if="gitSideVisible"
                :ref="bindSourceControlSidebar"
                :project-id="workspace?.projectId ?? ''"
                :workspaces="gitWorkspaces"
                :show-file-history="false"
                :active-path="workbenchFile?.path || ''"
                @open-change="openChangeInGit"
                @open-changes="openChanges"
                @open-file="(target) => openInGit(target.workspaceId, target.path)"
                @merge-focus="emit('mergeFocus', $event)"
                @attach-file="attachExplorerPath"
              />
              <template v-else>
                <WorkspaceExplorer
                  v-if="kind !== 'workflow' && kind !== 'chat'"
                  ref="explorerPane"
                  class="inbox-files-tree"
                  :workspaces="workspaces"
                  :project-id="railProjectId"
                  :active-file="explorerActiveFile"
                  :open-editor-files="explorerOpenFiles"
                  :dirty-count="explorerDirtyCount"
                  @error="onExplorerError"
                  @open-file="(workspaceId, path, pin) => openFile(workspaceId, path, pin)"
                  @rename-editors="(workspaceId, from, to) => onFileTreeRenamed({ workspaceId, from, to })"
                  @close-editors="closeEditorsUnder"
                  @attach="attachExplorerPath"
                  @find-in-folder="findInExplorerFolder"
                  @open-terminal="openExplorerTerminal"
                  @detach-workspace="detachExplorerWorkspace"
                  @open-git-change="openChangeInGit"
                  @compare-files="compareExplorerFiles"
                  @compare-with-saved="compareExplorerSaved"
                  @open-timeline="openExplorerTimeline"
                  @git-changed="refreshGitViews"
                  @insert-terminal-path="insertExplorerPathInTerminal"
                  @notice="(message) => store.reportComposerNotice(message, '', sessionId)"
                />
                <div v-else class="file-tree vs-scroll inbox-files-tree">
                  <section v-if="kind === 'chat'" class="tree-workspace">
                    <div class="tree-workspace-head">
                      <Codicon name="files" class="tree-chevron is-open" :size="10" />
                      <span class="tree-workspace-copy"><strong>{{ t("inbox.tool.chatFiles") }}</strong></span>
                    </div>
                    <button
                      v-for="path in chatFiles"
                      :key="path"
                      type="button"
                      class="tree-entry"
                      @click="openChatFile(path)"
                    >
                      <FileTypeIcon :name="path.split('/').pop() || path" />
                      <UiTooltip :content="path"><span class="tree-name">{{ path.split('/').pop() || path }}</span></UiTooltip>
                    </button>
                  </section>
                </div>
                <UiPaneView v-if="fileHistoryWorkspaceId" class="inbox-files-history">
                  <ScmHistoryListView
                    ref="lineHistoryView"
                    kind="line"
                    :title="t('scm.inspect.lineHistory')"
                    storage-key="multara.inbox.lineHistoryCollapsed"
                    size-key="multara.inbox.lineHistorySize"
                    :workspace-id="fileHistoryWorkspaceId"
                    :path="historyPath"
                    :line="fileLine"
                    :epoch="fileHistoryEpoch"
                    live
                    @open="openHistoryInFiles"
                    @open-file="(path) => openFile(fileHistoryWorkspaceId, path)"
                    @switch-kind="switchHistoryKind"
                  />
                  <ScmHistoryListView
                    ref="fileHistoryView"
                    kind="file"
                    :title="t('scm.inspect.fileHistory')"
                    storage-key="multara.inbox.fileHistoryCollapsed"
                    size-key="multara.inbox.fileHistorySize"
                    :workspace-id="fileHistoryWorkspaceId"
                    :path="historyPath"
                    :line="fileLine"
                    :epoch="fileHistoryEpoch"
                    live
                    @open="openHistoryInFiles"
                    @open-file="(path) => openFile(fileHistoryWorkspaceId, path)"
                    @switch-kind="switchHistoryKind"
                  />
                </UiPaneView>
              </template>
            </aside>
          </template>
        </WorkspaceWorkbench>
        <template v-if="!useWorkbenchEditor">
        <div
          v-for="tab in visibleSurfaces"
          :key="tab.key"
          v-show="activeSurfaceKey === tab.key"
          class="inbox-surface-pane"
        >
          <DevicePanel
            v-if="tab.kind === 'device'"
            :mode="tab.deviceId ? 'screen' : 'list'"
            :device-id="tab.deviceId || ''"
            :active="activeSurfaceKey === tab.key"
            @open-device="openDeviceScreen"
            @close="closeSurface(tab.key)"
            @float="onDeviceFloat"
          />
          <InboxBrowser
            v-else-if="tab.kind === 'browser'"
            :links="links"
            :session-id="sessionId"
            :active="railActive && activeSurfaceKey === tab.key"
            :browser-id="tab.key"
            :open-url="browserRequestTarget === tab.key ? browserRequest : ''"
            :log-label="logLabel"
            @navigate="browserTabUrls.set(tab.key, $event)"
          />
          <UncommittedChanges
            v-else-if="tab.kind === 'uncommitted'"
            :ref="bindUncommittedChanges"
            :project-id="workspace?.projectId ?? ''"
            :theme="theme"
            :side-width="filesWidth"
            @resize-side="beginFilesResize"
            @attach-file="attachExplorerPath"
          />
          <SearchView
            v-else-if="tab.kind === 'search'"
            :ref="bindSearchView"
            :workspaces="workspaces"
            :preview="false"
            :active="activeSurfaceKey === tab.key"
            :apply-replace="applySearchReplace"
            @open="(workspaceId, path) => openFile(workspaceId, path)"
          />
          <TaskIssueSide
            v-else-if="tab.kind === 'details' && taskId"
            :task-id="taskId"
          />
          <div
            v-else-if="tab.kind === 'requirements' && workflowId"
            class="inbox-requirements"
          >
            <WorkflowOutcome tasks-only :workflow-id="workflowId" :run-id="runId" />
          </div>
          <InboxCanvas
            v-else-if="tab.kind === 'canvas'"
            :session-id="sessionId"
          />
          <div
            v-else-if="tab.kind === 'changes'"
            class="inbox-git-split"
            :class="{ 'has-preview': Boolean(gitPreview), 'has-bar': gitBarOpen || !gitPreview }"
          >
            <div v-if="gitPreview" class="inbox-git-preview">
              <CommitMultiDiffEditor
                v-if="gitPreview.commitFiles?.length"
                :diff-id="gitPreview.commitId"
                :files="gitPreview.commitFiles"
                :theme="theme"
                :load-file="(file) => loadInboxCommitDiffFile(file, gitPreview?.commitTargets)"
                @update-file="(file) => gitPreview && patchInboxCommitFile(gitPreview, file)"
                @update-files="(files) => gitPreview && patchInboxCommitFiles(gitPreview, files)"
              />
              <GitDiffEditor
                v-else-if="gitPreview.diff"
                :diff-id="gitPreview.diff.id"
                :original="gitPreview.diff.original"
                :modified="gitPreview.diff.modified"
                :language="gitPreview.diff.language"
                :file-path="gitPreview.path"
                :theme="theme"
                :binary="gitPreview.diff.binary"
              />
              <EditorWithDiff
                v-else
                :file-path="gitPreview.path"
                :workspace-id="gitPreview.workspaceId"
                :content="gitPreview.content"
                :language="gitPreview.language"
                :read-only="gitPreview.readOnly"
                :theme="theme"
                :tab-size="gitIndent.tabSize"
                :insert-spaces="gitIndent.insertSpaces"
                :sticky-scroll="stickyScroll"
                :word-wrap="wordWrap"
                @change="(content, fromUser) => fileEditor.change(gitPreview, content, fromUser)"
                @mount="fileEditor.bind($event, () => gitPreview)"
                @compare-conflict="(payload) => openConflictCompare(gitPreview, payload)"
              />
            </div>
            <aside
              v-show="gitBarOpen || !gitPreview"
              class="inbox-git-bar"
              :style="{ width: `${filesWidth}px` }"
            >
              <div
                class="inbox-files-resize"
                role="separator"
                aria-orientation="vertical"
                :aria-label="t('inbox.tool.resize')"
                @pointerdown="beginFilesResize"
              />
              <SourceControlPanel
                :ref="bindSourceControlPanel"
                :project-id="workspace?.projectId ?? ''"
                :workspaces="gitWorkspaces"
                :show-file-history="false"
                @open-change="openChangeInGit"
                @open-changes="openChanges"
                @open-file="(target) => openInGit(target.workspaceId, target.path)"
                @merge-focus="emit('mergeFocus', $event)"
                @attach-file="attachExplorerPath"
              />
            </aside>
          </div>
        </div>
        </template>
        <div v-if="!useWorkbenchEditor && activeEditor && !activeSurface" class="editor-area" data-workspace-drop="editor">
          <div v-if="activeEditor.emptyFiles && filePreview" class="editor-main">
            <MarkdownSourceSwitch
              v-if="shownMarkdown"
              :model-value="markdownMode"
              @update:model-value="setMarkdownMode"
            />
            <MediaPreview
              v-if="filePreviewMedia"
              :kind="filePreviewMedia"
              :src="filePreview.content"
              :name="filePreview.path"
            />
            <GitDiffEditor
              v-else-if="filePreview.diff"
              :diff-id="filePreview.diff.id"
              :original="filePreview.diff.original"
              :modified="filePreview.diff.modified"
              :language="filePreview.diff.language"
              :file-path="filePreview.path"
              :theme="theme"
              :binary="filePreview.diff.binary"
            />
            <MarkdownPreview
              v-else-if="markdownMode === 'preview' && shownMarkdown"
              :content="filePreview.content"
              :path="filePreview.path"
              @open="openMarkdownLink"
            />
            <EditorWithDiff
              v-show="markdownMode !== 'preview' || !shownMarkdown"
              v-else
              :file-path="filePreview.path"
              :workspace-id="filePreview.workspaceId"
              :content="filePreview.content"
              :language="filePreview.language"
              :read-only="filePreview.readOnly"
              :theme="theme"
              :tab-size="indent.tabSize"
              :insert-spaces="indent.insertSpaces"
              :sticky-scroll="stickyScroll"
              :word-wrap="wordWrap"
              @change="(content, fromUser) => fileEditor.change(filePreview, content, fromUser)"
              @mount="onFileEditorMount"
              @compare-conflict="(payload) => openConflictCompare(filePreview, payload)"
            />
          </div>
          <div v-else-if="activeEditor.emptyFiles" class="empty-file-editor">
            <p>{{ t("inbox.tool.filesEmpty") }}</p>
          </div>
          <div v-else class="editor-main">
            <MarkdownSourceSwitch
              v-if="shownMarkdown"
              :model-value="markdownMode"
              @update:model-value="setMarkdownMode"
            />
            <CommitMultiDiffEditor
              v-if="activeEditor.commitFiles?.length"
              :diff-id="activeEditor.commitId"
              :files="activeEditor.commitFiles"
              :theme="theme"
              :load-file="(file) => loadInboxCommitDiffFile(file, activeEditor?.commitTargets)"
              @update-file="(file) => activeEditor && patchInboxCommitFile(activeEditor, file)"
              @update-files="(files) => activeEditor && patchInboxCommitFiles(activeEditor, files)"
            />
            <GitDiffEditor
              v-else-if="activeEditor.diff"
              :diff-id="activeEditor.diff.id"
              :original="activeEditor.diff.original"
              :modified="activeEditor.diff.modified"
              :language="activeEditor.diff.language"
              :file-path="activeEditor.path"
              :theme="theme"
              :binary="activeEditor.diff.binary"
            />
            <MarkdownPreview
              v-else-if="markdownMode === 'preview' && shownMarkdown"
              :content="activeEditor.content"
              :path="activeEditor.path"
              @open="openMarkdownLink"
            />
            <EditorWithDiff
              v-else
              :file-path="activeEditor.path"
              :workspace-id="activeEditor.workspaceId"
              :content="activeEditor.content"
              :language="activeEditor.language"
              :read-only="activeEditor.readOnly"
              :theme="theme"
              :tab-size="indent.tabSize"
              :insert-spaces="indent.insertSpaces"
              :sticky-scroll="stickyScroll"
              :word-wrap="wordWrap"
              @change="onEditorChange"
              @mount="onFileEditorMount"
              @compare-conflict="(payload) => openConflictCompare(activeEditor, payload)"
            />
          </div>
        </div>
        <aside
          v-if="filesVisible && !useWorkbenchEditor"
          class="inbox-files-pane"
          :style="{ width: `${filesWidth}px` }"
        >
          <div
            class="inbox-files-resize"
            role="separator"
            aria-orientation="vertical"
            :aria-label="t('inbox.tool.resize')"
            @pointerdown="beginFilesResize"
          />
          <WorkspaceExplorer
            v-if="kind !== 'workflow' && kind !== 'chat'"
            ref="explorerPane"
            class="inbox-files-tree"
            :workspaces="workspaces"
            :project-id="railProjectId"
            :active-file="explorerActiveFile"
            :open-editor-files="explorerOpenFiles"
            :dirty-count="explorerDirtyCount"
            @error="onExplorerError"
            @open-file="(workspaceId, path, pin) => openFile(workspaceId, path, pin)"
            @rename-editors="(workspaceId, from, to) => onFileTreeRenamed({ workspaceId, from, to })"
            @close-editors="closeEditorsUnder"
            @attach="attachExplorerPath"
            @find-in-folder="findInExplorerFolder"
            @open-terminal="openExplorerTerminal"
            @detach-workspace="detachExplorerWorkspace"
            @open-git-change="openChangeInGit"
            @compare-files="compareExplorerFiles"
            @compare-with-saved="compareExplorerSaved"
            @open-timeline="openExplorerTimeline"
            @git-changed="refreshGitViews"
            @insert-terminal-path="insertExplorerPathInTerminal"
            @notice="(message) => store.reportComposerNotice(message, '', sessionId)"
          />
          <div v-else class="file-tree vs-scroll inbox-files-tree">
            <section v-if="kind === 'workflow'" class="tree-workspace">
              <WorkspaceFileTree
                v-if="runId"
                embedded
                :state-key="`wf:${runId}`"
                :list-directory="(path) => backend.listWorkflowDirectory(runId || '', path)"
                @open="openWorkflowFile"
              />
              <p v-else class="tree-empty">{{ t("workflow.outcome.emptyFiles") }}</p>
            </section>
            <section v-else-if="kind === 'chat'" class="tree-workspace">
              <div class="tree-workspace-head">
                <Codicon name="files" class="tree-chevron is-open" :size="10" />
                <span class="tree-workspace-copy"><strong>{{ t("inbox.tool.chatFiles") }}</strong></span>
              </div>
              <button
                v-for="path in chatFiles"
                :key="path"
                type="button"
                class="tree-entry"
                @click="openChatFile(path)"
              >
                <FileTypeIcon :name="path.split('/').pop() || path" />
                <UiTooltip :content="path"><span class="tree-name">{{ path.split('/').pop() || path }}</span></UiTooltip>
              </button>
            </section>
          </div>
          <UiPaneView v-if="fileHistoryWorkspaceId" class="inbox-files-history">
            <ScmHistoryListView
              ref="lineHistoryView"
              kind="line"
              :title="t('scm.inspect.lineHistory')"
              storage-key="multara.inbox.lineHistoryCollapsed"
              size-key="multara.inbox.lineHistorySize"
              :workspace-id="fileHistoryWorkspaceId"
              :path="historyPath"
              :line="fileLine"
              :epoch="fileHistoryEpoch"
              live
              @open="openHistoryInFiles"
              @open-file="(path) => openFile(fileHistoryWorkspaceId, path)"
              @switch-kind="switchHistoryKind"
            />
            <ScmHistoryListView
              ref="fileHistoryView"
              kind="file"
              :title="t('scm.inspect.fileHistory')"
              storage-key="multara.inbox.fileHistoryCollapsed"
              size-key="multara.inbox.fileHistorySize"
              :workspace-id="fileHistoryWorkspaceId"
              :path="historyPath"
              :line="fileLine"
              :epoch="fileHistoryEpoch"
              live
              @open="openHistoryInFiles"
              @open-file="(path) => openFile(fileHistoryWorkspaceId, path)"
              @switch-kind="switchHistoryKind"
            />
          </UiPaneView>
        </aside>
      </div>
      <p v-if="editorError" class="form-error" role="alert">{{ editorError }}</p>
    </div>
    <ContextMenu
      v-if="tabMenu"
      :x="tabMenu.x"
      :y="tabMenu.y"
      :items="tabMenuItems"
      @select="onTabMenuSelect"
      @close="tabMenu = null"
    />
  </section>
  <!-- keep-alive 停用时关掉 Teleport，避免残留悬浮栏抢点击、改到后台实例 -->
  <Teleport defer :to="floatHostSelector || '.inbox-detail.chat-surface'" :disabled="!railActive">
    <nav
      v-if="railActive"
      ref="floatEl"
      class="inbox-float"
      :style="floatStyle"
      :aria-label="t('inbox.tool.rail')"
    >
      <div
        class="inbox-float-handle"
        :class="{ 'is-dragging': floatDragging }"
        aria-hidden="true"
        @pointerdown="onFloatDown"
        @pointermove="onFloatMove"
        @pointerup="onFloatUp"
        @pointercancel="onFloatUp"
      >
        <Codicon name="gripper" class="inbox-float-grip" />
      </div>
      <UiButton
        v-if="kind === 'project'"
        variant="ghost"
        size="icon"
        :tip="t('inbox.tool.changes')"
        :aria-pressed="activeSurface?.kind === 'changes'"
        @click="openGitList"
      >
        <Codicon name="source-control" :size="16" />
      </UiButton>
      <UiButton
        v-if="kind === 'project'"
        variant="ghost"
        size="icon"
        :tip="t('inbox.tool.uncommitted')"
        :aria-pressed="activeSurface?.kind === 'uncommitted'"
        @click="openUncommitted"
      >
        <Codicon name="diff-multiple" :size="16" />
      </UiButton>
      <UiButton
        v-if="kind === 'project' || kind === 'workflow' || (kind === 'chat' && chatFiles.length)"
        variant="ghost"
        size="icon"
        :tip="kind === 'workflow' ? t('workflow.outcome.files') : kind === 'chat' ? t('inbox.tool.chatFiles') : t('workbench.files')"
        :aria-pressed="useWorkbenchEditor ? ((filesHostActive && !memoryTab) || filesVisible) : (Boolean(activeEditor?.emptyFiles) && !activeSurface)"
        @click="showFiles"
      >
        <Codicon name="files" :size="16" />
      </UiButton>
      <UiButton
        v-if="kind === 'project' && memoryProjectId"
        variant="ghost"
        size="icon"
        :tip="t('projectMemory.title')"
        :aria-pressed="memoryActive"
        @click="toggleMemory"
      >
        <Brain :size="16" />
      </UiButton>
      <UiButton
        v-if="kind === 'workflow'"
        variant="ghost"
        size="icon"
        :tip="t('workflow.outcome.tasks')"
        :aria-pressed="activeSurface?.kind === 'requirements'"
        @click="openSurface('requirements', 'singleton')"
      >
        <Codicon name="repo" :size="16" />
      </UiButton>
      <UiButton
        v-if="kind === 'task'"
        variant="ghost"
        size="icon"
        :tip="t('tasks.propertiesPanel')"
        :aria-pressed="activeSurface?.kind === 'details'"
        @click="openSurface('details', 'singleton')"
      >
        <Codicon name="symbol-property" :size="16" />
      </UiButton>
      <UiButton
        variant="ghost"
        size="icon"
        :tip="t('inbox.tool.browser')"
        :aria-pressed="activeSurface?.kind === 'browser'"
        @click="openSurface('browser', 'fresh')"
      >
        <Codicon name="globe" :size="16" />
      </UiButton>
      <UiButton
        variant="ghost"
        size="icon"
        :tip="t('workbench.deviceTab')"
        :aria-pressed="activeSurface?.kind === 'device'"
        @click="openSurface('device', 'singleton')"
      >
        <DeviceIcon name="phone" :size="16" />
      </UiButton>
      <UiButton
        v-if="surfaceAllowed('canvas')"
        variant="ghost"
        size="icon"
        :tip="t('canvas.surface')"
        :aria-pressed="activeSurface?.kind === 'canvas'"
        @click="openSurface('canvas', 'singleton')"
      >
        <Codicon name="dashboard" :size="16" />
      </UiButton>
      <span class="inbox-float-separator" role="separator" />
      <UiButton
        variant="ghost"
        size="icon"
        :tip="t('inbox.tool.terminal')"
        :aria-pressed="terminalOpen && sessions.length > 0"
        @click="toggleTerminal"
      >
        <Codicon name="terminal" :size="16" />
      </UiButton>
    </nav>
  </Teleport>
  <ContextMenu
    v-if="addMenu"
    fit
    :x="addMenu.x"
    :y="addMenu.y"
    :items="addMenuItems"
    @select="onAddMenu"
    @close="addMenu = null"
  />
  <Teleport to="body">
    <div v-if="terminalPick" class="inbox-terminal-pick">
      <div
        v-motion="'dropdown'"
        ref="terminalPickEl"
        class="quick-pick"
        role="dialog"
        :aria-label="t('workbench.terminalPickTitle')"
      >
        <input
          ref="terminalPickInput"
          v-model="terminalPickQuery"
          :placeholder="t('workbench.terminalPickPlaceholder')"
          :aria-label="t('workbench.terminalPickTitle')"
          @keydown.escape.stop="terminalPick = false"
          @keydown.enter.prevent="confirmTerminalPick"
          @keydown.down.prevent="moveTerminalPick(1)"
          @keydown.up.prevent="moveTerminalPick(-1)"
        />
        <button
          v-for="(item, index) in terminalPickChoices"
          :key="item.id"
          type="button"
          :class="{ active: index === terminalPickIndex }"
          @click="openTerminalFor(item)"
          @mouseenter="terminalPickIndex = index"
        >
          <Codicon :name="item.kind === 'git' ? 'repo' : 'folder'" :size="16" />
          <span>{{ item.name }}</span>
        </button>
        <p v-if="!terminalPickChoices.length">{{ t('workbench.noMatchingProjects') }}</p>
      </div>
    </div>
  </Teleport>
  <div v-if="terminalOpen && sessions.length" class="inbox-chat-terminal">
    <TerminalPanel
      :sessions="sessions"
      :active-id="activeTerminalId"
      :height="terminalHeight"
      new-title=""
      :profiles="profiles"
      :default-profile="defaultProfile"
      :open="terminalOpen && sessions.length > 0"
      :workspaces="workspaces"
      @close="closeTerminal"
      @new="createTerminal"
      @split="splitTerminal"
      @select="selectTerminal"
      @kill="killTerminal"
      @reorder="reorderTerminalSessions"
      @resize="beginTerminalResize"
      @patch="patchTerminalSession"
      @open-url="showBrowser"
      @open-path="openTerminalPath"
      @add-to-chat="addTerminalSelectionToChat"
      @default-profile="setDefaultProfile"
    />
  </div>
</template>
