<script setup lang="ts">
import {
  computed,
  markRaw,
  nextTick,
  onActivated,
  onBeforeUnmount,
  onDeactivated,
  onMounted,
  provide,
  ref,
  shallowRef,
  watch,
  watchEffect,
} from "vue";
import { useRoute } from "vue-router";
import { vMotion } from "../ui/motion";
import { copyText as writeClipboard } from "../utils/clipboard";
import { isApplePlatform } from "../utils/platform";
import { confirmDialog } from "./ui/confirm-dialog";
import { registerCloseSurface } from "./close-surface";
import { t } from "../i18n";
import ExtensionSlot from "../extensions/ExtensionSlot.vue";
import { titlebarDetail } from "../stores/titlebar";
import { recordComposerRecent } from "../stores/composer-recent-paths";
import { composerOpenEditorsKey } from "./chat/composer-attach-sources";
import {
  ArrowUpRight,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  ChevronUp,
} from "@lucide/vue";
import { monaco } from "../monaco";
import {
  AUTO_DETECT_LANGUAGE,
  editorLanguageKey,
  listSelectableLanguages,
} from "../monaco-language";
import type * as Monaco from "monaco-editor";
import type { DiffHunk } from "../domain/diff";
import type {
  CanvasInstance,
  ChatMessage,
  EditorSelectionContext,
  FileContent,
  FileEntry,
  GitFileStatus,
  GitRepositoryStatus,
  Workspace,
} from "../domain/types";
import { applyKeepHunk, applyReversePatch } from "../utils/diff-engine";
import ChatPanel from "./ChatPanel.vue";
import AddWorkspaceModal from "./dashboard/AddWorkspaceModal.vue";
import ExplorerTreeList from "./workbench/ExplorerTreeList.vue";
import FileTypeIcon from "./FileTypeIcon.vue";
import EditorTabButton from "./workbench/EditorTabButton.vue";
import { keepUnloadedCanvasTab, requirementSessionIds, visibleCanvasInstances } from "./workbench/canvas-tabs";
import SourceControlPanel from "./SourceControlPanel.vue";
import CommitMultiDiffEditor, { type CommitDiffFile } from "./scm/CommitMultiDiffEditor.vue";
import GitDiffEditor from "./scm/GitDiffEditor.vue";
import ContextMenu, { type ContextMenuItem } from "./ui/ContextMenu.vue";
import { explorerKey, explorerShortcutLabels, type ExplorerKeyResult } from "./workbench/explorer-keys";
import ExplorerDialog from "./workbench/explorer/ExplorerDialog.vue";
import { applyFind, buildExplorerRows, soleCompressibleChild, type ExplorerRow, type ExplorerRowNode } from "./workbench/explorer/explorer-rows";
import { isExcluded } from "./workbench/explorer/explorer-glob";
import { explorerHoverTitle, highlightName } from "./workbench/explorer/explorer-format";
import { renameSelection, validateFileName, wellFormedFileName } from "./workbench/explorer/explorer-names";
import { isCopyDrag } from "./workbench/explorer/explorer-dnd";
import { distinctParents } from "./workbench/explorer/explorer-selection";
import { collectDroppedItems, type DroppedItem } from "./workbench/explorer/explorer-import";
import { explorerItemKey, useExplorer, type ExplorerItem } from "./workbench/explorer/use-explorer";
import { treeGuideLeft, treeRowPad } from "./workbench/tree-layout";
import * as explorerBackend from "../services/explorer-backend";
import { diskChangedUnderEdits } from "./workbench/disk-under-edits";
import {
  activateUnsavedEditor,
  askUnsaved,
  registerUnsavedEditor,
  type UnsavedEditorOwner,
} from "./workbench/unsaved-editor";
import {
  fileNameOf,
  joinWorkPath,
  detachWorkspacePrompt,
  workspaceBranchName,
  workspaceMode,
  workspaceModeHint,
  workspaceModeLabel,
  workspaceSubtitle,
} from "./workbench/workspace-mode";
import {
  mergeFetchedRecordEntry,
  recordFromFetchedKeys,
} from "./workbench/async-record";
import GitStatusBadge from "./workbench/GitStatusBadge.vue";
import { gitWorkspacesForProject } from "./scm/merge-targets";
import { gitStatusForWorkspaces } from "./workbench/git-status-scope";
import { gitStatusClass, gitStatusLetter, gitStatusTitle } from "./workbench/tree-git-status";
import { buildTreeGitIndex } from "./workbench/tree-git-index";
import {
  filePathMatchesReference,
  isAbsoluteFsPath,
  matchLongestWorkspaceRoot,
  normalizeFsPath,
  relativeToolPath,
  pathWithoutWorktreeDir,
  workspaceFileLabel,
  type LocatedFile,
  type WorkspacePathRoot,
} from "./workbench/workspace-file-location";
import QuickOpen from "./workbench/QuickOpen.vue";
import type { QuickOpenFile } from "./workbench/quick-open";
import { isPreviewMedia, loadScmDiff, scmDiffId, scmOpensAsFile } from "./workbench/scm-diff";
import { mergeStageDialogs, resolveMergeStage } from "./workbench/scm-stage-conflict";
import { mergeConflictKind } from "./workbench/tree-git-status";
import { fileNameFromFileUrl, fileUrlFromPath } from "../views/inbox/inbox-browser-links";
import { localHistoryEntry, recordLocalHistory, renameLocalHistoryPath } from "./workbench/local-history";
import { scmGroups, type ScmOpenChangesPayload, type ScmOpenTarget } from "./workbench/scm-groups";
import { bindEditorZoom } from "./workbench/monaco-zoom";
import { createRefreshScheduler } from "./workbench/refresh-scheduler";
import EditorWithDiff from "./workbench/EditorWithDiff.vue";
import MergeEditorInputs from "./workbench/MergeEditorInputs.vue";
import { compareConflictTexts, findMergeConflicts } from "./workbench/merge-conflict";
import type { BlameWorkbenchAction } from "./workbench/git-blame-editor";
import MediaPreview from "./workbench/MediaPreview.vue";
import MarkdownPreview from "./workbench/MarkdownPreview.vue";
import MarkdownSourceSwitch from "./workbench/MarkdownSourceSwitch.vue";
import { isHtmlFile, isMarkdownFile } from "./workbench/markdown-source";
import EditorBreadcrumbs from "./workbench/EditorBreadcrumbs.vue";
import EditorOutline from "./workbench/EditorOutline.vue";
import ExplorerTimeline from "./workbench/ExplorerTimeline.vue";
import SearchView from "./workbench/SearchView.vue";
import DevicePanel from "./workbench/DevicePanel.vue";
import { deviceFloat, floatDevice, takeDockedDevice } from "../stores/device-float";
import DeviceIcon from "./workbench/DeviceIcon.vue";
import { devicePlatformOf, deviceTabIcon, type DevicePlatform } from "./workbench/device-tab-icon";
import TerminalPanel, { type TerminalTab } from "./workbench/TerminalPanel.vue";
import { terminalSelectionContext } from "./workbench/terminal-selection";
import WorkbenchViewTabs from "./workbench/WorkbenchViewTabs.vue";
import {
  WORKBENCH_VIEW,
  editorLockOptions,
  sidebarTabForView,
  useWorkbenchView,
  viewForSidebarTab,
  workbenchColumns,
} from "./workbench/workbench-view";
import "./workbench/workbench-layout.css";
import { createDragFrame } from "../ui/drag-frame";
import { useViewport } from "../ui/viewport";
import { bindDismissableLayer } from "./ui/dismissable-layer";
import { useDiffStore } from "../stores/diff";
import EditorZoomHud from "./workbench/EditorZoomHud.vue";
import { detectEol, detectIndent, convertEol, type EditorEol } from "../editor/eol";
import {
  editorOptionsFromConfig,
  matchEditorConfig,
  parseEditorConfig,
  type EditorConfigSection,
} from "../editor/editorconfig";
import { enclosingOutline, fileBreadcrumbs, outlineFromContent, type OutlineItem } from "../editor/outline";
import {
  compilerOptionsFromTsconfig,
  parseTsconfigJson,
  type WorkspaceCompilerOptions,
} from "../editor/tsconfig-options";
import { monacoThemeName, currentDocumentTheme, watchDocumentTheme } from "../editor/monaco-workspace";
import { codeIndex } from "../editor/code-index";
import {
  installCodeNavigation,
  refreshNavigationIndex,
  registerWorkspaceOpener,
  releaseNavigationWorkspaces,
  setNavigationWorkspaces,
} from "../editor/code-navigation";
import {
  PREVIEW_PROJECT_ID,
  previewDirectoryChildren,
  previewFileContent,
  previewGitRepository,
  previewGitRepositoryB,
  previewRootEntries,
  previewWorkspace,
  previewWorkspaceB,
} from "./workbench/preview-workspace";
import {
  beginWorkspaceFilePointerDrag,
  isWorkspaceFileDrag,
  readWorkspaceFileDragData,
  resolvePathInWorkspaces,
} from "./chat/workspace-file-drag";
import { isOversizedInlineSelection } from "./chat/composer-content";
import { OS_DROP_EVENT, onOsDropHover, type OsDropDetail } from "./chat/os-file-drop";
import { isCanvasEnabled } from "./chat/genui/block";
import { itemKind, toolPath } from "./chat/timeline-display";
import * as backend from "../services/backend";
import InboxBrowser from "../views/inbox/InboxBrowser.vue";
import { forgetTerminal, runningTerminals, terminalFocus, trackTerminal } from "../stores/running-terminals";
import { activeTerminalSessionId, terminalSessions } from "../stores/terminal-sessions";
import { readProjectTerminalOpen, writeProjectTerminalOpen } from "../stores/terminal-layout";
import { allowTerminalFocus, resolveTerminalRevealTab } from "../stores/terminal-reveal";
import { useAppStore } from "../stores/app";
import { useRemoteStore } from "../stores/remote";
import { gateMenuItems, type MenuGate } from "./remote/remote-gate";
import { showToast } from "./ui/toast";
import { registerSurfaceCtl, type SurfaceCtlPayload, type SurfaceCtlResult } from "../stores/surface-ctl";
import { useCanvasStore } from "../stores/canvas";
import UiFrame from "./UiFrame.vue";
import { useEditorStatusStore } from "../stores/editor-status";

const props = withDefaults(
  defineProps<{
    projectId?: string | null;
    preview?: boolean;
    previewInteractive?: boolean;
    previewMessages?: ChatMessage[];
    previewComposerText?: string;
    previewTitle?: string;
    previewSessionTitle?: string | null;
    previewBusy?: boolean;
  }>(),
  {
    projectId: null,
    preview: false,
    previewInteractive: false,
    previewMessages: () => [],
    previewComposerText: "",
    previewTitle: t("workbench.previewTitle"),
    previewSessionTitle: null,
    previewBusy: false,
  },
);

const route = useRoute();
const store = useAppStore();
const remote = useRemoteStore();
const canvas = useCanvasStore();
const diffStore = useDiffStore();
const editorStatus = useEditorStatusStore();

function ownsEditorStatus() {
  return props.preview ? route.path === "/preview" : route.path.startsWith("/projects/");
}
const projectId = computed(() => props.projectId ?? "");
const project = computed(() =>
  store.data?.projects.find((item) => item.id === projectId.value),
);
const detachedWorkspaceIds = ref(new Set<string>());
const workspaces = computed(() => {
  const source = props.preview
    ? [previewWorkspace, previewWorkspaceB]
    : (() => {
        const shared =
          store.data?.workspaces.filter(
            (item) => item.projectId === projectId.value && !item.sessionId,
          ) ?? [];
        if (!store.activeSessionId) return shared;
        const session = store.data?.sessions.find((item) => item.id === store.activeSessionId);
        if (session?.projectId !== projectId.value) return shared;
        return store.sessionWorkspaces(store.activeSessionId);
      })();
  return source.filter((item) => !detachedWorkspaceIds.value.has(item.id));
});
/** Git 列表跟需求上的冲突合并走，不跟右边选中的聊天 tab。 */
const gitWorkspaces = computed(() => {
  if (props.preview) return workspaces.value;
  return gitWorkspacesForProject(
    store.data?.workspaces ?? [],
    store.data?.mergeSessions,
    projectId.value,
  ).filter((item) => !detachedWorkspaceIds.value.has(item.id));
});
const chatPanel = ref<{
  insertChip: (item: EditorSelectionContext) => void;
  insertText: (value: string) => void;
  addPastedImage: () => void;
  addAttachment: (name: string, mimeType: string) => void;
  attachWorkspaceFile: (file: {
    workspaceId: string;
    path: string;
    isDirectory?: boolean;
  }) => void;
  clearComposer: () => void;
  focus: () => void;
} | null>(null);
const workspaceRoots = ref<Record<string, FileEntry[]>>({});
const directoryChildren = ref<Record<string, FileEntry[]>>({});
const expandedDirectories = ref(new Set<string>());
const expandedWorkspaces = ref(new Set<string>());
const loadingDirectories = ref(new Set<string>());
const activeFile = ref<FileContent | null>(null);
const originalContent = ref("");
type EditorTab = {
  workspaceId: string;
  path: string;
  pinned: boolean;
  file: FileContent;
  original: string;
  /** 用户在编辑器里改过；打开、换行符同步、智能体刷盘都不算。 */
  userEdited?: boolean;
  detectedLanguage: string;
  gitDiff?: {
    id: string;
    original: string;
    modified: string;
    binary: boolean;
    label: string;
    short: string;
    badge?: string;
    icon?: string;
    tabName?: string;
    /** MultiDiff：一次打开整个提交 */
    commitFiles?: CommitDiffFile[];
    /** 这份 diff 从哪一组打开，用来决定槽上的暂存 / 还原 */
    source?: { group: ScmOpenTarget["group"]; status?: string };
  };
  /** Canvas 标签（生成式界面 L2）：归属需求。切对话不拿掉；关标签只改可见性 */
  canvas?: { sessionId: string; instanceId: string; title: string };
  /** 编辑器里的浏览器页，和文件标签并列 */
  browser?: { id: string; url: string };
  /** 设备列表，或某一台已打开设备的画面 */
  device?: "list" | { id: string; name: string; platform?: DevicePlatform };
};
const editorTabs = ref<EditorTab[]>([]);
/** 不是磁盘文件的标签（diff、Canvas）：不读写编辑器内容、不保存、不重载 */
function isVirtualTab(tab: EditorTab) {
  return Boolean(tab.gitDiff || tab.canvas || tab.browser || tab.device);
}
provide(
  composerOpenEditorsKey,
  computed(() =>
    editorTabs.value.filter((tab) => !tab.canvas && !tab.browser && !tab.device).map((tab) => ({
      workspaceId: tab.workspaceId,
      path: tab.path,
      isDirectory: false,
    })),
  ),
);
const searchOpenEditorPaths = computed(() =>
  editorTabs.value
    .filter((tab) => !tab.canvas && !tab.browser && !tab.gitDiff && !tab.device)
    .map((tab) => ({ workspaceId: tab.workspaceId, path: tab.path })),
);
const markdownModes = ref<Record<string, "preview" | "source">>({});
const isMacOS = isApplePlatform();
const explorerKeys = explorerShortcutLabels(isMacOS);
const editorShortcutGroups = computed(() => {
  const mod = isMacOS ? "⌘" : "Ctrl";
  const item = (label: string, keys: string[][]) => ({ label: t(label), keys });
  return [
    {
      title: t("workbench.shortcut.group.chat"),
      items: [
        item("workbench.shortcut.send", [["Enter"]]),
        item("workbench.shortcut.newline", [["Shift", "Enter"]]),
        item("workbench.shortcut.attach", [[mod, "I"]]),
      ],
    },
    {
      title: t("workbench.shortcut.group.session"),
      items: [
        item("workbench.shortcut.newSession", [[mod, "T"]]),
      ],
    },
    {
      title: t("workbench.shortcut.group.editor"),
      items: [
        item("workbench.shortcut.save", [[mod, "S"]]),
        item("workbench.shortcut.closeTab", [[mod, "W"]]),
        item("workbench.shortcut.closeSaved", [[mod, "K"], ["U"]]),
        item("workbench.shortcut.closeAll", [[mod, "K"], ["W"]]),
      ],
    },
    {
      title: t("workbench.shortcut.group.view"),
      items: [
        item("workbench.shortcut.search", [[mod, "Shift", "F"]]),
        item("workbench.shortcut.newTerminal", [[mod, "`"]]),
        item("workbench.shortcut.zoomIn", [[mod, "="]]),
        item("workbench.shortcut.zoomOut", [[mod, "-"]]),
        item("workbench.shortcut.zoomReset", [[mod, "0"]]),
      ],
    },
  ];
});
const activeEditorKey = ref("");
const editorTabsEl = ref<HTMLElement | null>(null);
const tabMenu = ref<{ x: number; y: number; tab: EditorTab } | null>(null);
let tabChord = false;
let tabChordTimer = 0;
const loading = ref(false);
const saving = ref(false);
const error = ref("");
const OUTLINE_DEBOUNCE_MS = 300;
const PENDING_DIFF_DEBOUNCE_MS = 300;
/** 缩进检测只采样文件开头这些行。 */
const INDENT_SAMPLE_LINES = 80;
const AGENT_DISK_CHANGE = () => t("workbench.agentDiskChange");
const GIT_DISK_CHANGE = () => t("workbench.gitDiskChange");
const externalChangePending = ref(false);
const externalChangeMessage = ref(AGENT_DISK_CHANGE());
const diskChangeNotes = new Map<string, string>();
const LEFT_TABS = ["files", "git", "search"] as const;
type LeftTab = (typeof LEFT_TABS)[number];
const leftTab = ref<LeftTab>("files");
const searchView = ref<{
  findIn: (workspaceId: string, include: string) => void;
  focusSearch: () => void;
} | null>(null);
const terminalOpen = ref(
  props.preview ? false : readProjectTerminalOpen("workbench", props.projectId ?? ""),
);
const terminalHeight = ref(Number(localStorage.getItem("multara.panel.terminalHeight")) || 240);
const previewTerminals = ref<TerminalTab[]>([]);
const previewActiveTerminalId = ref("");
const terminalTabs = props.preview ? previewTerminals : terminalSessions;
const activeTerminalId = props.preview ? previewActiveTerminalId : activeTerminalSessionId;
/** 只展示当前需求工作区的终端；其它需求的会话留在 store 里，切回去还能接着用。 */
const visibleTerminalTabs = computed(() => {
  if (props.preview) return previewTerminals.value;
  const ids = new Set(workspaces.value.map((item) => item.id));
  return terminalSessions.value.filter((item) => ids.has(item.workspaceId) && !item.pending);
});
const terminalProfiles = ref<backend.TerminalProfile[]>([]);
const defaultTerminalProfile = ref(localStorage.getItem("multara.terminal.defaultProfile") || "");
const pendingTerminalProfile = ref<string | undefined>();
const terminalPanel = ref<{ focus: () => void; fit: () => void; write: (id: string, text: string) => void } | null>(null);
const terminalPick = ref(false);
const terminalPickReuse = ref(false);
const terminalPickQuery = ref("");
const terminalPickIndex = ref(0);
const terminalPickInput = ref<HTMLInputElement | null>(null);
const terminalPickEl = ref<HTMLElement | null>(null);
const newTerminalTitle = computed(() => t("workbench.newTerminal", { keys: isMacOS ? "⌘⇧`" : "Ctrl+Shift+`" }));
const terminalPickChoices = computed(() => {
  const query = terminalPickQuery.value.trim().toLowerCase();
  return workspaces.value.filter((workspace) => {
    if (!query) return true;
    const path = workspace.workPath || workspace.sourcePath;
    return workspace.name.toLowerCase().includes(query) || path.toLowerCase().includes(query);
  });
});
const sidebarTabsEl = ref<HTMLElement | null>(null);
const sidebarTabsOverflow = ref(false);
let sidebarTabsObserver: ResizeObserver | null = null;
const editorConfigByWorkspace = ref<Record<string, EditorConfigSection[]>>({});
const indentOverrides = ref<Record<string, { insertSpaces: boolean; tabSize: number }>>({});
const eolOverrides = ref<Record<string, EditorEol>>({});
const editorTheme = ref(monacoThemeName(currentDocumentTheme()));
// 只整体替换、从不原地修改，用 shallowRef 避免把成千上万条变更都包成深响应式。
const gitRepositories = shallowRef<GitRepositoryStatus[]>([]);
const gitEpoch = ref(0);
const gitChangeCount = computed(() =>
  gitRepositories.value.reduce((sum, repository) => sum + repository.changes.length, 0),
);
const sourceControlPanel = ref<InstanceType<typeof SourceControlPanel> | null>(
  null,
);
const gitChangeRefreshScheduler = createRefreshScheduler(refreshGitViews);
const diskChangeRefreshScheduler = createRefreshScheduler(refreshWorkspaceAfterDiskChange);
const leftPanelWidth = ref(
  Number(localStorage.getItem("multara.workspace.leftWidth")) || 268,
);
const treeMenu = ref<{
  x: number;
  y: number;
  workspaceId: string;
  entry: FileEntry | null;
} | null>(null);
/** 复用仪表盘「添加项目」弹窗，由文件树右键「添加项目」或拖入文件夹打开 */
const showAddWorkspaceModal = ref(false);
const addWorkspaceInitialPaths = ref<string[]>([]);

function closeAddWorkspaceModal() {
  showAddWorkspaceModal.value = false;
  addWorkspaceInitialPaths.value = [];
}

function openAddWorkspaceModal(paths: string[] = []) {
  if (props.preview || !projectId.value) return;
  addWorkspaceInitialPaths.value = paths;
  showAddWorkspaceModal.value = true;
}

const osFolderDropPrompt = ref<{ items: DroppedItem[]; target: ExplorerItem | null } | null>(null);

const osFolderDropMessage = computed(() => {
  const prompt = osFolderDropPrompt.value;
  if (!prompt) return "";
  if (prompt.items.length === 1) {
    return t("workbench.osDrop.folder", { name: prompt.items[0]?.name ?? "" });
  }
  return t("workbench.osDrop.folders");
});

const osFolderDropCopyLabel = computed(() => {
  const count = osFolderDropPrompt.value?.items.length ?? 0;
  return count > 1 ? t("workbench.osDrop.copyFolders") : t("workbench.osDrop.copyFolder");
});

const osFolderDropAddLabel = computed(() => {
  const count = osFolderDropPrompt.value?.items.length ?? 0;
  return count > 1 ? t("workbench.osDrop.addFolders") : t("workbench.osDrop.addFolder");
});

function isExternalOsFolderDrop(items: DroppedItem[]) {
  const folders = items.filter(
    (item) => item.isDirectory && item.nativePath && !resolveDroppedOsFile(item.nativePath),
  );
  return folders.length > 0 && folders.length === items.length;
}

function isExplorerRootDropTarget(target: ExplorerItem | null) {
  return !target || (target.isDirectory && !target.path);
}

function defaultExplorerDropTarget(): ExplorerItem | null {
  const selected = selectedTree.value;
  if (selected) {
    return treeItem(selected.workspaceId, selected.path, selected.isDirectory);
  }
  const workspaceId = workspaces.value[0]?.id;
  if (!workspaceId) return null;
  return treeItem(workspaceId, "", true);
}

function closeOsFolderDropPrompt() {
  osFolderDropPrompt.value = null;
}

async function resolveOsFolderDrop(choice: "copy" | "add" | null) {
  const prompt = osFolderDropPrompt.value;
  osFolderDropPrompt.value = null;
  if (!prompt || !choice) return;
  const paths = prompt.items
    .map((item) => item.nativePath)
    .filter((path): path is string => Boolean(path));
  if (choice === "add") {
    openAddWorkspaceModal(paths);
    return;
  }
  const anchor = prompt.target ?? defaultExplorerDropTarget();
  await explorer.importDropped(prompt.items, anchor);
}

const treeEdit = ref<{
  workspaceId: string;
  parentPath: string;
  mode: "file" | "folder" | "rename";
  name: string;
  path?: string;
  depth: number;
} | null>(null);
const treeEditInput = ref<HTMLInputElement | null>(null);
const lastExplorerWorkspaceId = ref("");
const selectedTree = computed(() => {
  const item = explorer.focusedItem.value;
  return item ? { workspaceId: item.workspaceId, path: item.path, isDirectory: item.isDirectory } : null;
});

function rememberWorkspace(workspaceId: string) {
  lastExplorerWorkspaceId.value = workspaceId;
}

function treeItem(workspaceId: string, path: string, isDirectory: boolean): ExplorerItem {
  const workspace = workspaceById(workspaceId);
  return {
    key: explorerItemKey(workspaceId, path),
    workspaceId,
    path,
    name: path ? fileNameOf(path) : (workspace?.name ?? ""),
    isDirectory,
    readonly: false,
  };
}

function selectTreeEntry(
  workspaceId: string,
  path: string,
  isDirectory: boolean,
) {
  rememberWorkspace(workspaceId);
  explorer.select(treeItem(workspaceId, path, isDirectory));
}

function clearTreeSelection() {
  explorer.clearSelection();
}

function isTreeSelected(workspaceId: string, path: string) {
  return explorer.isSelected(explorerItemKey(workspaceId, path));
}

function isWorkspaceTreeSelected(workspaceId: string) {
  return explorer.isSelected(explorerItemKey(workspaceId, ""));
}

/** 没有选中项时落到上次使用的工作区（否则第一个）的根目录。 */
function startCreateInSelection(isFolder: boolean) {
  const selected = selectedTree.value;
  if (!selected) {
    const workspace = workspaceById(lastExplorerWorkspaceId.value) ?? workspaces.value[0];
    if (workspace) startCreate(workspace.id, "", isFolder);
    return;
  }
  const parentPath = selected.isDirectory
    ? selected.path
    : parentPathOf(selected.path);
  startCreate(selected.workspaceId, parentPath, isFolder);
}

function setTreeEditInput(el: unknown) {
  treeEditInput.value =
    el instanceof HTMLInputElement ? el : treeEditInput.value;
}

const treeEditSubmitted = ref(false);
const treeEditAcceptBlur = ref(false);
const treeEditProblem = computed(() => {
  const edit = treeEdit.value;
  if (!edit) return null;
  const siblings = new Set(readTreeLevel(edit.workspaceId, edit.parentPath).map((entry) => entry.name));
  return validateFileName(edit.name, {
    currentName: edit.mode === "rename" && edit.path ? fileNameOf(edit.path) : undefined,
    siblingExists: (name) => siblings.has(name),
    isWindows: explorer.isWindows,
  });
});
const treeEditNotice = computed(() => {
  const problem = treeEditProblem.value;
  const name = wellFormedFileName(treeEdit.value?.name ?? "");
  if (problem && (!name || /^\s+$/.test(name)) && !treeEditSubmitted.value) return null;
  return problem;
});

function focusTreeEditInput() {
  treeEditAcceptBlur.value = false;
  void nextTick(() => {
    const input = treeEditInput.value;
    input?.focus();
    requestAnimationFrame(() => {
      if (treeEdit.value && document.activeElement !== input) input?.focus();
      treeEditAcceptBlur.value = true;
    });
  });
}

function onTreeEditBlur() {
  if (!treeEditAcceptBlur.value) return;
  void commitTreeEdit();
}

function onTreeEditKeydown(event: KeyboardEvent) {
  if (event.key === "Enter") {
    event.preventDefault();
    treeEditSubmitted.value = true;
    if (treeEditProblem.value?.severity === "error") return;
    void commitTreeEdit();
    return;
  }
  if (event.key === "Escape") {
    event.preventDefault();
    treeEdit.value = null;
    void nextTick(focusSelectedTreeRow);
  }
}
const workspaceTitle = computed(() =>
  props.preview ? props.previewTitle : (project.value?.name ?? t("workbench.projectFallback")),
);
const workspaceSummary = computed(() => {
  if (props.preview) return t("workbench.testTitle");
  const gitCount = workspaces.value.filter(
    (item) => item.kind === "git",
  ).length;
  const folderCount = workspaces.value.length - gitCount;
  if (!gitCount && !folderCount) return t("workbench.noProjects");
  if (gitCount && folderCount) return t("workbench.gitAndFolders", { git: gitCount, folder: folderCount });
  if (gitCount) return `${gitCount} Git`;
  return t("workbench.foldersOnly", { n: folderCount });
});
// keep-alive 缓存的工作台不卸载；停用期间不处理全局快捷键，runStates 相关 watcher 也冻结在停用前的值。
const workbenchActive = ref(true);
onActivated(() => {
  workbenchActive.value = true;
  syncActiveTerminalToVisible();
});
onDeactivated(() => {
  workbenchActive.value = false;
});
/** 停用时返回停用前的值且不追踪其它依赖；重新激活后再算一次，变化了才触发 watcher。 */
function whileWorkbenchActive<T>(getter: () => T): () => T {
  let last: T;
  return () => {
    if (workbenchActive.value) last = getter();
    return last;
  };
}
// 需求名与项目数写到顶部标题栏。工作台被 keep-alive 缓存时不会卸载，
// 离开需求菜单只是 deactivated，必须在停用时清掉，避免标题残留到其他页面。
const titlebarActive = ref(!props.preview);
watchEffect(() => {
  if (props.preview || !titlebarActive.value) return;
  const title = workspaceTitle.value;
  const summary = workspaceSummary.value;
  const current = titlebarDetail.value;
  if (current?.title === title && current.summary === summary) return;
  titlebarDetail.value = { title, summary };
});
function releaseTitlebar() {
  if (props.preview) return;
  titlebarActive.value = false;
  titlebarDetail.value = null;
}
onActivated(() => {
  if (!props.preview) titlebarActive.value = true;
});
onDeactivated(releaseTitlebar);
onBeforeUnmount(releaseTitlebar);

function updateSidebarTabOverflow() {
  const el = sidebarTabsEl.value;
  if (!el) {
    sidebarTabsOverflow.value = false;
    return;
  }
  // 与整条 Tab 栏（含箭头位置）比较：箭头出现后列表会变窄，若只比列表自身宽度，箭头永远不会消失
  const available = el.parentElement?.clientWidth ?? el.clientWidth;
  sidebarTabsOverflow.value = el.scrollWidth > available + 1;
}

function scrollActiveSidebarTabIntoView() {
  const el = sidebarTabsEl.value;
  const active = el?.querySelector<HTMLElement>(".ui-button.active");
  if (!el || !active) return;
  const left = active.offsetLeft;
  const right = left + active.offsetWidth;
  if (left < el.scrollLeft) el.scrollLeft = left;
  else if (right > el.scrollLeft + el.clientWidth) {
    el.scrollLeft = right - el.clientWidth;
  }
}

function shiftSidebarTab(delta: -1 | 1) {
  const index = LEFT_TABS.indexOf(leftTab.value);
  const next = LEFT_TABS[index + delta];
  if (!next) return;
  leftTab.value = next;
}

function bindSidebarTabs() {
  const el = sidebarTabsEl.value;
  if (!el) return;
  sidebarTabsObserver?.disconnect();
  sidebarTabsObserver = new ResizeObserver(() => updateSidebarTabOverflow());
  sidebarTabsObserver.observe(el);
  const sidebar = el.closest(".workspace-sidebar");
  if (sidebar) sidebarTabsObserver.observe(sidebar);
  el.addEventListener("wheel", onSidebarTabsWheel, { passive: false });
  updateSidebarTabOverflow();
}

function entryGitChange(workspaceId: string, path: string) {
  if (workspaceById(workspaceId)?.kind !== "git") return null;
  return gitRepositoryByWorkspace.value.get(workspaceId)?.changes.find((change) => change.path === path) ?? null;
}

function entryGitChanges(workspaceId: string, path: string, isDirectory: boolean) {
  if (workspaceById(workspaceId)?.kind !== "git") return [];
  const changes = gitRepositoryByWorkspace.value.get(workspaceId)?.changes ?? [];
  if (!isDirectory) return changes.filter((change) => change.path === path);
  const prefix = path ? `${path}/` : "";
  return changes.filter((change) => !prefix || change.path === path || change.path.startsWith(prefix));
}

const TREE_MENU_GATE: MenuGate = {
  "new-file": "fileWrite",
  "new-folder": "fileWrite",
  paste: "fileWrite",
  cut: "fileWrite",
  rename: "fileWrite",
  delete: "fileDelete",
  "git-stage": "gitWrite",
  "git-unstage": "gitWrite",
  "git-ignore": "fileWrite",
  "git-discard": "fileDelete",
  "open-terminal": "terminal",
  "add-project": null,
  detach: null,
  reveal: null,
  "open-external": null,
};
const treeMenuItems = computed<ContextMenuItem[]>(() => {
  const menu = treeMenu.value;
  if (!menu) return [];
  const workspace = workspaceById(menu.workspaceId);
  const targets = explorer.actionItems();
  const multi = targets.length > 1;
  const hasClipboard = Boolean(explorer.clipboard.value?.items.length) || !props.preview;
  const compareSource = explorer.compareSource.value;
  const pasteItem = { id: "paste", label: t("workbench.paste"), key: explorerKeys.paste, disabled: !hasClipboard };
  if (!menu.entry) {
    const items: ContextMenuItem[] = [
      { id: "new-file", label: t("workbench.newFile"), key: explorerKeys.newFile },
      { id: "new-folder", label: t("workbench.newFolder"), key: explorerKeys.newFolder },
      { id: "add-project", label: t("workspace.addTitle") },
      { type: "sep" },
      { id: "reveal", label: t("workbench.reveal"), key: explorerKeys.reveal },
      { id: "open-terminal", label: t("workbench.openTerminal") },
      { type: "sep" },
      { id: "find-in-folder", label: t("workbench.findInWorkspace"), key: explorerKeys.findInFolder },
      { type: "sep" },
      pasteItem,
      { type: "sep" },
      { id: "copy-path", label: t("workbench.copyPath"), key: explorerKeys.copyPath },
      { id: "copy-rel", label: t("workbench.copyRel"), key: explorerKeys.copyRelative },
      { id: "copy-name", label: t("workbench.copyName") },
      { type: "sep" },
      { id: "refresh", label: t("workbench.refreshExplorer") },
      { id: "collapse", label: t("workbench.collapseProject") },
      { type: "sep" },
      { id: "detach", label: t("workbench.detachProject") },
    ];
    if (workspace?.kind === "git") {
      items.push({
        id: "copy-branch",
        label: t("workbench.copyBranch"),
        disabled: !workspaceBranchName(
          workspace,
          gitRepositoryByWorkspace.value.get(workspace.id)?.branch,
        ),
      });
    }
    return gateMenuItems(items, TREE_MENU_GATE, remote);
  }
  const entry = menu.entry;
  const files = targets.filter((item) => !item.isDirectory);
  const gitChanges = targets.flatMap((item) => entryGitChanges(item.workspaceId, item.path, item.isDirectory));
  const isGit = workspace?.kind === "git";
  const items: ContextMenuItem[] = [];
  if (entry.isDirectory) {
    if (!multi) {
      items.push(
        { id: "new-file", label: t("workbench.newFile"), key: explorerKeys.newFile },
        { id: "new-folder", label: t("workbench.newFolder"), key: explorerKeys.newFolder },
        { type: "sep" },
      );
    }
  } else {
    items.push(
      { id: "open", label: multi ? t("workbench.openFiles", { n: files.length }) : t("common.open") },
      { id: "open-pinned", label: t("workbench.openPinned"), key: explorerKeys.openSide, disabled: multi },
      { id: "open-external", label: t("workbench.openExternal"), disabled: multi || props.preview },
      { type: "sep" },
    );
  }
  items.push(
    { id: "attach", label: multi ? t("workbench.attachChatN", { n: targets.length }) : t("workbench.attachChat") },
    { id: "add-project", label: t("workspace.addTitle") },
    { type: "sep" },
    { id: "reveal", label: t("workbench.reveal"), key: explorerKeys.reveal },
    { id: "open-terminal", label: t("workbench.openTerminal") },
    { type: "sep" },
  );
  if (!entry.isDirectory) {
    if (multi && files.length === 2) items.push({ id: "compare-selected", label: t("workbench.compareSelected") });
    else if (!multi) {
      items.push({ id: "select-compare", label: t("workbench.selectCompare") });
      if (compareSource && compareSource.key !== explorerItemKey(menu.workspaceId, entry.path)) {
        items.push({ id: "compare-with", label: t("workbench.compareWith", { name: compareSource.name }) });
      }
    }
    items.push({ id: "open-timeline", label: t("workbench.openTimeline"), disabled: multi }, { type: "sep" });
  } else if (!multi) {
    items.push({ id: "find-in-folder", label: t("workbench.findInFolder"), key: explorerKeys.findInFolder }, { type: "sep" });
  }
  items.push(
    { id: "cut", label: t("workbench.cut"), key: explorerKeys.cut },
    { id: "copy", label: t("common.copy"), key: explorerKeys.copy },
    { ...pasteItem, disabled: multi || !hasClipboard },
    { type: "sep" },
    { id: "copy-path", label: t("workbench.copyPath"), key: explorerKeys.copyPath },
    { id: "copy-rel", label: t("workbench.copyRel"), key: explorerKeys.copyRelative },
    { id: "copy-name", label: t("workbench.copyName") },
  );
  if (isGit && !multi && !props.preview) items.push({ id: "copy-remote", label: t("workbench.copyRemote") });
  if (isGit) {
    const staged = gitChanges.filter((change) => change.indexStatus !== " " && change.indexStatus !== "?");
    const unstaged = gitChanges.filter((change) => change.worktreeStatus !== " ");
    items.push(
      { type: "sep" },
      { id: "git-open-changes", label: t("workbench.gitOpenChanges"), disabled: multi || entry.isDirectory || !gitChanges.length },
      { id: "git-stage", label: t("workbench.gitStage"), disabled: !unstaged.length },
      { id: "git-unstage", label: t("workbench.gitUnstage"), disabled: !staged.length },
      { id: "git-discard", label: t("workbench.gitDiscard"), disabled: !unstaged.length },
      { id: "git-ignore", label: t("workbench.gitIgnore") },
    );
  }
  items.push(
    { type: "sep" },
    { id: "rename", label: t("workbench.rename"), key: explorerKeys.rename, disabled: multi },
    { id: "delete", label: multi ? t("workbench.deleteMany", { count: targets.length }) : t("common.delete"), key: explorerKeys.delete },
  );
  return gateMenuItems(items, TREE_MENU_GATE, remote);
});

function workspaceById(id: string): Workspace | undefined {
  return workspaces.value.find((item) => item.id === id);
}
const rightPanelWidth = ref(
  Number(localStorage.getItem("multara.workspace.rightWidth")) || 320,
);
const workbenchEl = ref<HTMLElement | null>(null);
const editorAreaEl = ref<HTMLElement | null>(null);
const workbenchLive = ref(true);
const workbenchBrowserRequest = ref("");
const browserRequestTarget = ref("");
const addTabMenu = ref<{ x: number; y: number } | null>(null);
const fileTreeEl = ref<HTMLElement | null>(null);
let stickyTreeObserver: ResizeObserver | null = null;

function syncTreeStickyHead() {
  const root = fileTreeEl.value;
  const head = root?.querySelector(".tree-workspace-head");
  if (!root || !(head instanceof HTMLElement) || head.offsetHeight <= 0) return;
  root.style.setProperty("--tree-sticky-head", `${head.offsetHeight}px`);
}

function bindTreeStickyHead() {
  syncTreeStickyHead();
  stickyTreeObserver?.disconnect();
  const head = fileTreeEl.value?.querySelector(".tree-workspace-head");
  if (!(head instanceof HTMLElement)) return;
  stickyTreeObserver = new ResizeObserver(() => syncTreeStickyHead());
  stickyTreeObserver.observe(head);
}

watch(
  () => workspaces.value.map((item) => item.id).join("\0"),
  () => nextTick(bindTreeStickyHead),
);
const editorWithDiff = ref<{
  getValue: () => string | undefined;
  getEditor: () => Monaco.editor.IStandaloneCodeEditor | null;
  layout: (force?: boolean) => void;
  reveal: (start: number, end?: number, column?: number, endColumn?: number) => void;
  ready: () => boolean;
  acceptAll: () => Promise<void>;
  undoAll: () => Promise<void>;
  revealDiffGroup: (index: number) => void;
} | null>(null);
const editorPendingChunks = ref(0);
const editorDiffGroupCount = ref(0);
const editorDiffGroupIndex = ref(0);
const codeEditor = shallowRef<Monaco.editor.IStandaloneCodeEditor | null>(null);
const pendingReveal = ref<{ start: number; end?: number; column?: number; endColumn?: number } | null>(null);
const filePick = ref<{
  start?: number;
  end?: number;
  choices: Array<LocatedFile & { label: string }>;
} | null>(null);
const filePickDialog = ref<HTMLElement | null>(null);
const viewport = useViewport();
const workbenchView = useWorkbenchView({
  size: viewport.size,
  projectId: computed(() => (props.preview ? PREVIEW_PROJECT_ID : projectId.value)),
  canTerminal: computed(() => remote.can("terminal")),
});
const { isSingle, isDrawer, activeView, drawerOpen } = workbenchView;
/** 单视图或触屏下不渲染拖宽手柄，栏宽由布局决定 */
const showResizeHandles = computed(() => !isSingle.value && !viewport.touch.value);
const workbenchStyle = computed(() => ({
  gridTemplateColumns: workbenchColumns(
    workbenchView.layout.value,
    showResizeHandles.value,
    leftPanelWidth.value,
    rightPanelWidth.value,
  ),
}));
const workbenchClass = computed(() => ({
  "is-single": isSingle.value,
  "is-drawer": isDrawer.value,
  "is-drawer-open": isDrawer.value && drawerOpen.value,
}));
const sidebarActive = computed(() => isSingle.value && Boolean(sidebarTabForView(activeView.value)));
const editorAreaActive = computed(
  () => isSingle.value && (
    activeView.value === WORKBENCH_VIEW.editor
    || activeView.value === WORKBENCH_VIEW.terminal
    || activeView.value === WORKBENCH_VIEW.device
  ),
);
const chatActive = computed(() => isSingle.value && activeView.value === WORKBENCH_VIEW.chat);
const sidebarEl = ref<HTMLElement | null>(null);

watch(
  [activeView, isSingle],
  ([view, single]) => {
    const tab = sidebarTabForView(view);
    if (single && tab && viewForSidebarTab(leftTab.value) !== view) leftTab.value = tab;
    if (single && view === WORKBENCH_VIEW.terminal) terminalOpen.value = true;
  },
  { immediate: true },
);
watch(leftTab, (tab) => {
  if (sidebarActive.value) workbenchView.setView(viewForSidebarTab(tab));
});
watch(sidebarActive, (active, was) => {
  if (!active || was !== false || leftTab.value !== "git") return;
  void sourceControlPanel.value?.refresh();
});
// 区域从 display:none 显示出来后尺寸才可量，Monaco 与 xterm 要重新排版
watch([activeView, workbenchView.layout], () =>
  void nextTick(() => {
    layoutEditor();
    terminalPanel.value?.fit();
  }),
);
watch(activeEditorKey, (key) => {
  if (key) workbenchView.onEditorActivated();
});

let releaseFilesDrawer: (() => void) | null = null;
watch(drawerOpen, (open) => {
  releaseFilesDrawer?.();
  releaseFilesDrawer = null;
  if (!open) return;
  // 只有点在工作台内、抽屉与开关之外才收起；Teleport 出去的菜单、对话框不算
  releaseFilesDrawer = bindDismissableLayer({
    contains: (target) =>
      !workbenchEl.value?.contains(target)
      || Boolean(sidebarEl.value?.contains(target))
      || (target instanceof Element && Boolean(target.closest(".workbench-files-toggle"))),
    onDismiss: () => (drawerOpen.value = false),
    loseFocus: false,
    closeOnBack: true,
  });
});
onBeforeUnmount(() => {
  releaseFilesDrawer?.();
  workbenchView.dispose();
});
const dirty = computed(() =>
  Boolean(
    activeFile.value && activeFile.value.content !== originalContent.value,
  ),
);
const stickyScroll = computed(() => store.data?.settings.stickyScroll !== "false");
const wordWrap = computed(() => store.data?.settings.wordWrap === "true");
const autoSaveOnFocusLoss = computed(() => store.data?.settings.autoSaveOnFocusLoss === "true");
const activeEditorOptions = computed(() => {
  const file = activeFile.value;
  if (!file) return { insertSpaces: true, tabSize: 4, eol: "LF" as EditorEol };
  const key = editorLanguageKey(file.workspaceId, file.path);
  const fromConfig = editorOptionsFromConfig(
    matchEditorConfig(file.path, editorConfigByWorkspace.value[file.workspaceId] ?? []),
  );
  const detected = detectIndent(file.content.split(/\r?\n/, INDENT_SAMPLE_LINES).join("\n"));
  return {
    insertSpaces: indentOverrides.value[key]?.insertSpaces ?? fromConfig.insertSpaces ?? detected.insertSpaces,
    tabSize: indentOverrides.value[key]?.tabSize ?? fromConfig.tabSize ?? detected.tabSize,
    eol: eolOverrides.value[key] ?? fromConfig.eol ?? detectEol(file.content),
  };
});
// 大纲对全文逐行跑正则；打字时防抖，切换文件时立即算。
const activeOutline = shallowRef<OutlineItem[]>([]);
let outlineTimer = 0;
function updateActiveOutline() {
  window.clearTimeout(outlineTimer);
  const file = activeFile.value;
  activeOutline.value = file ? outlineFromContent(file.language, file.content) : [];
  syncEditorDocument();
}
watch(
  () => activeFile.value?.content,
  () => {
    window.clearTimeout(outlineTimer);
    outlineTimer = window.setTimeout(updateActiveOutline, OUTLINE_DEBOUNCE_MS);
  },
);
watch(
  () => [activeFile.value?.workspaceId, activeFile.value?.path, activeFile.value?.language] as const,
  updateActiveOutline,
);
onBeforeUnmount(() => window.clearTimeout(outlineTimer));
const activeBreadcrumbs = computed(() =>
  activeFile.value ? fileBreadcrumbs(activeFile.value.path) : [],
);
const activeSymbol = computed(() =>
  enclosingOutline(activeOutline.value, editorStatus.line),
);

async function loadWorkspaceEditorSettings(workspaceId: string) {
  if (props.preview) return;
  const sections: EditorConfigSection[] = [];
  for (const path of [".editorconfig", "src/.editorconfig"]) {
    try {
      const file = await backend.readWorkspaceFile(workspaceId, path);
      sections.push(...parseEditorConfig(file.content));
    } catch {
      // optional
    }
  }
  editorConfigByWorkspace.value = {
    ...editorConfigByWorkspace.value,
    [workspaceId]: sections,
  };
  // Vite 模板的 tsconfig.json 只放 references，paths 等写在 tsconfig.app.json，所以合并而不是取第一个。
  let compilerOptions: WorkspaceCompilerOptions = {};
  for (const name of ["tsconfig.json", "tsconfig.app.json", "tsconfig.web.json"]) {
    try {
      const file = await backend.readWorkspaceFile(workspaceId, name);
      compilerOptions = { ...compilerOptions, ...compilerOptionsFromTsconfig(parseTsconfigJson(file.content)) };
    } catch {
      // optional
    }
  }
  codeIndex.setCompilerOptions(workspaceId, compilerOptions);
}

function syncEditorDocument() {
  if (!ownsEditorStatus() || !activeFile.value) {
    if (ownsEditorStatus()) editorStatus.syncDocument(null);
    return;
  }
  const editor = codeEditor.value;
  const position = editor?.getPosition();
  const options = activeEditorOptions.value;
  editorStatus.syncDocument({
    line: position?.lineNumber ?? 1,
    column: position?.column ?? 1,
    eol: options.eol,
    insertSpaces: options.insertSpaces,
    tabSize: options.tabSize,
    outline: activeOutline.value,
  });
}

function diffFileKey(workspaceId: string, filePath: string) {
  return `${workspaceId}\n${filePath}`;
}

const pendingFileContents = ref(new Map<string, string>());
// listPendingDiffFiles 会对每个候选文件算一次 diff；打字时只防抖更新内容快照，换标签、换文件时立即更新。
const pendingDiffContents = shallowRef(new Map<string, string>());
let pendingDiffTimer = 0;
function rebuildPendingDiffContents() {
  window.clearTimeout(pendingDiffTimer);
  const contents = new Map(pendingFileContents.value);
  for (const tab of editorTabs.value) {
    contents.set(diffFileKey(tab.workspaceId, tab.path), tab.file.content);
  }
  if (activeFile.value) {
    contents.set(
      diffFileKey(activeFile.value.workspaceId, activeFile.value.path),
      activeFile.value.content,
    );
  }
  pendingDiffContents.value = contents;
}
watch(
  () => [pendingFileContents.value, editorTabs.value.map((tab) => tab.file), activeFile.value] as const,
  rebuildPendingDiffContents,
  { immediate: true },
);
watch(
  () => activeFile.value?.content,
  () => {
    window.clearTimeout(pendingDiffTimer);
    pendingDiffTimer = window.setTimeout(rebuildPendingDiffContents, PENDING_DIFF_DEBOUNCE_MS);
  },
);
onBeforeUnmount(() => window.clearTimeout(pendingDiffTimer));
const pendingDiffFiles = computed(() => {
  void diffStore.diskEpoch;
  void diffStore.chunkStates;
  void diffStore.baselines;
  void diffStore.snapshots;
  void diffStore.turnOrder;
  return diffStore.listPendingDiffFiles(
    workspaces.value.map((workspace) => workspace.id),
    pendingDiffContents.value,
  );
});
const pendingDiffIndex = computed(() => {
  const file = activeFile.value;
  if (!file) return -1;
  return pendingDiffFiles.value.findIndex(
    (item) => item.workspaceId === file.workspaceId && item.filePath === file.path,
  );
});
const pendingDiffLabel = computed(() => {
  const total = pendingDiffFiles.value.length;
  const index = pendingDiffIndex.value;
  return `${index >= 0 ? index + 1 : 1}/${total}`;
});
const gitRepositoryByWorkspace = computed(
  () =>
    new Map(
      gitRepositories.value.map((repository) => [
        repository.workspaceId,
        repository,
      ]),
    ),
);

const treeGitIndexByWorkspace = computed(
  () =>
    new Map(
      gitRepositories.value.map((repository) => [
        repository.workspaceId,
        buildTreeGitIndex(repository.changes ?? []),
      ]),
    ),
);

function treeKey(workspaceId: string, path: string) {
  return `${workspaceId}:${path}`;
}

let stopResizing: (() => void) | null = null;

const MIN_LEFT_PANEL = 160;
const MIN_RIGHT_PANEL = 240;
const MIN_EDITOR_PANEL = 160;

function panelBounds() {
  const total = workbenchEl.value?.clientWidth ?? window.innerWidth;
  const reserved = 8;
  const leftover = total - reserved - MIN_EDITOR_PANEL;
  const maxSide = Math.round(total * 0.72);
  return {
    maxLeft: Math.max(
      MIN_LEFT_PANEL,
      Math.min(maxSide, leftover - rightPanelWidth.value),
    ),
    maxRight: Math.max(
      MIN_RIGHT_PANEL,
      Math.min(maxSide, leftover - leftPanelWidth.value),
    ),
  };
}

function resizePanel(side: "left" | "right", delta: number) {
  const { maxLeft, maxRight } = panelBounds();
  if (side === "left") {
    leftPanelWidth.value = Math.min(
      maxLeft,
      Math.max(MIN_LEFT_PANEL, leftPanelWidth.value + delta),
    );
  } else {
    rightPanelWidth.value = Math.min(
      maxRight,
      Math.max(MIN_RIGHT_PANEL, rightPanelWidth.value + delta),
    );
  }
}

function setEditorsLiveLayout(_enabled: boolean) {
  editorWithDiff.value?.layout(true);
}

function beginResize(side: "left" | "right", event: PointerEvent) {
  event.preventDefault();
  stopResizing?.();
  const handle = event.currentTarget as HTMLElement;
  handle.setPointerCapture(event.pointerId);
  const startX = event.clientX;
  const startWidth =
    side === "left" ? leftPanelWidth.value : rightPanelWidth.value;
  const { maxLeft, maxRight } = panelBounds();
  const min = side === "left" ? MIN_LEFT_PANEL : MIN_RIGHT_PANEL;
  const max = side === "left" ? maxLeft : maxRight;
  document.body.classList.add("is-resizing-panels");
  setEditorsLiveLayout(false);

  let frame = 0;
  let pending: number | null = null;
  const commit = (width: number) => {
    if (side === "left") leftPanelWidth.value = width;
    else rightPanelWidth.value = width;
  };
  const move = (moveEvent: PointerEvent) => {
    const next =
      side === "left"
        ? startWidth + (moveEvent.clientX - startX)
        : startWidth - (moveEvent.clientX - startX);
    pending = Math.min(max, Math.max(min, next));
    if (frame) return;
    frame = requestAnimationFrame(() => {
      frame = 0;
      if (pending != null) commit(pending);
    });
  };
  const finish = () => {
    handle.removeEventListener("pointermove", move);
    handle.removeEventListener("pointerup", finish);
    handle.removeEventListener("pointercancel", finish);
    if (frame) cancelAnimationFrame(frame);
    if (pending != null) commit(pending);
    if (handle.hasPointerCapture(event.pointerId))
      handle.releasePointerCapture(event.pointerId);
    document.body.classList.remove("is-resizing-panels");
    localStorage.setItem(
      "multara.workspace.leftWidth",
      String(leftPanelWidth.value),
    );
    localStorage.setItem(
      "multara.workspace.rightWidth",
      String(rightPanelWidth.value),
    );
    setEditorsLiveLayout(true);
    stopResizing = null;
  };
  stopResizing = finish;
  handle.addEventListener("pointermove", move);
  handle.addEventListener("pointerup", finish);
  handle.addEventListener("pointercancel", finish);
}

function resizeWithKeyboard(side: "left" | "right", event: KeyboardEvent) {
  if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
  event.preventDefault();
  const direction = event.key === "ArrowRight" ? 1 : -1;
  resizePanel(side, side === "left" ? direction * 12 : direction * -12);
  layoutEditor();
}

/** 文件嵌套父项的展开状态；记录的是与 `explorer.fileNesting.expand` 默认值相反的项。 */
const toggledNests = ref(new Set<string>());

function isNestExpanded(workspaceId: string, path: string) {
  const toggled = toggledNests.value.has(treeKey(workspaceId, path));
  return explorer.settings.value.fileNestingExpand ? !toggled : toggled;
}

function toggleNest(workspaceId: string, path: string) {
  const next = new Set(toggledNests.value);
  const key = treeKey(workspaceId, path);
  if (next.has(key)) next.delete(key);
  else next.add(key);
  toggledNests.value = next;
}

/** 已在编辑器打开的文件及其上级：即使被 files.exclude 隐藏也要显示。 */
const openEditorTreeKeys = computed(() => {
  const keys = new Set<string>();
  for (const tab of editorTabs.value) {
    if (isVirtualTab(tab)) continue;
    let path = tab.path;
    while (path) {
      keys.add(treeKey(tab.workspaceId, path));
      path = parentPathOf(path);
    }
  }
  return keys;
});

function treeEntryHidden(workspaceId: string, entry: FileEntry, siblings: ReadonlySet<string>) {
  const settings = explorer.settings.value;
  if (isExcluded(entry.path, entry.name, settings.filesExclude, (name) => siblings.has(name))) return true;
  return settings.excludeGitIgnore && explorer.isIgnored(workspaceId, entry.path);
}

/** 新建/重命名中的文件夹不参与紧凑链，否则输入框没有位置。 */
function breakCompactAt(workspaceId: string, path: string) {
  const edit = treeEdit.value;
  if (!edit || edit.workspaceId !== workspaceId) return false;
  if (edit.mode === "rename") return edit.path === path || Boolean(edit.path?.startsWith(`${path}/`));
  return edit.parentPath === path || edit.parentPath.startsWith(`${path}/`);
}

const explorerRowsByWorkspace = computed(() => {
  const settings = explorer.settings.value;
  const sort = {
    sortOrder: settings.sortOrder,
    lexicographic: settings.sortOrderLexicographicOptions,
    reverse: settings.sortOrderReverse,
  };
  const query = explorer.findOpen.value ? explorer.findQuery.value.trim() : "";
  const result: Record<string, ExplorerRowNode[]> = {};
  for (const workspace of workspaces.value) {
    const nodes = buildExplorerRows({
      workspaceId: workspace.id,
      workspaceName: workspace.name,
      roots: workspaceRoots.value[workspace.id],
      childrenOf: (path) => directoryChildren.value[treeKey(workspace.id, path)],
      isExpanded: (path) => expandedDirectories.value.has(treeKey(workspace.id, path)),
      isNestExpanded: (path) => isNestExpanded(workspace.id, path),
      sort,
      compactFolders: settings.compactFolders,
      nestingPatterns: settings.fileNestingEnabled ? settings.fileNestingPatterns : null,
      isHidden: (entry, siblings) => treeEntryHidden(workspace.id, entry, siblings),
      forceVisible: (path) => openEditorTreeKeys.value.has(treeKey(workspace.id, path)),
      breakCompactAt: (path) => breakCompactAt(workspace.id, path),
      missingFiles: [],
      creating: treeEdit.value && !treeEdit.value.path && treeEdit.value.workspaceId === workspace.id
        ? { parentPath: treeEdit.value.parentPath, isDirectory: treeEdit.value.mode === "folder" }
        : null,
    });
    result[workspace.id] = query ? applyFind(nodes, query, explorer.findMode.value) : nodes;
  }
  return result;
});

function explorerNodes(workspaceId: string) {
  return explorerRowsByWorkspace.value[workspaceId] ?? [];
}

const visibleExplorerItems = computed<ExplorerItem[]>(() => {
  const items: ExplorerItem[] = [];
  const walk = (nodes: ExplorerRowNode[]) => {
    for (const node of nodes) {
      items.push({
        key: treeKey(node.entry.workspaceId, node.entry.path),
        workspaceId: node.entry.workspaceId,
        path: node.entry.path,
        name: node.entry.compact ? node.entry.compact.names.join("/") : node.entry.name,
        isDirectory: node.entry.isDirectory,
        readonly: node.entry.readonly,
      });
      if (node.expanded) walk(node.children);
    }
  };
  for (const workspace of workspaces.value) {
    items.push(treeItem(workspace.id, "", true));
    if (expandedWorkspaces.value.has(workspace.id)) walk(explorerNodes(workspace.id));
  }
  return items;
});

function listTreeLevel(workspaceId: string, path?: string): Promise<FileEntry[]> {
  if (props.preview) return backend.listWorkspaceDirectory(workspaceId, path);
  return explorerBackend.listDirectory(workspaceId, path).then((entries) => {
    explorer.noteEntries(workspaceId, entries);
    return entries;
  });
}

function loadedTreePaths(workspaceId: string) {
  const paths = (workspaceRoots.value[workspaceId] ?? []).map((entry) => entry.path);
  const prefix = `${workspaceId}:`;
  for (const [key, entries] of Object.entries(directoryChildren.value)) {
    if (key.startsWith(prefix)) paths.push(...entries.map((entry) => entry.path));
  }
  return paths;
}

function renameEditorsUnder(workspaceId: string, from: string, to: string) {
  for (const tab of [...editorTabs.value]) {
    if (tab.workspaceId !== workspaceId || tab.gitDiff) continue;
    if (tab.path === from) renameEditorTab(workspaceId, from, to);
    else if (tab.path.startsWith(`${from}/`)) renameEditorTab(workspaceId, tab.path, `${to}${tab.path.slice(from.length)}`);
  }
}

function editorsUnder(workspaceId: string, path: string) {
  return editorTabs.value.filter(
    (tab) => tab.workspaceId === workspaceId && (tab.path === path || tab.path.startsWith(`${path}/`)),
  );
}

function closeEditorsUnder(workspaceId: string, path: string) {
  for (const tab of editorsUnder(workspaceId, path)) {
    discardEditorChanges(tab);
    removeEditorTab(tab);
  }
}

async function expandTreeFolder(workspaceId: string, path: string) {
  expandedWorkspaces.value = new Set([...expandedWorkspaces.value, workspaceId]);
  if (!path) return;
  await loadTreeAncestors(workspaceId, `${path}/_`);
  expandTreeAncestors(workspaceId, `${path}/_`);
  const key = treeKey(workspaceId, path);
  if (!directoryChildren.value[key] && !props.preview) await reloadTreeLevel(workspaceId, path);
  expandedDirectories.value = new Set([...expandedDirectories.value, key]);
}

const explorer = useExplorer({
  preview: () => props.preview,
  workspaces: () => workspaces.value,
  visibleItems: () => visibleExplorerItems.value,
  levelEntries: (workspaceId, dirPath) =>
    dirPath ? directoryChildren.value[treeKey(workspaceId, dirPath)] : workspaceRoots.value[workspaceId],
  reloadLevel: (workspaceId, dirPath) => reloadTreeLevel(workspaceId, dirPath),
  reloadWorkspace: () => loadWorkspaceRoots({ silent: true, preserve: true }),
  loadedPaths: loadedTreePaths,
  isGitWorkspace: (workspaceId) => workspaceById(workspaceId)?.kind === "git",
  afterMutation: () => refreshGitViews(),
  gitChanged: () => gitChangeRefreshScheduler.request(),
  renameEditors: (workspaceId, from, to) => {
    renameEditorsUnder(workspaceId, from, to);
    renameLocalHistoryPath(workspaceId, from, to);
  },
  closeEditors: closeEditorsUnder,
  dirtyEditors: (workspaceId, path) => editorsUnder(workspaceId, path).filter((tab) => isEditorTabDirty(tab)).length,
  openFile: (workspaceId, path) => openEditorFile(workspaceId, path, { pin: true }),
  revealEntry: async (workspaceId, path, isDirectory) => {
    await loadTreeAncestors(workspaceId, path);
    expandTreeAncestors(workspaceId, path);
    selectTreeEntry(workspaceId, path, isDirectory);
    await nextTick();
    scrollTreeRowIntoView(path);
  },
  expandFolder: expandTreeFolder,
  absolutePath: (workspaceId, path) => {
    const workspace = workspaceById(workspaceId);
    return workspace ? joinWorkPath(workspace.workPath || workspace.sourcePath, path) : path;
  },
  previewDelete: (item) => {
    applyLocalDelete(item.workspaceId, parentPathOf(item.path), item.path);
    closeEditorsUnder(item.workspaceId, item.path);
  },
    reportError: (message) => {
    error.value = message;
  },
});

const explorerFindOpen = explorer.findOpen;
const explorerFindQuery = explorer.findQuery;
const explorerFindMode = explorer.findMode;
const explorerDialog = explorer.dialog;
const explorerCutKeys = explorer.cutKeys;
const explorerDragOver = explorer.dragOver;
let explorerChordK = false;
let explorerChordTimer = 0;
const outlineFollowCursor = ref(localStorage.getItem("multara.explorer.outlineFollow") !== "0");
const outlinePane = ref<{ collapseAll: () => void } | null>(null);
const openEditorsMenu = ref<{ x: number; y: number; tab: EditorTab } | null>(null);

const EXPLORER_SCROLL_STEP = 10;

function compactPaths(workspaceId: string, path: string): string[] | null {
  const walk = (nodes: ExplorerRowNode[]): string[] | null => {
    for (const node of nodes) {
      const paths = node.entry.compact?.paths;
      if (paths && (paths.includes(path) || node.entry.path === path)) return paths;
      const found = walk(node.children);
      if (found) return found;
    }
    return null;
  };
  const paths = walk(explorerNodes(workspaceId));
  return paths && paths.length > 1 ? paths : null;
}

function stepCompact(item: ExplorerItem, delta: -1 | 1 | "first" | "last"): ExplorerItem | null {
  const paths = compactPaths(item.workspaceId, item.path);
  if (!paths) return null;
  const found = paths.indexOf(item.path);
  const index = found >= 0 ? found : paths.length - 1;
  const nextIndex = delta === "first" ? 0 : delta === "last" ? paths.length - 1 : index + delta;
  if (nextIndex === index || nextIndex < 0 || nextIndex >= paths.length) return null;
  return treeItem(item.workspaceId, paths[nextIndex], true);
}

function compactRowActive(workspaceId: string, entry: ExplorerRow) {
  const paths = entry.compact?.paths;
  if (!paths) return false;
  return paths.some((path) => path !== entry.path && (
    explorer.isSelected(treeKey(workspaceId, path)) || explorer.isFocused(treeKey(workspaceId, path))
  ));
}

async function compareWithSaved(item: ExplorerItem) {
  if (!item.path || item.isDirectory) return;
  try {
    const saved = await readCompareSide(item);
    const tab = findEditorTab(item.workspaceId, item.path);
    const buffer = tab && !isVirtualTab(tab) ? tab.file.content : saved.content;
    const id = `saved:${item.key}`;
    const label = `${item.name} ↔ ${item.name}`;
    const file: FileContent = {
      workspaceId: item.workspaceId,
      path: item.path,
      content: buffer,
      language: saved.language,
      size: buffer.length,
      readOnly: true,
    };
    const gitDiff = {
      id,
      original: saved.content,
      modified: buffer,
      binary: false,
      label,
      short: t("workbench.compareShort"),
      icon: "diff",
    };
    const existing = editorTabs.value.find((editor) => editor.gitDiff?.id === id);
    if (existing) {
      existing.gitDiff = gitDiff;
      existing.file = file;
      existing.original = buffer;
      activateEditorTab(existing);
      return;
    }
    editorTabs.value = [...editorTabs.value, {
      workspaceId: item.workspaceId,
      path: item.path,
      pinned: true,
      file,
      original: buffer,
      detectedLanguage: saved.language,
      gitDiff,
    }];
    activateEditorTab(editorTabs.value.at(-1)!);
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  }
}

function explorerRowOf(workspaceId: string, path: string): ExplorerRow | null {
  const walk = (nodes: ExplorerRowNode[]): ExplorerRow | null => {
    for (const node of nodes) {
      if (node.entry.path === path) return node.entry;
      const found = walk(node.children);
      if (found) return found;
    }
    return null;
  };
  return walk(explorerNodes(workspaceId));
}

function parseTreeKey(key: string): { workspaceId: string; path: string } | null {
  const split = key.indexOf(":");
  if (split <= 0) return null;
  return { workspaceId: key.slice(0, split), path: key.slice(split + 1) };
}

function treeItemFromPoint(x: number, y: number): ExplorerItem | null {
  const el = document.elementFromPoint(x, y)?.closest("[data-tree-key]");
  const key = el?.getAttribute("data-tree-key");
  if (!key) return null;
  const parsed = parseTreeKey(key);
  if (!parsed) return null;
  const row = parsed.path ? explorerRowOf(parsed.workspaceId, parsed.path) : null;
  return treeItem(parsed.workspaceId, parsed.path, row ? row.isDirectory : true);
}

async function focusExplorerItem(item: ExplorerItem) {
  rememberWorkspace(item.workspaceId);
  await nextTick();
  const row = fileTreeEl.value?.querySelector(`[data-tree-key="${CSS.escape(item.key)}"]`);
  if (row instanceof HTMLElement) {
    row.focus({ preventScroll: true });
    row.scrollIntoView({ block: "nearest" });
  }
}

function scrollTreeRowIntoView(path: string) {
  const row = fileTreeEl.value?.querySelector(`[data-tree-path="${CSS.escape(path)}"]`);
  if (row instanceof HTMLElement) row.scrollIntoView({ block: "nearest" });
}

let treeLoadGeneration = 0;

function hasExplorerTree() {
  return workspaces.value.some((workspace) => workspace.id in workspaceRoots.value);
}

function applyPreviewTree(expandDirectories = true) {
  workspaceRoots.value = {
    [previewWorkspace.id]: previewRootEntries,
    [previewWorkspaceB.id]: [{ name: "src", path: "src", isDirectory: true, depth: 0 }],
  };
  directoryChildren.value = { ...previewDirectoryChildren };
  if (expandDirectories) {
    expandedDirectories.value = new Set(Object.keys(previewDirectoryChildren));
  }
}

async function loadWorkspaceRoot(workspaceId: string) {
  if (props.preview) {
    applyPreviewTree();
    return;
  }
  workspaceRoots.value = await mergeFetchedRecordEntry(
    () => workspaceRoots.value,
    workspaceId,
    listTreeLevel(workspaceId),
  );
}

async function loadWorkspaceRoots(options?: { silent?: boolean; preserve?: boolean }) {
  const silent = Boolean(options?.silent);
  // 智能体改文件时只更新已加载的目录，不收起列表，也不跟着选中、打开文件。
  const preserve = Boolean(options?.preserve);
  const generation = ++treeLoadGeneration;
  const showLoading = !silent && !preserve && !hasExplorerTree();
  if (showLoading) loading.value = true;
  error.value = "";
  try {
    if (props.preview) {
      if (generation !== treeLoadGeneration) return;
      applyPreviewTree(!silent);
      if (silent) expandedDirectories.value = new Set();
      await revealOpenedFile();
      return;
    }
    const ids = workspaces.value.map((workspace) => workspace.id);
    const nextRoots = await recordFromFetchedKeys(ids, (id) =>
      listTreeLevel(id),
    );
    if (generation !== treeLoadGeneration) return;
    workspaceRoots.value = nextRoots;
    if (preserve) {
      const nextChildren = { ...directoryChildren.value };
      await Promise.all(Object.keys(directoryChildren.value).map(async (key) => {
        const split = key.indexOf(":");
        if (split < 0) return;
        const workspaceId = key.slice(0, split);
        const path = key.slice(split + 1);
        if (!ids.includes(workspaceId)) {
          delete nextChildren[key];
          return;
        }
        try {
          nextChildren[key] = await listTreeLevel(workspaceId, path);
        } catch {
          /* 这一层刷新失败时保留原来的列表 */
        }
      }));
      if (generation !== treeLoadGeneration) return;
      directoryChildren.value = nextChildren;
      return;
    }
    directoryChildren.value = {};
    expandedDirectories.value = new Set();
    await revealOpenedFile();
  } catch (cause) {
    if (generation !== treeLoadGeneration) return;
    error.value = cause instanceof Error ? cause.message : String(cause);
  } finally {
    if (generation === treeLoadGeneration && showLoading) loading.value = false;
  }
}

function refreshExplorer() {
  void loadWorkspaceRoots({ silent: true });
  void refreshGitViews();
}

async function refreshGitViews() {
  if (sourceControlPanel.value) {
    await sourceControlPanel.value.refresh();
    return;
  }
  await refreshGitStatuses();
}

async function refreshWorkspaceAfterDiskChange() {
  if (props.preview) return;
  try {
    refreshNavigationIndex();
    await Promise.all([
      loadWorkspaceRoots({ silent: true, preserve: true }),
      refreshGitViews(),
    ]);
    await refreshActiveFile();
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  }
}

function noteDiskChange(workspaceId: string, path: string, message: string) {
  const key = editorTabKey(workspaceId, path);
  if (key === activeEditorKey.value) {
    externalChangeMessage.value = message;
    externalChangePending.value = true;
    return;
  }
  diskChangeNotes.set(key, message);
}

function editorPathAffected(tabPath: string, changedPath: string) {
  const normalized = changedPath.replace(/\/+$/, "");
  if (!normalized) return false;
  return tabPath === normalized || tabPath.startsWith(`${normalized}/`);
}

function openedFileTarget() {
  const tab = activeEditorTab();
  // Canvas 标签不是文件：不在文件树里定位（canvas:// 路径会让后端报「工作区不存在」）
  if (tab?.canvas) return null;
  const workspaceId = tab?.workspaceId ?? activeFile.value?.workspaceId;
  const path = tab?.path ?? activeFile.value?.path;
  if (!workspaceId || !path) return null;
  if (!workspaces.value.some((workspace) => workspace.id === workspaceId)) {
    return null;
  }
  return { workspaceId, path };
}

function treeLevelEntries(workspaceId: string, dirPath: string) {
  if (!dirPath) return workspaceRoots.value[workspaceId] ?? [];
  return directoryChildren.value[treeKey(workspaceId, dirPath)] ?? [];
}

async function loadTreeAncestors(workspaceId: string, path: string) {
  if (!workspaceRoots.value[workspaceId] && !props.preview) {
    await loadWorkspaceRoot(workspaceId);
  }
  const parts = path.split("/").filter(Boolean);
  if (!parts.length) return false;
  const ancestors = parts.slice(0, -1);
  let prefix = "";
  for (const part of ancestors) {
    prefix = prefix ? `${prefix}/${part}` : part;
    const hit = treeLevelEntries(workspaceId, parentPathOf(prefix)).find(
      (entry) => entry.path === prefix,
    );
    if (!hit?.isDirectory) return false;
    const key = treeKey(workspaceId, prefix);
    if (!directoryChildren.value[key] && !props.preview) {
      try {
        directoryChildren.value = await mergeFetchedRecordEntry(
          () => directoryChildren.value,
          key,
          listTreeLevel(workspaceId, prefix),
        );
      } catch (cause) {
        error.value = cause instanceof Error ? cause.message : String(cause);
        return false;
      }
    }
  }
  return true;
}

function expandTreeAncestors(workspaceId: string, path: string) {
  expandedWorkspaces.value = new Set([...expandedWorkspaces.value, workspaceId]);
  const ancestors = path.split("/").filter(Boolean).slice(0, -1);
  const expanded = new Set(expandedDirectories.value);
  let prefix = "";
  for (const part of ancestors) {
    prefix = prefix ? `${prefix}/${part}` : part;
    expanded.add(treeKey(workspaceId, prefix));
  }
  expandedDirectories.value = expanded;
}

async function refreshTreeLevel(workspaceId: string, dirPath: string) {
  if (props.preview) return;
  if (!dirPath) {
    await loadWorkspaceRoot(workspaceId);
    return;
  }
  const key = treeKey(workspaceId, dirPath);
  directoryChildren.value = await mergeFetchedRecordEntry(
    () => directoryChildren.value,
    key,
    listTreeLevel(workspaceId, dirPath),
  );
}

let revealTreeToken = 0;

async function revealOpenedFile() {
  const token = ++revealTreeToken;
  const file = openedFileTarget();
  if (!file) {
    clearTreeSelection();
    return;
  }
  const ancestorsLoaded = await loadTreeAncestors(file.workspaceId, file.path);
  if (token !== revealTreeToken) return;
  const parent = parentPathOf(file.path);
  const listed = () =>
    treeLevelEntries(file.workspaceId, parent).some((entry) => entry.path === file.path);
  let onDisk = listed();
  const missing = diffStore.missingFiles.has(`${file.workspaceId}\n${file.path}`);
  if (ancestorsLoaded && !onDisk && !missing) {
    try {
      await refreshTreeLevel(file.workspaceId, parent);
      onDisk = listed();
    } catch {
      onDisk = false;
    }
  }
  if (token !== revealTreeToken) return;
  if (!ancestorsLoaded || (!onDisk && !missing)) {
    clearTreeSelection();
    return;
  }
  const settings = explorer.settings.value;
  if (!settings.autoReveal) return;
  if (isExcluded(file.path, fileNameOf(file.path), settings.autoRevealExclude, () => false)) return;
  expandTreeAncestors(file.workspaceId, file.path);
  selectTreeEntry(file.workspaceId, file.path, false);
  await nextTick();
  if (token !== revealTreeToken) return;
  if (settings.autoReveal === "focusNoScroll") {
    focusSelectedTreeRow();
    return;
  }
  fileTreeEl.value
    ?.querySelector(".tree-entry.selected")
    ?.scrollIntoView({ block: "nearest" });
}

async function loadTreeDirectory(workspaceId: string, path: string) {
  const key = treeKey(workspaceId, path);
  if (directoryChildren.value[key] || props.preview) return;
  loadingDirectories.value = new Set([...loadingDirectories.value, key]);
  try {
    directoryChildren.value = await mergeFetchedRecordEntry(
      () => directoryChildren.value,
      key,
      listTreeLevel(workspaceId, path),
    );
  } finally {
    const next = new Set(loadingDirectories.value);
    next.delete(key);
    loadingDirectories.value = next;
  }
}

/** 展开后若会压成 `a/b`，继续展开链尾以露出子文件。 */
async function autoExpandCompressedChildren(workspaceId: string, path: string) {
  if (!explorer.settings.value.compactFolders) return;
  let current = path;
  while (!breakCompactAt(workspaceId, current)) {
    const child = soleCompressibleChild(
      directoryChildren.value[treeKey(workspaceId, current)],
      (entry, siblings) => treeEntryHidden(workspaceId, entry, siblings),
      (childPath) => openEditorTreeKeys.value.has(treeKey(workspaceId, childPath)),
    );
    if (!child) break;
    try {
      await loadTreeDirectory(workspaceId, child.path);
    } catch (cause) {
      error.value = cause instanceof Error ? cause.message : String(cause);
      return;
    }
    expandedDirectories.value = new Set([
      ...expandedDirectories.value,
      treeKey(workspaceId, child.path),
    ]);
    current = child.path;
  }
}

async function toggleDirectory(workspaceId: string, entry: FileEntry) {
  const key = treeKey(workspaceId, entry.path);
  const expanded = new Set(expandedDirectories.value);
  try {
    if (expanded.has(key)) {
      expanded.delete(key);
      expandedDirectories.value = expanded;
      revealCollapsedFolder(entry.path);
      return;
    }
    if (!directoryChildren.value[key] && !props.preview) {
      try {
        await loadTreeDirectory(workspaceId, entry.path);
      } catch (cause) {
        error.value = cause instanceof Error ? cause.message : String(cause);
        return;
      }
    }
    expanded.add(key);
    expandedDirectories.value = expanded;
    await autoExpandCompressedChildren(workspaceId, entry.path);
  } finally {
    // 展开会把这一行挪进新的父节点，原来的焦点元素被拆掉，按键就到不了树。
    await nextTick();
    focusSelectedTreeRow();
  }
}

async function toggleExpandable(workspaceId: string, entry: ExplorerRow, recursive: boolean) {
  if (entry.nestParent) {
    toggleNest(workspaceId, entry.path);
    return;
  }
  if (!entry.isDirectory) return;
  const expanding = !expandedDirectories.value.has(treeKey(workspaceId, entry.path));
  if (!recursive) {
    await toggleDirectory(workspaceId, entry);
    return;
  }
  if (!expanding) {
    collapseDirectoryRecursive(workspaceId, entry.path);
    return;
  }
  await expandDirectoryRecursive(workspaceId, entry.path);
}

function collapseDirectoryRecursive(workspaceId: string, path: string) {
  const prefix = path ? `${path}/` : "";
  const next = new Set(expandedDirectories.value);
  next.delete(treeKey(workspaceId, path));
  for (const key of [...next]) {
    if (key.startsWith(`${workspaceId}:${prefix}`) || (path === "" && key.startsWith(`${workspaceId}:`))) {
      next.delete(key);
    }
  }
  expandedDirectories.value = next;
}

async function expandDirectoryRecursive(workspaceId: string, path: string) {
  await expandTreeFolder(workspaceId, path);
  const queue = [path];
  while (queue.length) {
    const current = queue.shift()!;
    const children = current ? directoryChildren.value[treeKey(workspaceId, current)] : workspaceRoots.value[workspaceId];
    for (const child of children ?? []) {
      if (!child.isDirectory) continue;
      await expandTreeFolder(workspaceId, child.path);
      queue.push(child.path);
    }
  }
}

function toggleWorkspace(workspaceId: string) {
  selectTreeEntry(workspaceId, "", true);
  const expanded = new Set(expandedWorkspaces.value);
  if (expanded.has(workspaceId)) expanded.delete(workspaceId);
  else expanded.add(workspaceId);
  expandedWorkspaces.value = expanded;
}

function collapseWorkspace(workspaceId: string) {
  rememberWorkspace(workspaceId);
  expandedWorkspaces.value = new Set(
    [...expandedWorkspaces.value].filter((item) => item !== workspaceId),
  );
}

let gitStatusTicket = 0;

async function refreshGitStatuses() {
  const ticket = ++gitStatusTicket;
  if (props.preview) {
    gitRepositories.value = [previewGitRepository, previewGitRepositoryB];
    gitEpoch.value += 1;
    return;
  }
  try {
    const next = await backend.listProjectGitStatus(projectId.value);
    if (ticket !== gitStatusTicket) return;
    gitRepositories.value = gitStatusForWorkspaces(
      next,
      workspaces.value.map((item) => item.id),
    );
  } catch {
    if (ticket !== gitStatusTicket) return;
    gitRepositories.value = [];
  }
  gitEpoch.value += 1;
}

function treeGitStatus(workspaceId: string, entry: FileEntry) {
  if (workspaceById(workspaceId)?.kind !== "git") return "";
  const index = treeGitIndexByWorkspace.value.get(workspaceId);
  if (entry.isDirectory) return index?.folders.get(entry.path)?.letter ?? "";
  return index?.files.get(entry.path) ?? "";
}

function treeGitBadgeTitle(workspaceId: string, entry: FileEntry) {
  const letter = treeGitStatus(workspaceId, entry);
  if (!letter) return "";
  if (!entry.isDirectory) return gitStatusTitle(letter);
  const count = treeGitIndexByWorkspace.value.get(workspaceId)?.folders.get(entry.path)?.count ?? 0;
  return count > 0 ? t("git.folderDirty", { count }) : gitStatusTitle(letter);
}

function browserTabLabel(url: string) {
  if (!url) return t("workbench.browserTab");
  try {
    return new URL(url).host || t("workbench.browserTab");
  } catch {
    return t("workbench.browserTab");
  }
}

function browserFileName(tab: EditorTab) {
  return tab.browser ? fileNameFromFileUrl(tab.browser.url) : "";
}

function editorTabName(tab: EditorTab) {
  if (tab.device === "list") return t("workbench.deviceTab");
  if (tab.device) return tab.device.name;
  if (tab.browser) return browserFileName(tab) || browserTabLabel(tab.browser.url);
  if (tab.canvas) return tab.canvas.title;
  return tab.gitDiff?.tabName || fileNameOf(tab.path);
}

function editorTabTitle(tab: EditorTab) {
  if (tab.device === "list") return t("workbench.deviceTab");
  if (tab.device) return tab.device.name;
  if (tab.browser) return tab.browser.url || t("workbench.browserTab");
  if (tab.canvas) return t("canvas.tabTitle", { title: tab.canvas.title });
  if (tab.gitDiff?.tabName) return tab.gitDiff.tabName;
  const diff = tab.gitDiff ? ` · ${tab.gitDiff.label}` : "";
  const base = tab.pinned ? tab.path : `${tab.path} · ${t("workbench.tabPreview")}`;
  if (!isEditorTabDirty(tab)) return `${base}${diff}`;
  return `${base}${diff} · ${t("workbench.tabDirtyHint")}`;
}

function treeGitClass(workspaceId: string, entry: FileEntry) {
  return gitStatusClass(treeGitStatus(workspaceId, entry));
}

function collapseExplorer() {
  expandedDirectories.value = new Set();
  expandedWorkspaces.value = new Set();
}

function dropWorkspaceUi(workspaceId: string) {
  for (const tab of editorTabs.value.filter((item) => item.workspaceId === workspaceId)) {
    removeEditorTab(tab);
  }
  for (const tab of terminalTabs.value.filter((item) => item.workspaceId === workspaceId)) {
    void killTerminal(tab.id);
  }
  if (selectedTree.value?.workspaceId === workspaceId) clearTreeSelection();
  expandedWorkspaces.value = new Set(
    [...expandedWorkspaces.value].filter((id) => id !== workspaceId),
  );
  const prefix = `${workspaceId}:`;
  expandedDirectories.value = new Set(
    [...expandedDirectories.value].filter((key) => !key.startsWith(prefix)),
  );
  const roots = { ...workspaceRoots.value };
  delete roots[workspaceId];
  workspaceRoots.value = roots;
  const children = { ...directoryChildren.value };
  for (const key of Object.keys(children)) {
    if (key.startsWith(prefix)) delete children[key];
  }
  directoryChildren.value = children;
  gitRepositories.value = gitRepositories.value.filter(
    (item) => item.workspaceId !== workspaceId,
  );
}

async function confirmDetachWorkspace(workspace: Workspace) {
  const repository =
    workspace.kind === "git"
      ? gitRepositoryByWorkspace.value.get(workspace.id)
      : undefined;
  // 文件夹没有 Git 状态。Git 项目在状态还没回来时用 null，避免把未知当成干净。
  const dirtyCount =
    workspace.kind === "git" ? (repository ? repository.changes.length : null) : 0;
  const unsavedCount = editorTabs.value.filter(
    (tab) => tab.workspaceId === workspace.id && isEditorTabDirty(tab),
  ).length;
  const sharedCheckout = (store.data?.workspaces ?? []).some(
    (item) => item.id !== workspace.id && item.workPath === workspace.workPath,
  );
  const message = detachWorkspacePrompt({
    name: workspace.name,
    mode: workspaceMode(workspace),
    isolationMode: workspace.isolationMode,
    branch: workspaceBranchName(workspace, repository?.branch),
    dirtyCount,
    unsavedCount,
    sharedCheckout,
  });
  if (!(await confirmDialog(message, { danger: true, type: "warning" }))) return;
  try {
    if (props.preview) {
      detachedWorkspaceIds.value = new Set([
        ...detachedWorkspaceIds.value,
        workspace.id,
      ]);
    } else {
      await store.detachWorkspace(workspace.id);
    }
    dropWorkspaceUi(workspace.id);
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  }
}

function findInFolder(workspaceId: string, folderPath: string) {
  const folder = folderPath.replace(/\\/g, "/").replace(/^\/+|\/+$/g, "");
  leftTab.value = "search";
  void nextTick(() => searchView.value?.findIn(workspaceId, folder ? `./${folder}` : ""));
}

function openTreeMenu(
  workspaceId: string,
  entry: FileEntry | null,
  event: MouseEvent,
) {
  event.preventDefault();
  event.stopPropagation();
  rememberWorkspace(workspaceId);
  explorer.contextSelect(treeItem(workspaceId, entry?.path ?? "", entry ? entry.isDirectory : true));
  treeMenu.value = { x: event.clientX, y: event.clientY, workspaceId, entry };
}

async function copyText(value: string) {
  try {
    await writeClipboard(value);
  } catch {
    error.value = t("explorer.clipboard.failed");
  }
}

function parentPathOf(path: string) {
  const parts = path.split("/").filter(Boolean);
  return parts.length > 1 ? parts.slice(0, -1).join("/") : "";
}

function joinRelative(parentPath: string, name: string) {
  return parentPath ? `${parentPath}/${name}` : name;
}

function sortTreeEntries(entries: FileEntry[]) {
  return [...entries].sort((left, right) => {
    if (left.isDirectory !== right.isDirectory)
      return left.isDirectory ? -1 : 1;
    return left.name.localeCompare(right.name, "en");
  });
}

function readTreeLevel(workspaceId: string, parentPath: string) {
  return parentPath
    ? (directoryChildren.value[treeKey(workspaceId, parentPath)] ?? [])
    : (workspaceRoots.value[workspaceId] ?? []);
}

function writeTreeLevel(
  workspaceId: string,
  parentPath: string,
  entries: FileEntry[],
) {
  const next = sortTreeEntries(entries);
  if (!parentPath) {
    workspaceRoots.value = { ...workspaceRoots.value, [workspaceId]: next };
    return;
  }
  directoryChildren.value = {
    ...directoryChildren.value,
    [treeKey(workspaceId, parentPath)]: next,
  };
}

function applyLocalCreate(
  workspaceId: string,
  parentPath: string,
  name: string,
  isDirectory: boolean,
  depth: number,
) {
  const path = joinRelative(parentPath, name);
  const current = readTreeLevel(workspaceId, parentPath);
  if (current.some((item) => item.name === name)) {
    throw new Error(isDirectory ? t("workbench.error.folderExists") : t("workbench.error.fileExists"));
  }
  writeTreeLevel(workspaceId, parentPath, [
    ...current,
    { name, path, isDirectory, depth },
  ]);
  return path;
}

function applyLocalRename(
  workspaceId: string,
  parentPath: string,
  from: string,
  to: string,
  name: string,
) {
  const current = readTreeLevel(workspaceId, parentPath);
  if (current.some((item) => item.path !== from && item.name === name)) {
    throw new Error(t("workbench.error.targetExists"));
  }
  writeTreeLevel(
    workspaceId,
    parentPath,
    current.map((item) =>
      item.path === from ? { ...item, path: to, name } : item,
    ),
  );
}

function applyLocalDelete(
  workspaceId: string,
  parentPath: string,
  path: string,
) {
  writeTreeLevel(
    workspaceId,
    parentPath,
    readTreeLevel(workspaceId, parentPath).filter((item) => item.path !== path),
  );
}

async function reloadTreeLevel(workspaceId: string, parentPath: string) {
  if (props.preview) return;
  if (!parentPath) {
    workspaceRoots.value = await mergeFetchedRecordEntry(
      () => workspaceRoots.value,
      workspaceId,
      listTreeLevel(workspaceId),
    );
    return;
  }
  const key = treeKey(workspaceId, parentPath);
  directoryChildren.value = await mergeFetchedRecordEntry(
    () => directoryChildren.value,
    key,
    listTreeLevel(workspaceId, parentPath),
  );
}

function startCreate(
  workspaceId: string,
  parentPath: string,
  isFolder: boolean,
) {
  treeEditSubmitted.value = false;
  rememberWorkspace(workspaceId);
  expandedWorkspaces.value = new Set([
    ...expandedWorkspaces.value,
    workspaceId,
  ]);
  if (parentPath) {
    expandedDirectories.value = new Set([
      ...expandedDirectories.value,
      treeKey(workspaceId, parentPath),
    ]);
    if (
      !directoryChildren.value[treeKey(workspaceId, parentPath)] &&
      !props.preview
    ) {
      void (async () => {
        await reloadTreeLevel(workspaceId, parentPath);
        treeEdit.value = {
          workspaceId,
          parentPath,
          mode: isFolder ? "folder" : "file",
          name: "",
          depth: parentPath.split("/").length,
        };
        focusTreeEditInput();
      })();
      return;
    }
  }
  treeEdit.value = {
    workspaceId,
    parentPath,
    mode: isFolder ? "folder" : "file",
    name: "",
    depth: parentPath ? parentPath.split("/").length : 0,
  };
  focusTreeEditInput();
}

function startRename(workspaceId: string, entry: FileEntry) {
  treeEditSubmitted.value = false;
  rememberWorkspace(workspaceId);
  // 紧凑文件夹行的 name 是整条链，重命名只针对最后一级。
  const name = fileNameOf(entry.path);
  treeEdit.value = {
    workspaceId,
    parentPath: parentPathOf(entry.path),
    mode: "rename",
    name,
    path: entry.path,
    depth: entry.depth,
  };
  const [start, end] = renameSelection(name, entry.isDirectory);
  treeEditAcceptBlur.value = false;
  void nextTick(() => {
    const input = treeEditInput.value;
    input?.focus({ preventScroll: true });
    input?.setSelectionRange(start, end);
    requestAnimationFrame(() => {
      treeEditAcceptBlur.value = true;
    });
  });
}

async function commitTreeEdit() {
  const edit = treeEdit.value;
  if (!edit) return;
  // 失焦提交时名称有错就直接放弃。
  if (treeEditProblem.value?.severity === "error") {
    treeEdit.value = null;
    return;
  }
  const name = wellFormedFileName(edit.name).replace(/\\/g, "/").replace(/\/{2,}/g, "/");
  const nested = name.includes("/");
  const nextPath = joinRelative(edit.parentPath, name);
  const isDirectory =
    edit.mode === "folder" ||
    (edit.mode === "rename" && Boolean(readTreeLevel(edit.workspaceId, edit.parentPath).find((item) => item.path === edit.path)?.isDirectory));
  try {
    if (edit.mode === "rename" && edit.path && nextPath !== edit.path) {
      if (props.preview) {
        applyLocalRename(
          edit.workspaceId,
          edit.parentPath,
          edit.path,
          nextPath,
          name,
        );
        renameEditorsUnder(edit.workspaceId, edit.path, nextPath);
      } else {
        if (nested) {
          const [result] = await explorerBackend.transferEntries(
            [{ sourceWorkspaceId: edit.workspaceId, source: edit.path, targetWorkspaceId: edit.workspaceId, target: nextPath }],
            false,
          );
          if (result?.error) throw new Error(result.error.replace(explorerBackend.TARGET_EXISTS_PREFIX, t("explorer.error.existsPrefix")));
        } else {
          await backend.renameWorkspaceEntry(edit.workspaceId, edit.path, nextPath);
        }
        renameEditorsUnder(edit.workspaceId, edit.path, nextPath);
        explorer.recordRename(edit.workspaceId, edit.path, nextPath);
        await reloadTreeLevel(edit.workspaceId, edit.parentPath);
        if (nested) await reloadTreeLevel(edit.workspaceId, parentPathOf(nextPath)).catch(() => undefined);
        refreshGitViews();
      }
      await revealTreeEntry(edit.workspaceId, nextPath, isDirectory);
    } else if (edit.mode === "file" || edit.mode === "folder") {
      if (props.preview) {
        applyLocalCreate(edit.workspaceId, edit.parentPath, name, isDirectory, edit.depth);
      } else {
        await explorerBackend.createEntry(edit.workspaceId, nextPath, isDirectory).catch((cause) => {
          const message = cause instanceof Error ? cause.message : String(cause);
          throw new Error(message.replace(explorerBackend.TARGET_EXISTS_PREFIX, t("explorer.error.existsPrefix")));
        });
        explorer.recordCreate(edit.workspaceId, nextPath, isDirectory);
        await reloadTreeLevel(edit.workspaceId, edit.parentPath);
        if (nested) await loadTreeAncestors(edit.workspaceId, nextPath);
        refreshGitViews();
      }
      treeEdit.value = null;
      await revealTreeEntry(edit.workspaceId, nextPath, isDirectory);
      if (!isDirectory) {
        await openFile(edit.workspaceId, { name: fileNameOf(nextPath), path: nextPath, isDirectory: false, depth: edit.depth }, true);
      }
    }
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  } finally {
    treeEdit.value = null;
  }
}

async function revealTreeEntry(workspaceId: string, path: string, isDirectory: boolean) {
  expandTreeAncestors(workspaceId, path);
  selectTreeEntry(workspaceId, path, isDirectory);
  await nextTick();
  scrollTreeRowIntoView(path);
  focusSelectedTreeRow();
}

function onTreeMenuSelect(id: string) {
  const menu = treeMenu.value;
  treeMenu.value = null;
  if (!menu) return;
  const workspace = workspaceById(menu.workspaceId);
  if (!workspace) return;
  const createParent = menu.entry?.isDirectory
    ? menu.entry.path
    : menu.entry
      ? parentPathOf(menu.entry.path)
      : "";
  if (id === "new-file") {
    startCreate(workspace.id, createParent, false);
    return;
  }
  if (id === "new-folder") {
    startCreate(workspace.id, createParent, true);
    return;
  }
  if (id === "find-in-folder") {
    const folder = menu.entry?.isDirectory ? menu.entry.path : "";
    void findInFolder(workspace.id, folder);
    return;
  }
  if (id === "refresh") {
    refreshExplorer();
    return;
  }
  if (id === "collapse") {
    collapseWorkspace(workspace.id);
    return;
  }
  if (id === "detach") {
    void confirmDetachWorkspace(workspace);
    return;
  }
  const targets = explorer.actionItems();
  if (id === "copy-path") {
    void explorer.copyPaths(targets.length ? targets : [treeItem(workspace.id, "", true)], false);
    return;
  }
  if (id === "copy-branch") {
    const branch = workspaceBranchName(
      workspace,
      gitRepositoryByWorkspace.value.get(workspace.id)?.branch,
    );
    if (branch) void copyText(branch);
    return;
  }
  if (id === "copy-rel") {
    void explorer.copyPaths(targets.length ? targets : [treeItem(workspace.id, "", true)], true);
    return;
  }
  if (id === "copy-name") {
    const names = (targets.length ? targets : [treeItem(workspace.id, "", true)]).map((item) => item.name).filter(Boolean);
    if (names.length) void copyText(names.join("\n"));
    return;
  }
  if (id === "cut" || id === "copy") {
    void explorer.setClipboard(targets, id === "cut");
    return;
  }
  if (id === "paste") {
    void explorer.paste(menu.entry ? treeItem(workspace.id, menu.entry.path, menu.entry.isDirectory) : treeItem(workspace.id, "", true));
    return;
  }
  if (id === "open-external" && menu.entry) {
    void explorerBackend.openExternal(workspace.id, menu.entry.path).catch((cause) => {
      error.value = cause instanceof Error ? cause.message : String(cause);
    });
    return;
  }
  if (id === "open-pinned" && menu.entry) {
    onTreeOpenPinned(workspace.id, menu.entry);
    return;
  }
  if (id === "select-compare" && menu.entry) {
    explorer.compareSource.value = treeItem(workspace.id, menu.entry.path, false);
    return;
  }
  if (id === "compare-with" && menu.entry && explorer.compareSource.value) {
    void compareTreeFiles(explorer.compareSource.value, treeItem(workspace.id, menu.entry.path, false));
    return;
  }
  if (id === "compare-selected") {
    const files = targets.filter((item) => !item.isDirectory);
    if (files.length === 2) void compareTreeFiles(files[0], files[1]);
    return;
  }
  if (id === "open-timeline" && menu.entry) {
    void openTreeTimeline(workspace.id, menu.entry.path);
    return;
  }
  if (id === "copy-remote" && menu.entry) {
    void copyRemoteLink(workspace.id, menu.entry.path);
    return;
  }
  if (id === "git-open-changes" && menu.entry) {
    const change = entryGitChange(workspace.id, menu.entry.path);
    if (change) {
      void openSourceControlChange({
        workspaceId: workspace.id,
        path: change.path,
        group: gitChangeGroup(change),
        status: gitStatusLetter(change),
      });
    }
    return;
  }
  if (id === "git-stage" || id === "git-unstage" || id === "git-discard") {
    void runTreeGitAction(id, targets);
    return;
  }
  if (id === "git-ignore") {
    void addToGitignore(workspace.id, targets);
    return;
  }
  if (id === "open-terminal") {
    const relative = !menu.entry
      ? ""
      : menu.entry.isDirectory
        ? menu.entry.path
        : parentPathOf(menu.entry.path);
    void openIntegratedTerminal(workspace, relative);
    return;
  }
  if (id === "reveal") {
    void backend
      .revealWorkspacePath(workspace.id, menu.entry?.path)
      .catch((cause) => {
        error.value = cause instanceof Error ? cause.message : String(cause);
      });
    return;
  }
  if (id === "attach" && menu.entry) {
    for (const item of targets) {
      attachWorkspacePath({ workspaceId: item.workspaceId, path: item.path, isDirectory: item.isDirectory });
    }
    return;
  }
  // 与首页「添加项目」完全一致：打开空的 AddWorkspaceModal，由用户自己选目录
  if (id === "add-project") {
    openAddWorkspaceModal();
    return;
  }
  if (id === "rename" && menu.entry) {
    startRename(workspace.id, menu.entry);
    return;
  }
  if (id === "delete" && menu.entry) {
    void explorer.deleteItems(targets, false);
    return;
  }
  if (id === "open" && menu.entry) {
    const files = targets.filter((item) => !item.isDirectory);
    if (files.length > 1) {
      for (const item of files) void openEditorFile(item.workspaceId, item.path, { pin: true });
      return;
    }
    void onTreeOpen(workspace.id, menu.entry);
  }
}

function gitChangeGroup(change: GitFileStatus) {
  if (change.indexStatus === "?" || change.worktreeStatus === "?") return "untracked" as const;
  const groups = scmGroups([change]);
  if (groups.merge.length) return "merge" as const;
  if (groups.changes.length) return "changes" as const;
  return "staged" as const;
}

async function runTreeGitAction(id: "git-stage" | "git-unstage" | "git-discard", targets: ExplorerItem[]) {
  const byWorkspace = new Map<string, string[]>();
  for (const item of targets) {
    const changes = entryGitChanges(item.workspaceId, item.path, item.isDirectory).filter((change) =>
      id === "git-unstage"
        ? change.indexStatus !== " " && change.indexStatus !== "?"
        : change.worktreeStatus !== " ",
    );
    if (!changes.length) continue;
    byWorkspace.set(item.workspaceId, [...(byWorkspace.get(item.workspaceId) ?? []), ...changes.map((change) => change.path)]);
  }
  if (!byWorkspace.size) return;
  if (id === "git-discard") {
    const paths = [...byWorkspace.values()].flat();
    const untracked = [...byWorkspace].flatMap(([workspaceId, list]) =>
      list.filter((path) => entryGitChange(workspaceId, path)?.worktreeStatus === "?"),
    );
    const answer = await explorer.confirm({
      type: "warning",
      message:
        untracked.length === paths.length
          ? paths.length === 1
            ? t("workbench.gitDiscardDeleteOne", { name: fileNameOf(paths[0]) })
            : t("workbench.gitDiscardDeleteMany", { count: paths.length })
          : paths.length === 1
            ? t("workbench.gitDiscardRevertOne", { name: fileNameOf(paths[0]) })
            : t("workbench.gitDiscardRevertMany", { count: paths.length }),
      detail: untracked.length ? t("workbench.gitDiscardUntrackedDetail") : t("workbench.gitDiscardIrreversible"),
      primary: untracked.length === paths.length ? t("workbench.gitDiscardDeleteFiles") : t("workbench.gitDiscard"),
      danger: true,
    });
    if (!answer.confirmed) return;
  }
  try {
    for (const [workspaceId, paths] of byWorkspace) {
      if (id === "git-discard") await backend.gitDiscardFiles(workspaceId, paths);
      else if (id === "git-stage") {
        const changes = gitRepositoryByWorkspace.value.get(workspaceId)?.changes ?? [];
        await resolveMergeStage(changes, paths, {
          ...mergeStageDialogs(),
          read: async (path) => (await backend.readWorkspaceFile(workspaceId, path)).content,
          remove: (pending) => backend.gitRemoveFiles(workspaceId, pending),
          stage: (pending) => backend.gitStageFiles(workspaceId, pending, true),
        });
      } else await backend.gitStageFiles(workspaceId, paths, false);
    }
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  }
  refreshGitViews();
  if (id === "git-discard") {
    await loadWorkspaceRoots({ silent: true, preserve: true });
    for (const [workspaceId, paths] of byWorkspace) void reconcileOpenEditors(workspaceId, paths);
  }
}

async function addToGitignore(workspaceId: string, targets: ExplorerItem[]) {
  if (props.preview) return;
  const lines = targets.filter((item) => item.workspaceId === workspaceId && item.path).map((item) => `/${item.path}${item.isDirectory ? "/" : ""}`);
  if (!lines.length) return;
  try {
    let content = "";
    try {
      content = (await backend.readWorkspaceFile(workspaceId, ".gitignore")).content;
    } catch {
      content = "";
    }
    const existing = new Set(content.split(/\r?\n/).map((line) => line.trim()));
    const added = lines.filter((line) => !existing.has(line));
    if (!added.length) return;
    const eol = content.includes("\r\n") ? "\r\n" : "\n";
    const next = `${content}${content && !content.endsWith("\n") ? eol : ""}${added.join(eol)}${eol}`;
    if (content) await backend.writeWorkspaceFile(workspaceId, ".gitignore", next);
    else await backend.createWorkspaceFile(workspaceId, ".gitignore", next);
    await reloadTreeLevel(workspaceId, "");
    refreshGitViews();
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  }
}

function remoteWebUrl(remote: string) {
  let url = remote.trim().replace(/\.git$/, "");
  const scp = /^(?:[\w.-]+@)?([\w.-]+):(?!\/\/)(.+)$/.exec(url);
  if (scp) url = `https://${scp[1]}/${scp[2]}`;
  url = url.replace(/^ssh:\/\/(?:[\w.-]+@)?([\w.-]+)(?::\d+)?\//, "https://$1/").replace(/^git:\/\//, "https://");
  url = url.replace(/^https?:\/\/[^@/]+@/, "https://");
  return /^https?:\/\//.test(url) ? url : null;
}

async function copyRemoteLink(workspaceId: string, path: string) {
  try {
    const info = await explorerBackend.gitRemote(workspaceId);
    const base = info ? remoteWebUrl(info.remote) : null;
    if (!info || !base) {
      error.value = t("workbench.error.noOrigin");
      return;
    }
    const ref = info.commit || info.branch;
    const file = `${info.prefix}${path}`.split("/").map(encodeURIComponent).join("/");
    const host = new URL(base).hostname;
    const link = host.includes("gitlab")
      ? `${base}/-/blob/${ref}/${file}`
      : host.includes("bitbucket")
        ? `${base}/src/${ref}/${file}`
        : `${base}/blob/${ref}/${file}`;
    await copyText(link);
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  }
}

async function readCompareSide(item: ExplorerItem) {
  if (props.preview) {
    const file = previewFileContent(item.path, item.workspaceId);
    return { content: file.content, language: file.language };
  }
  const file = await backend.readWorkspaceFile(item.workspaceId, item.path);
  return { content: file.content, language: file.language };
}

function openConflictCompare(payload: { current: string; incoming: string }) {
  const file = activeFile.value;
  if (!file) return;
  const name = fileNameOf(file.path);
  const title = t("scm.diff.merge.compare", { name });
  const id = `merge-compare:${file.workspaceId}:${file.path}`;
  const next: FileContent = {
    workspaceId: file.workspaceId,
    path: file.path,
    content: payload.incoming,
    language: file.language,
    size: payload.incoming.length,
    readOnly: true,
  };
  const gitDiff = {
    id,
    original: payload.current,
    modified: payload.incoming,
    binary: false,
    label: title,
    short: t("scm.conflict.compare"),
    tabName: title,
  };
  const existing = editorTabs.value.find((tab) => tab.gitDiff?.id === id);
  if (existing) {
    existing.gitDiff = gitDiff;
    existing.file = next;
    existing.original = payload.incoming;
    activateEditorTab(existing);
    return;
  }
  const tab: EditorTab = {
    workspaceId: file.workspaceId,
    path: file.path,
    pinned: true,
    file: next,
    original: payload.incoming,
    detectedLanguage: file.language,
    gitDiff,
  };
  editorTabs.value = [...editorTabs.value, tab];
  activateEditorTab(tab);
}

async function compareTreeFiles(left: ExplorerItem, right: ExplorerItem) {
  try {
    const [original, modified] = await Promise.all([readCompareSide(left), readCompareSide(right)]);
    const id = `compare:${left.key}\n${right.key}`;
    const label = `${left.name} ↔ ${right.name}`;
    const file: FileContent = {
      workspaceId: right.workspaceId,
      path: right.path,
      content: modified.content,
      language: modified.language,
      size: modified.content.length,
      readOnly: true,
    };
    const existing = editorTabs.value.find((tab) => tab.gitDiff?.id === id);
    const gitDiff = { id, original: original.content, modified: modified.content, binary: false, label, short: t("workbench.compareShort"), icon: "diff" };
    if (existing) {
      existing.gitDiff = gitDiff;
      existing.file = file;
      existing.original = modified.content;
      activateEditorTab(existing);
      return;
    }
    const tab: EditorTab = {
      workspaceId: right.workspaceId,
      path: right.path,
      pinned: true,
      file,
      original: modified.content,
      detectedLanguage: modified.language,
      gitDiff,
    };
    editorTabs.value = [...editorTabs.value, tab];
    activateEditorTab(tab);
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  }
}

async function openTreeTimeline(workspaceId: string, path: string) {
  await openEditorFile(workspaceId, path, { pin: true });
  if (!showTimeline.value) toggleExplorerView("timeline");
  await nextTick();
  timelineUiPane.value?.setExpanded(true);
}

function editorTabKey(workspaceId: string, path: string) {
  return `${workspaceId}:${path}`;
}

function tabKey(tab: EditorTab) {
  return tab.gitDiff?.id ?? editorTabKey(tab.workspaceId, tab.path);
}

const activeGitDiff = computed(() => {
  const tab = editorTabs.value.find((item) => tabKey(item) === activeEditorKey.value);
  return tab?.gitDiff ?? null;
});

const diffEditorActions = computed(() => {
  const group = activeGitDiff.value?.source?.group;
  if (group === "changes") return "worktree" as const;
  if (group === "merge") return "merge" as const;
  return "none" as const;
});

const mergeEditorSides = ref<{ current: string; incoming: string } | null>(null);
const activeConflictCount = computed(() => {
  if (!activeFile.value || activeGitDiff.value) return 0;
  return findMergeConflicts(activeFile.value.content).length;
});

watch(
  () => [activeFile.value?.workspaceId, activeFile.value?.path, activeConflictCount.value] as const,
  ([workspaceId, path, conflicts], previous) => {
    if (!previous || previous[0] !== workspaceId || previous[1] !== path || conflicts === 0) {
      mergeEditorSides.value = null;
    }
  },
);

async function readMergeSide(revision: string, workspaceId: string, path: string) {
  try {
    const file = await backend.gitRevisionFile(workspaceId, revision, path);
    if (file.binary || !file.inRepo) return null;
    return file.content;
  } catch {
    return null;
  }
}

async function toggleMergeEditor() {
  if (mergeEditorSides.value) {
    mergeEditorSides.value = null;
    return;
  }
  const file = activeFile.value;
  if (!file) return;
  const compared = compareConflictTexts(file.content);
  const [ours, theirs] = await Promise.all([
    readMergeSide(":2", file.workspaceId, file.path),
    readMergeSide(":3", file.workspaceId, file.path),
  ]);
  mergeEditorSides.value = {
    current: ours ?? compared?.current ?? "",
    incoming: theirs ?? compared?.incoming ?? "",
  };
}

const activeMedia = computed(() => {
  if (activeGitDiff.value) return "";
  const media = activeFile.value?.media;
  if (isPreviewMedia(media)) return media;
  return "";
});

const htmlActive = computed(() =>
  Boolean(activeFile.value && !activeGitDiff.value && isHtmlFile(activeFile.value)),
);

const markdownToggleVisible = computed(() =>
  Boolean(
    activeFile.value
    && !activeGitDiff.value
    && (isMarkdownFile(activeFile.value) || isHtmlFile(activeFile.value)),
  ),
);

const markdownMode = computed(() => {
  const file = activeFile.value;
  if (!file || !markdownToggleVisible.value) return "source";
  // HTML / Markdown 默认都看源码，可手动切到 Preview。
  return markdownModes.value[editorLanguageKey(file.workspaceId, file.path)] ?? "source";
});

function setMarkdownMode(mode: "preview" | "source") {
  const file = activeFile.value;
  if (!file) return;
  if (mode === "preview") flushActiveEditorTab();
  const key = editorLanguageKey(file.workspaceId, file.path);
  markdownModes.value = { ...markdownModes.value, [key]: mode };
  if (mode === "source") void nextTick(() => editorWithDiff.value?.layout(true));
}

function openMarkdownLink(path: string) {
  const file = activeFile.value;
  if (!file) return;
  void openEditorFile(file.workspaceId, path, { pin: true });
}

function applyFileLanguage(file: FileContent): FileContent {
  return editorStatus.applyOverride(file);
}

function setActiveLanguage(language: string) {
  const file = activeFile.value;
  if (!file) return;
  activeFile.value = { ...file, language };
  const tab = findEditorTab(file.workspaceId, file.path);
  if (tab) tab.file = { ...tab.file, language };
}

function findEditorTab(workspaceId: string, path: string) {
  return editorTabs.value.find(
    (item) => !item.gitDiff && item.workspaceId === workspaceId && item.path === path,
  );
}

function readLiveEditorValue() {
  const component = editorWithDiff.value;
  if (component?.ready()) {
    const value = component.getValue();
    return value == null ? null : value;
  }
  const editor = codeEditor.value;
  const model = editor?.getModel();
  if (!editor || !model || model.isDisposed()) return null;
  return editor.getValue();
}

function flushActiveEditorTab() {
  const tab = editorTabs.value.find((item) => tabKey(item) === activeEditorKey.value);
  if (!tab || isVirtualTab(tab) || !activeFile.value) return;
  const editorValue = readLiveEditorValue();
  if (editorValue != null) activeFile.value.content = editorValue;
  tab.file = activeFile.value;
  tab.original = originalContent.value;
}

const ignoreDirtyPin = ref(false);

async function refreshPendingFileContents() {
  if (props.preview) return;
  const workspaceIds = workspaces.value.map((workspace) => workspace.id);
  const next = new Map(pendingFileContents.value);
  for (const file of diffStore.listSnapshotFiles(workspaceIds)) {
    if (findEditorTab(file.workspaceId, file.filePath)) continue;
    if (
      activeFile.value?.workspaceId === file.workspaceId &&
      activeFile.value.path === file.filePath
    ) {
      continue;
    }
    try {
      const loaded = await backend.readWorkspaceFile(file.workspaceId, file.filePath);
      next.set(diffFileKey(file.workspaceId, file.filePath), loaded.content);
      diffStore.markFilePresent(file.workspaceId, file.filePath);
    } catch {
      if (diffStore.isMissingAccepted(file.workspaceId, file.filePath)) continue;
      next.set(diffFileKey(file.workspaceId, file.filePath), "");
      diffStore.markFileMissing(file.workspaceId, file.filePath);
    }
  }
  pendingFileContents.value = next;
}

const diffFileActionBusy = ref(false);

function isWriteTimelineItem(item: ChatMessage["timeline"][number]) {
  if (item.tool === "Edit" || item.tool === "Write" || item.tool === "Create") return true;
  const kind = itemKind(item);
  return kind === "edit" || kind === "write";
}

// 写入工具迟迟没有结果时不能一直把文件锁成只读（光标会消失、无法输入）；超过这个时间就放行。
const WRITE_LOCK_STALE_MS = 90_000;
const WRITE_LOCK_TICK_MS = 10_000;
const writeLockClock = ref(Date.now());
let writeLockTimer = 0;
function startWriteLockClock() {
  window.clearInterval(writeLockTimer);
  writeLockClock.value = Date.now();
  writeLockTimer = window.setInterval(() => {
    writeLockClock.value = Date.now();
  }, WRITE_LOCK_TICK_MS);
}
function stopWriteLockClock() {
  window.clearInterval(writeLockTimer);
}
startWriteLockClock();
onActivated(startWriteLockClock);
onDeactivated(stopWriteLockClock);
onBeforeUnmount(stopWriteLockClock);

const filesBeingWritten = computed(() => {
  const now = writeLockClock.value;
  const keys = new Set<string>();
  for (const event of Object.values(store.runStates)) {
    if (event.status !== "running") continue;
    const timeline =
      store.messages[event.sessionId]?.find((message) => message.runId === event.runId)?.timeline ??
      [];
    const pending = new Map<string, string>();
    for (const item of timeline) {
      if (item.eventType === "tool_result") {
        pending.delete(item.callId || "__anon__");
        continue;
      }
      if (item.eventType !== "tool_use" || !isWriteTimelineItem(item)) continue;
      const startedAt = Date.parse(item.createdAt);
      if (Number.isFinite(startedAt) && now - startedAt > WRITE_LOCK_STALE_MS) continue;
      const raw = toolPath(item);
      if (!raw) continue;
      const resolved = resolveToolPath(raw);
      if (!resolved?.path) continue;
      pending.set(item.callId || "__anon__", `${resolved.workspaceId}\n${resolved.path}`);
    }
    for (const key of pending.values()) keys.add(key);
  }
  return keys;
});

const activeFileBeingWritten = computed(() => {
  const file = activeFile.value;
  if (!file) return false;
  return filesBeingWritten.value.has(`${file.workspaceId}\n${file.path}`);
});
const activeFileMissing = computed(() => {
  const file = activeFile.value;
  if (!file) return false;
  void diffStore.missingFiles;
  return diffStore.missingFiles.has(`${file.workspaceId}\n${file.path}`);
});
const acceptFileActionDisabled = computed(() => {
  if (diffFileActionBusy.value) return true;
  const pendingHere = pendingDiffIndex.value >= 0 || activeFileMissing.value;
  if (editorPendingChunks.value > 0) return activeFileBeingWritten.value;
  return !pendingHere;
});
const undoFileActionDisabled = computed(
  () =>
    diffFileActionBusy.value ||
    activeFileBeingWritten.value ||
    editorPendingChunks.value === 0,
);

const currentFileHasPending = computed(
  () => pendingDiffIndex.value >= 0 || activeFileMissing.value,
);
const showDiffFallbackActions = computed(
  () =>
    pendingDiffFiles.value.length > 0 &&
    !currentFileHasPending.value &&
    !activeFileBeingWritten.value,
);

function onEditorPendingChunks(count: number) {
  editorPendingChunks.value = count;
}

function onEditorDiffGroups(count: number) {
  editorDiffGroupCount.value = count;
  if (editorDiffGroupIndex.value > count - 1) editorDiffGroupIndex.value = 0;
}

function stepDiffGroup(delta: number) {
  const count = editorDiffGroupCount.value;
  if (!count) return;
  const next = (editorDiffGroupIndex.value + delta + count) % count;
  editorDiffGroupIndex.value = next;
  editorWithDiff.value?.revealDiffGroup(next);
}

watch(
  () =>
    activeFile.value
      ? `${activeFile.value.workspaceId}\n${activeFile.value.path}`
      : "",
  () => {
    editorPendingChunks.value = 0;
    editorDiffGroupCount.value = 0;
    editorDiffGroupIndex.value = 0;
  },
);

async function acceptAllCurrentFile() {
  const file = activeFile.value;
  if (!file || acceptFileActionDisabled.value) return;
  diffFileActionBusy.value = true;
  try {
    if (editorPendingChunks.value > 0) {
      await editorWithDiff.value?.acceptAll();
    }
    await diffStore.acceptMissingFile(file.workspaceId, file.path);
    const next = new Map(pendingFileContents.value);
    next.delete(diffFileKey(file.workspaceId, file.path));
    pendingFileContents.value = next;
  } finally {
    diffFileActionBusy.value = false;
  }
}

async function undoAllCurrentFile() {
  if (!activeFile.value || undoFileActionDisabled.value) return;
  diffFileActionBusy.value = true;
  try {
    await editorWithDiff.value?.undoAll();
  } finally {
    diffFileActionBusy.value = false;
  }
}

async function acceptAllPendingFiles() {
  if (diffFileActionBusy.value) return;
  const files = pendingDiffFiles.value.slice();
  if (!files.length) return;
  diffFileActionBusy.value = true;
  try {
    await diffStore.acceptFiles(files);
    const nextContents = new Map(pendingFileContents.value);
    for (const file of files) nextContents.delete(diffFileKey(file.workspaceId, file.filePath));
    pendingFileContents.value = nextContents;
  } finally {
    diffFileActionBusy.value = false;
  }
}

async function goNextChangeFile() {
  const files = pendingDiffFiles.value;
  if (!files.length) return;
  const current = activeFile.value;
  const target = current
    ? (files.find((file) => {
        const byPath = file.filePath.localeCompare(current.path);
        return byPath > 0 || (byPath === 0 && file.workspaceId.localeCompare(current.workspaceId) > 0);
      }) ?? files[0])
    : files[0];
  await openEditorFile(target.workspaceId, target.filePath, { revealTree: true });
}

async function goPendingDiffFile(delta: number) {
  const files = pendingDiffFiles.value;
  if (!files.length) return;
  const current = pendingDiffIndex.value;
  const nextIndex =
    current < 0
      ? delta > 0
        ? 0
        : files.length - 1
      : (current + delta + files.length) % files.length;
  const target = files[nextIndex];
  await openEditorFile(target.workspaceId, target.filePath, { revealTree: true });
}

function activateEditorTab(tab: EditorTab) {
  const previous = activeEditorTab();
  flushActiveEditorTab();
  // 切标签时 Monaco 往往不 blur；对齐 VS Code onFocusChange，离开当前编辑器就落盘。
  if (
    autoSaveOnFocusLoss.value
    && !props.preview
    && previous
    && tabKey(previous) !== tabKey(tab)
    && !isVirtualTab(previous)
    && !previous.file.readOnly
    && isEditorTabDirty(previous)
  ) {
    void saveTab(previous);
  }
  ignoreDirtyPin.value = true;
  const key = tabKey(tab);
  activeEditorKey.value = key;
  // Canvas 标签没有文件：activeFile 置空，大纲、LSP、git 等跟着当前文件走的逻辑都不会拿假路径去请求
  activeFile.value = tab.canvas || tab.browser || tab.device ? null : tab.file;
  originalContent.value = tab.original;
  if (isVirtualTab(tab)) {
    externalChangePending.value = false;
  } else {
    const note = diskChangeNotes.get(editorTabKey(tab.workspaceId, tab.path));
    if (note) {
      diskChangeNotes.delete(editorTabKey(tab.workspaceId, tab.path));
      externalChangeMessage.value = note;
      externalChangePending.value = true;
    } else {
      externalChangePending.value = false;
    }
  }
  void nextTick(() => {
    ignoreDirtyPin.value = false;
  });
  void revealOpenedFile();
}

function pinEditorTab(tab: EditorTab) {
  tab.pinned = true;
}

function isEditorTabDirty(tab: EditorTab) {
  if (isVirtualTab(tab)) return false;
  if (tabKey(tab) === activeEditorKey.value) {
    return Boolean(
      activeFile.value && activeFile.value.content !== originalContent.value,
    );
  }
  return tab.file.content !== tab.original;
}

function tabSavedContent(tab: EditorTab) {
  if (tabKey(tab) === activeEditorKey.value) return originalContent.value;
  return tab.original;
}

function tabBuffer(tab: EditorTab) {
  if (tabKey(tab) === activeEditorKey.value) {
    return readLiveEditorValue() ?? activeFile.value?.content ?? tab.file.content;
  }
  return tab.file.content;
}

function userHoldsUnsavedEdits(tab: EditorTab, diskContent: string) {
  if (!tab.userEdited) return false;
  const saved = tabSavedContent(tab);
  const buffer = tabBuffer(tab);
  return buffer !== saved && buffer !== diskContent;
}

function clearEditorTabs() {
  editorTabs.value = [];
  activeEditorKey.value = "";
  activeFile.value = null;
  originalContent.value = "";
  if (ownsEditorStatus()) editorStatus.syncActive(null, null);
}

function renameEditorTab(workspaceId: string, from: string, to: string) {
  const tab = findEditorTab(workspaceId, from);
  if (!tab) return;
  tab.path = to;
  tab.file = { ...tab.file, path: to };
  editorStatus.renameOverride(editorTabKey(workspaceId, from), editorTabKey(workspaceId, to));
  if (activeEditorKey.value === editorTabKey(workspaceId, from)) {
    activeEditorKey.value = editorTabKey(workspaceId, to);
  }
  if (
    activeFile.value?.workspaceId === workspaceId &&
    activeFile.value.path === from
  ) {
    activeFile.value = { ...activeFile.value, path: to };
  }
}

function dirtyEditorTabs() {
  flushActiveEditorTab();
  return editorTabs.value.filter((tab) => isEditorTabDirty(tab));
}

function activeEditorTab() {
  return editorTabs.value.find((tab) => tabKey(tab) === activeEditorKey.value) ?? null;
}

function tabWorkspace(tab: EditorTab) {
  return workspaceById(tab.workspaceId);
}

function tabFullPath(tab: EditorTab) {
  const workspace = tabWorkspace(tab);
  return workspace ? joinWorkPath(workspace.workPath, tab.path) : tab.path;
}

function editorModelUri(workspaceId: string, path: string) {
  return monaco.Uri.parse(`/${workspaceId}/${path}`);
}

function adoptEditorModel(workspaceId: string, path: string, content: string) {
  const model = monaco.editor.getModel(editorModelUri(workspaceId, path));
  if (!model || model.getValue() === content) return;
  // 正在显示这个模型时，setValue 会把光标和滚动位置打回开头，先存后还原。
  const editor = codeEditor.value;
  const viewState = editor && editor.getModel() === model ? editor.saveViewState() : null;
  model.setValue(content);
  if (viewState && editor) editor.restoreViewState(viewState);
}

function discardEditorChanges(tab: EditorTab) {
  if (isVirtualTab(tab)) return;
  const saved = tab.original;
  tab.userEdited = false;
  tab.file = { ...tab.file, content: saved };
  if (tabKey(tab) === activeEditorKey.value) {
    activeFile.value = tab.file;
    originalContent.value = saved;
  }
  adoptEditorModel(tab.workspaceId, tab.path, saved);
}

async function confirmCloseTab(tab: EditorTab) {
  if (!isEditorTabDirty(tab)) return true;
  const action = await askUnsaved(
    t("workbench.unsavedSaveOne", { name: fileNameOf(tab.path) }),
  );
  if (action === "cancel") return false;
  if (action === "save") return saveTab(tab);
  discardEditorChanges(tab);
  return true;
}

async function confirmLeaveDirtyEditors() {
  if (terminalTabs.value.some((item) => item.busy)) {
    if (!(await confirmDialog(t("workbench.terminalBusyLeave"), { type: "warning" }))) return false;
  }
  return confirmDirtyEditorTabs();
}

async function confirmDirtyEditorTabs() {
  const dirtyTabs = dirtyEditorTabs();
  if (!dirtyTabs.length) return true;
  if (dirtyTabs.length === 1) return confirmCloseTab(dirtyTabs[0]);
  const action = await askUnsaved(
    t("workbench.unsavedSaveMany", { count: dirtyTabs.length }),
    t("dialog.unsavedTitle"),
  );
  if (action === "cancel") return false;
  if (action === "discard") {
    for (const tab of dirtyTabs) discardEditorChanges(tab);
    return true;
  }
  for (const tab of dirtyTabs) {
    if (!(await saveTab(tab))) return false;
  }
  return true;
}

function removeEditorTab(tab: EditorTab, options: { hideCanvas?: boolean } = {}) {
  // 只有用户亲手关 Canvas 标签（×、右键「关闭」）才记成隐藏；
  // 实例被关掉、离开这个需求时只从界面上拿掉，不改数据库
  if (tab.canvas && options.hideCanvas) {
    void canvas.setVisible(tab.canvas.sessionId, tab.canvas.instanceId, false).catch(() => undefined);
  }
  if (tab.device && isSingle.value && activeView.value === WORKBENCH_VIEW.device) {
    workbenchView.setView(WORKBENCH_VIEW.editor);
  }
  const index = editorTabs.value.findIndex((item) => item === tab);
  editorTabs.value = editorTabs.value.filter((item) => item !== tab);
  if (activeEditorKey.value !== tabKey(tab)) return;
  const next =
    editorTabs.value[index] ??
    editorTabs.value[index - 1] ??
    editorTabs.value.at(-1);
  if (next) activateEditorTab(next);
  else {
    activeEditorKey.value = "";
    activeFile.value = null;
    originalContent.value = "";
  }
}

// ---------- Canvas 标签（方案 §5.7）----------
// Canvas 标签跟需求走：这个需求下各对话里可见的实例都留在「打开的页面」那一排，
// 切对话不换出。关标签才改 visible。
const canvasOn = computed(() => isCanvasEnabled(store.data?.settings));
const canvasViewId = `workbench-${crypto.randomUUID()}`;
const activeCanvas = computed(
  () => editorTabs.value.find((tab) => tabKey(tab) === activeEditorKey.value)?.canvas ?? null,
);
const activeBrowser = computed(
  () => editorTabs.value.find((tab) => tabKey(tab) === activeEditorKey.value)?.browser ?? null,
);
const activeDeviceTab = computed(() => {
  const tab = editorTabs.value.find((item) => tabKey(item) === activeEditorKey.value);
  return tab?.device ? tab : null;
});
const activeDevice = computed(
  () => activeDeviceTab.value !== null
    || (isSingle.value && activeView.value === WORKBENCH_VIEW.device),
);
const browserTabs = computed(() => editorTabs.value.flatMap((tab) => (tab.browser ? [tab.browser] : [])));
const browserTabUrls = computed(() =>
  editorTabs.value.flatMap((tab) => (tab.browser?.url ? [tab.browser.url] : [])),
);

function makeBrowserTab(url = ""): EditorTab {
  const id = crypto.randomUUID();
  const path = `browser://${id}`;
  return {
    workspaceId: "",
    path,
    pinned: true,
    file: { workspaceId: "", path, content: "", language: "plaintext", size: 0, readOnly: true },
    original: "",
    detectedLanguage: "plaintext",
    browser: { id, url },
  };
}

function openBrowserTab(url = "") {
  addTabMenu.value = null;
  const existing = url
    ? editorTabs.value.find((tab) => tab.browser?.url === url)
    : undefined;
  const tab = existing ?? makeBrowserTab(url);
  if (!existing) editorTabs.value = [...editorTabs.value, tab];
  activateEditorTab(tab);
  if (url && tab.browser) {
    browserRequestTarget.value = tab.browser.id;
    workbenchBrowserRequest.value = `${Date.now()}\n${url}`;
  }
}

function makeDeviceTab(): EditorTab {
  return {
    workspaceId: "",
    path: "device://list",
    pinned: true,
    file: { workspaceId: "", path: "device://list", content: "", language: "plaintext", size: 0, readOnly: true },
    original: "",
    detectedLanguage: "plaintext",
    device: "list",
  };
}

function openDeviceTab() {
  addTabMenu.value = null;
  const existing = editorTabs.value.find((tab) => tab.device === "list");
  const tab = existing ?? makeDeviceTab();
  if (!existing) editorTabs.value = [...editorTabs.value, tab];
  activateEditorTab(tab);
  if (isSingle.value) workbenchView.setView(WORKBENCH_VIEW.device);
}

function closeActiveDeviceTab() {
  const tab = activeDeviceTab.value;
  if (tab) closeEditorTab(tab);
}

function onDeviceFloat(device: { id: string; name: string; platform: "ios" | "android" }) {
  closeActiveDeviceTab();
  void nextTick(() => floatDevice(device));
}

watch(() => deviceFloat.pendingDock, () => {
  const here = props.preview ? route.path === "/preview" : route.path === `/projects/${projectId.value}`;
  if (!here) return;
  const device = takeDockedDevice();
  if (!device) return;
  openDeviceScreen(device);
}, { flush: "post" });

function openDeviceScreen(device: { id: string; name: string; platform?: DevicePlatform }) {
  const path = `device://${device.id}`;
  const existing = editorTabs.value.find((tab) => tab.path === path);
  const opened = { id: device.id, name: device.name, platform: devicePlatformOf(device) };
  const tab = existing ?? {
    workspaceId: "",
    path,
    pinned: true,
    file: { workspaceId: "", path, content: "", language: "plaintext", size: 0, readOnly: true },
    original: "",
    detectedLanguage: "plaintext",
    device: opened,
  };
  if (existing && typeof existing.device === "object") existing.device = opened;
  if (!existing) editorTabs.value = [...editorTabs.value, tab];
  activateEditorTab(tab);
  if (isSingle.value) workbenchView.setView(WORKBENCH_VIEW.device);
}

watch(activeView, (view) => {
  if (isSingle.value && view === WORKBENCH_VIEW.device) openDeviceTab();
}, { immediate: true });

function openAddTabMenu(event: MouseEvent) {
  const target = event.currentTarget;
  if (!(target instanceof HTMLElement)) return;
  const rect = target.getBoundingClientRect();
  addTabMenu.value = { x: rect.left, y: rect.bottom + 4 };
}

function onBrowserNavigated(id: string, url: string) {
  const browser = editorTabs.value.find((tab) => tab.browser?.id === id)?.browser;
  if (!browser || !url) return;
  browser.url = url;
}

function canvasTabPath(sessionId: string, instanceId: string) {
  return `canvas://${sessionId}/${instanceId}`;
}

function makeCanvasTab(instance: CanvasInstance): EditorTab {
  const path = canvasTabPath(instance.sessionId, instance.instanceId);
  const workspaceId = activeFile.value?.workspaceId ?? editorTabs.value[0]?.workspaceId ?? "";
  return {
    workspaceId,
    path,
    pinned: true,
    file: { workspaceId, path, content: "", language: "plaintext", size: 0, readOnly: true },
    original: "",
    detectedLanguage: "plaintext",
    canvas: { sessionId: instance.sessionId, instanceId: instance.instanceId, title: instance.title },
  };
}

function requirementCanvasSessionIds() {
  if (!canvasOn.value || props.preview) return [];
  return requirementSessionIds(store.data?.sessions ?? [], projectId.value);
}

function syncCanvasTabs(focus?: { sessionId: string; instanceId: string }) {
  const sessionIds = requirementCanvasSessionIds();
  if (!sessionIds.length) {
    for (const tab of editorTabs.value.filter((item) => item.canvas)) removeEditorTab(tab);
    return;
  }
  const wanted = visibleCanvasInstances(sessionIds, canvas.isLoaded, canvas.listFor);
  const wantedPaths = new Set(wanted.map((item) => canvasTabPath(item.sessionId, item.instanceId)));
  for (const tab of editorTabs.value.filter((item) => item.canvas)) {
    const owner = tab.canvas?.sessionId ?? "";
    if (keepUnloadedCanvasTab(owner, sessionIds, canvas.isLoaded)) continue;
    if (!wantedPaths.has(tab.path)) removeEditorTab(tab);
  }
  for (const instance of wanted) {
    const path = canvasTabPath(instance.sessionId, instance.instanceId);
    const existing = editorTabs.value.find((tab) => tab.canvas && tab.path === path);
    if (existing?.canvas) {
      existing.canvas.title = instance.title;
      continue;
    }
    const tab = makeCanvasTab(instance);
    editorTabs.value = [...editorTabs.value, tab];
    if (!activeEditorKey.value) activateEditorTab(tab);
  }
  if (focus) {
    const tab = editorTabs.value.find(
      (item) => item.canvas && item.path === canvasTabPath(focus.sessionId, focus.instanceId),
    );
    if (tab) activateEditorTab(tab);
  }
}

watch(
  () => [canvasOn.value, store.activeSessionId] as const,
  async ([on, sessionId]) => {
    if (on && sessionId && !props.preview && requirementCanvasSessionIds().includes(sessionId)) {
      await canvas.refresh(sessionId);
    }
    syncCanvasTabs();
  },
  { immediate: true },
);
// 需求里其它对话的列表还没拉过时补一次，这样切走之前打开的 Canvas 不用先点回那个对话
watch(
  () => requirementCanvasSessionIds().join("\0"),
  async (key) => {
    if (!canvasOn.value || props.preview || !key) return;
    const pending = key.split("\0").filter((id) => id && !canvas.isLoaded(id));
    if (pending.length) await Promise.all(pending.map((id) => canvas.refresh(id)));
    syncCanvasTabs();
  },
  { immediate: true },
);
// 任一对话的可见 Canvas 变了（打开、关闭、改标题）都刷新这一排标签
watch(
  () => requirementCanvasSessionIds().map((id) =>
    `${id}:${canvas.isLoaded(id)}:${canvas.listFor(id).map((item) => `${item.sessionId}/${item.instanceId}:${item.visible}:${item.title}`).join(",")}`,
  ).join(";"),
  () => syncCanvasTabs(),
);
watch(
  () => canvas.showRequest?.nonce,
  () => {
    const request = canvas.showRequest;
    if (!request || props.preview) return;
    if (!canvas.shownIn(store.activeSessionId, request.sessionId, request.instanceId)) return;
    syncCanvasTabs(request);
  },
);
if (!props.preview) {
  // keep-alive 缓存的工作台不卸载：只在前台时算作能显示 Canvas 的宿主，
  // 否则后台的工作台会抢走 Canvas 的显示权，前台只剩「正在其它位置显示」
  let unregisterHost: (() => void) | null = null;
  const claimHost = () => {
    if (!unregisterHost) unregisterHost = canvas.registerHost();
  };
  const releaseHost = () => {
    unregisterHost?.();
    unregisterHost = null;
  };
  canvas.startListening();
  onActivated(claimHost);
  onDeactivated(releaseHost);
  onBeforeUnmount(releaseHost);
}

function closeActiveCanvasInstance() {
  const target = activeCanvas.value;
  if (!target) return;
  const tab = editorTabs.value.find((item) => item.canvas?.instanceId === target.instanceId && item.canvas.sessionId === target.sessionId);
  if (tab) removeEditorTab(tab);
  void canvas.close(target.sessionId, target.instanceId);
}

async function closeActiveEditorTab() {
  const tab = activeEditorTab();
  if (!tab) return;
  await closeEditorTab(tab);
}

async function closeEditorTab(tab: EditorTab, event?: Event) {
  event?.preventDefault();
  event?.stopPropagation();
  tabMenu.value = null;
  if (!(await confirmCloseTab(tab))) return false;
  removeEditorTab(tab, { hideCanvas: true });
  return true;
}

async function closeEditorTabs(tabs: EditorTab[]) {
  for (const tab of tabs) {
    if (!(await closeEditorTab(tab))) return false;
  }
  return true;
}

function closeOtherEditorTabs(tab: EditorTab) {
  return closeEditorTabs(editorTabs.value.filter((item) => item !== tab));
}

function closeEditorTabsToTheRight(tab: EditorTab) {
  const index = editorTabs.value.indexOf(tab);
  return closeEditorTabs(editorTabs.value.slice(index + 1));
}

function closeSavedEditorTabs() {
  return closeEditorTabs(
    editorTabs.value.filter((item) => !isEditorTabDirty(item)),
  );
}

function closeAllEditorTabs() {
  return closeEditorTabs([...editorTabs.value]);
}

async function saveAllOpenEditors() {
  for (const tab of [...dirtyEditorTabs()]) {
    if (!(await saveTab(tab))) return;
  }
}

let autoSaveFocusTimer = 0;
let autoSaveInFlight: Promise<void> | null = null;

function scheduleAutoSaveOnFocusLoss() {
  if (!autoSaveOnFocusLoss.value || props.preview) return;
  window.clearTimeout(autoSaveFocusTimer);
  autoSaveFocusTimer = window.setTimeout(() => {
    void runAutoSaveOnFocusLoss();
  }, 50);
}

async function runAutoSaveOnFocusLoss() {
  if (!autoSaveOnFocusLoss.value || props.preview || autoSaveInFlight) return;
  const tabs = dirtyEditorTabs().filter((tab) => !isVirtualTab(tab));
  if (!tabs.length) return;
  autoSaveInFlight = (async () => {
    for (const tab of tabs) {
      if (!(await saveTab(tab))) break;
    }
  })().finally(() => {
    autoSaveInFlight = null;
  });
  await autoSaveInFlight;
}

function onWindowFocusLoss() {
  if (document.visibilityState === "hidden" || !document.hasFocus()) {
    scheduleAutoSaveOnFocusLoss();
  }
}

function onOpenEditorAux(event: MouseEvent, tab: EditorTab) {
  if (event.button === 1) void closeEditorTab(tab, event);
}

const showOpenEditors = ref(localStorage.getItem("multara.explorer.showOpenEditors") !== "0");
const showOutlineView = ref(localStorage.getItem("multara.explorer.showOutline") !== "0");
const showTimeline = ref(localStorage.getItem("multara.explorer.showTimeline") !== "0");
const explorerViewMenu = ref<{ x: number; y: number } | null>(null);
const timelinePane = ref<{
  openFilter: (event: MouseEvent) => void;
  refresh: () => Promise<void> | void;
  togglePin: () => void;
  pinned: boolean;
} | null>(null);
const timelineUiPane = ref<{ setExpanded: (value: boolean) => void } | null>(null);
const explorerViewMenuItems = computed<ContextMenuItem[]>(() => [
  { id: "openEditors", label: t("workbench.openEditors"), checked: showOpenEditors.value },
  { id: "outline", label: t("workbench.outline"), checked: showOutlineView.value },
  { id: "timeline", label: t("workbench.timeline"), checked: showTimeline.value },
]);

function openExplorerViewMenu(event: MouseEvent) {
  explorerViewMenu.value = { x: event.clientX, y: event.clientY };
}

function toggleExplorerView(id: string) {
  const target = id === "openEditors" ? showOpenEditors : id === "outline" ? showOutlineView : showTimeline;
  target.value = !target.value;
  const key = id === "openEditors"
    ? "multara.explorer.showOpenEditors"
    : id === "outline"
      ? "multara.explorer.showOutline"
      : "multara.explorer.showTimeline";
  localStorage.setItem(key, target.value ? "1" : "0");
  explorerViewMenu.value = null;
}

function activeEditorIsGit() {
  const tab = activeEditorTab();
  return Boolean(tab && tabWorkspace(tab)?.kind === "git");
}

function openTabMenu(tab: EditorTab, event: MouseEvent) {
  event.preventDefault();
  event.stopPropagation();
  window.getSelection()?.removeAllRanges();
  tabMenu.value = { x: event.clientX, y: event.clientY, tab };
}

const tabMenuItems = computed<ContextMenuItem[]>(() => {
  const tab = tabMenu.value?.tab;
  if (!tab) return [];
  const index = editorTabs.value.indexOf(tab);
  return [
    { id: "close", label: t("common.close"), key: "Ctrl+F4" },
    {
      id: "close-others",
      label: t("workbench.closeOthers"),
      disabled: editorTabs.value.length < 2,
    },
    {
      id: "close-right",
      label: t("workbench.closeRight"),
      disabled: index < 0 || index >= editorTabs.value.length - 1,
    },
    {
      id: "close-saved",
      label: t("workbench.closeSaved"),
      key: "Ctrl+K U",
      disabled: editorTabs.value.every((item) => isEditorTabDirty(item)),
    },
    {
      id: "close-all",
      label: t("workbench.closeAll"),
      key: "Ctrl+K W",
      disabled: editorTabs.value.length === 0,
    },
    { type: "sep" },
    { id: "save", label: t("common.save"), disabled: !isEditorTabDirty(tab) },
    { id: "revert", label: t("workbench.revertFile"), disabled: !isEditorTabDirty(tab) },
    { id: "compare-saved", label: t("workbench.compareSaved"), disabled: !isEditorTabDirty(tab) },
    { id: "pin", label: t("workbench.pin"), disabled: tab.pinned },
    { id: "reveal", label: t("workbench.revealInExplorer"), disabled: Boolean(tab.device) },
    { type: "sep" },
    { id: "copy-path", label: t("workbench.copyPath"), key: "Shift+Alt+C", disabled: Boolean(tab.device) },
    { id: "copy-relative", label: t("workbench.copyRel"), key: "Ctrl+K Ctrl+Shift+C", disabled: Boolean(tab.device) },
  ];
});

function onTabMenuSelect(id: string) {
  const tab = tabMenu.value?.tab;
  tabMenu.value = null;
  if (!tab) return;
  if (id === "close") void closeEditorTab(tab);
  if (id === "close-others") void closeOtherEditorTabs(tab);
  if (id === "close-right") void closeEditorTabsToTheRight(tab);
  if (id === "close-saved") void closeSavedEditorTabs();
  if (id === "close-all") void closeAllEditorTabs();
  if (id === "copy-path") void copyText(tabFullPath(tab));
  if (id === "copy-relative") void copyText(tab.path);
  if (id === "save") void saveTab(tab);
  if (id === "revert") discardEditorChanges(tab);
  if (id === "pin") pinEditorTab(tab);
  if (id === "reveal") void revealEditorInTree(tab);
  if (id === "compare-saved") void compareTabWithSaved(tab);
}

const openEditorsMenuItems = computed<ContextMenuItem[]>(() => {
  const tab = openEditorsMenu.value?.tab;
  if (!tab) return [];
  return [
    { id: "close", label: t("common.close") },
    { id: "close-others", label: t("workbench.closeOthers"), disabled: editorTabs.value.length < 2 },
    { id: "save", label: t("common.save"), disabled: !isEditorTabDirty(tab) },
    { id: "revert", label: t("workbench.revert"), disabled: !isEditorTabDirty(tab) },
    { id: "compare-saved", label: t("workbench.compareSaved"), disabled: !isEditorTabDirty(tab) },
    { type: "sep" },
    { id: "pin", label: t("workbench.pin"), disabled: tab.pinned },
    { id: "reveal", label: t("workbench.revealInExplorer") },
    { type: "sep" },
    { id: "copy-path", label: t("workbench.copyPath") },
    { id: "copy-relative", label: t("workbench.copyRel") },
  ];
});

function openOpenEditorsMenu(tab: EditorTab, event: MouseEvent) {
  event.preventDefault();
  event.stopPropagation();
  openEditorsMenu.value = { x: event.clientX, y: event.clientY, tab };
}

function onOpenEditorsMenuSelect(id: string) {
  tabMenu.value = openEditorsMenu.value;
  openEditorsMenu.value = null;
  onTabMenuSelect(id);
}

function revealEditorInTree(tab: EditorTab) {
  leftTab.value = "files";
  void explorer.revealEntry(tab.workspaceId, tab.path, false);
}

async function compareTabWithSaved(tab: EditorTab) {
  if (isVirtualTab(tab)) return;
  flushActiveEditorTab();
  const current = isEditorTabDirty(tab)
    ? (tabKey(tab) === activeEditorKey.value && activeFile.value ? activeFile.value.content : tab.file.content)
    : tab.file.content;
  const id = `saved:${tabKey(tab)}`;
  const file: FileContent = { ...tab.file, content: current, readOnly: true };
  const gitDiff = {
    id,
    original: tab.original,
    modified: current,
    binary: false,
    label: t("workbench.savedCompareLabel", { name: fileNameOf(tab.path) }),
    short: t("workbench.savedShort"),
    icon: "diff",
  };
  const existing = editorTabs.value.find((item) => item.gitDiff?.id === id);
  if (existing) {
    existing.gitDiff = gitDiff;
    existing.file = file;
    existing.original = current;
    activateEditorTab(existing);
    return;
  }
  const next: EditorTab = {
    workspaceId: tab.workspaceId,
    path: tab.path,
    pinned: true,
    file,
    original: current,
    detectedLanguage: tab.detectedLanguage,
    gitDiff,
  };
  editorTabs.value = [...editorTabs.value, next];
  activateEditorTab(next);
}

async function restoreLocalHistoryEntry(entry: { workspaceId: string; path: string; content: string }) {
  try {
    if (props.preview) {
      const tab = findEditorTab(entry.workspaceId, entry.path);
      if (tab) {
        tab.file = { ...tab.file, content: entry.content };
        tab.userEdited = true;
        if (tabKey(tab) === activeEditorKey.value) activeFile.value = tab.file;
        adoptEditorModel(entry.workspaceId, entry.path, entry.content);
      }
      return;
    }
    await backend.writeWorkspaceFile(entry.workspaceId, entry.path, entry.content);
    await openEditorFile(entry.workspaceId, entry.path, { pin: true, force: true });
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  }
}

function revealActiveExplorerFile() {
  const file = openedFileTarget();
  if (!file) return;
  leftTab.value = "files";
  void explorer.revealEntry(file.workspaceId, file.path, false);
}

function treeNameParts(entry: ExplorerRow) {
  return highlightName(entry.name, entry.matches);
}

function toggleOutlineFollow() {
  outlineFollowCursor.value = !outlineFollowCursor.value;
  localStorage.setItem("multara.explorer.outlineFollow", outlineFollowCursor.value ? "1" : "0");
}

const quickOpenVisible = ref(false);
const quickOpenFiles = shallowRef<QuickOpenFile[]>([]);
const quickOpenLoading = ref(false);
const quickOpenSeed = ref("");

async function openQuickOpen(query = "") {
  quickOpenSeed.value = query;
  quickOpenVisible.value = true;
  quickOpenLoading.value = true;
  const files: QuickOpenFile[] = [];
  const multiple = workspaces.value.length > 1;
  for (const workspace of workspaces.value) {
    let entries: FileEntry[] = [];
    try {
      entries = await backend.listQuickOpenFiles(workspace.id);
    } catch {
      continue;
    }
    for (const entry of entries) {
      if (entry.isDirectory) continue;
      const path = entry.path.replaceAll("\\", "/");
      const slash = path.lastIndexOf("/");
      files.push({
        workspaceId: workspace.id,
        path,
        label: slash >= 0 ? path.slice(slash + 1) : path,
        detail: workspaceFileLabel(workspace.name, slash >= 0 ? path.slice(0, slash) : "", multiple),
      });
    }
  }
  if (!quickOpenVisible.value) return;
  quickOpenFiles.value = files;
  quickOpenLoading.value = false;
}

function closeQuickOpen() {
  quickOpenVisible.value = false;
}

function openQuickOpenFile(file: QuickOpenFile, startLine?: number, endLine?: number) {
  quickOpenVisible.value = false;
  void openFileAt(file.workspaceId, file.path, startLine, endLine);
}

function handleWorkbenchShortcuts(event: KeyboardEvent) {
  const ctrl = event.ctrlKey || event.metaKey;
  if (ctrl && !event.altKey && event.code === "KeyN") {
    const typing = event.target as HTMLElement | null;
    if (typing?.closest(".chat-composer, .composer-field, .tree-inline-input, .explorer-find-input")) return;
    event.preventDefault();
    event.stopPropagation();
    startCreateInSelection(event.shiftKey);
    return;
  }
  if (ctrl && event.shiftKey && !event.altKey && event.code === "KeyE") {
    event.preventDefault();
    event.stopPropagation();
    leftTab.value = "files";
    void nextTick(focusSelectedTreeRow);
    return;
  }
  if (ctrl && !event.altKey && !event.shiftKey && event.code === "KeyP") {
    const target = event.target as HTMLElement | null;
    if (target?.closest(".chat-composer, .composer-field, textarea, [contenteditable='true']")) return;
    if (target instanceof HTMLInputElement && !target.closest(".quick-open")) return;
    event.preventDefault();
    event.stopPropagation();
    void openQuickOpen();
    return;
  }
  if (ctrl && event.shiftKey && !event.altKey && event.code === "Backquote") {
    event.preventDefault();
    createTerminal();
    return;
  }
  if (ctrl && !event.altKey && !event.shiftKey && event.code === "Backquote") {
    event.preventDefault();
    void openNewTerminalPicker(true);
    return;
  }
  // macOS 按住 Alt 时 event.key 会变成特殊字符，只能认物理键 KeyF。
  // 捕获阶段处理，避免焦点在编辑器里时被 Monaco 的 textarea 吃掉。
  if (!ctrl && event.altKey && event.shiftKey && event.code === "KeyF") {
    event.preventDefault();
    event.stopPropagation();
    const selected = selectedTree.value;
    if (selected) {
      const folder = selected.isDirectory ? selected.path : parentPathOf(selected.path);
      void findInFolder(selected.workspaceId, folder);
      return;
    }
    leftTab.value = "search";
    void nextTick(() => searchView.value?.focusSearch());
    return;
  }
  const target = event.target as HTMLElement | null;
  if (target?.closest(".chat-composer, .composer-field, input, textarea, [contenteditable='true']")) return;
  if (target?.closest(".file-tree, .explorer-folders")) {
    onExplorerKeydown(event);
  }
}

async function openNewTerminalPicker(reuse = false) {
  if (!workspaces.value.length) return;
  terminalPickReuse.value = reuse;
  if (workspaces.value.length === 1) {
    await openTerminalFor(workspaces.value[0]!, pendingTerminalProfile.value);
    return;
  }
  terminalPick.value = true;
  terminalPickQuery.value = "";
  terminalPickIndex.value = 0;
  await nextTick();
  terminalPickInput.value?.focus();
}

async function startTerminal(
  cwd: string,
  title: string,
  workspaceId: string,
  options?: { profile?: string; groupId?: string },
): Promise<TerminalTab> {
  let id = "";
  let live = true;
  let message = "";
  let profileId = options?.profile || defaultTerminalProfile.value || undefined;
  let shell = "";
  let pid = 0;
  try {
    if (remote.locked("terminal")) throw new Error(remote.lockTip("terminal"));
    const opened = await backend.terminalOpen(cwd, profileId);
    id = opened.id;
    profileId = opened.profileId;
    shell = opened.shell;
    pid = opened.pid;
  } catch (error) {
    live = false;
    id = `offline-${crypto.randomUUID()}`;
    message = error instanceof Error ? error.message : t("workbench.error.terminalStart");
  }
  if (live && !props.preview) {
    trackTerminal({ id, title, projectId: projectId.value, workspaceId });
  }
  return {
    id,
    title,
    cwd,
    workspaceId,
    live,
    pending: false,
    message,
    groupId: options?.groupId ?? id,
    profileId,
    shell,
    pid,
  };
}

async function materializeTerminal(tab: TerminalTab) {
  if (!tab.pending) {
    activeTerminalId.value = tab.id;
    terminalOpen.value = true;
    return;
  }
  const created = await startTerminal(tab.cwd, tab.title, tab.workspaceId, {
    profile: pendingTerminalProfile.value,
    groupId: tab.groupId,
  });
  pendingTerminalProfile.value = undefined;
  terminalTabs.value = terminalTabs.value.map((item) => (item.id === tab.id ? created : item));
  activeTerminalId.value = created.id;
  terminalOpen.value = true;
}

function selectTerminal(id: string) {
  const tab = terminalTabs.value.find((item) => item.id === id);
  if (!tab) return;
  if (tab.pending) {
    void materializeTerminal(tab);
    return;
  }
  activeTerminalId.value = id;
}

async function openTerminalFor(workspace: Workspace, profile?: string) {
  allowTerminalFocus();
  const reuse = terminalPickReuse.value;
  terminalPick.value = false;
  terminalPickReuse.value = false;
  terminalOpen.value = true;
  const chosen = profile ?? pendingTerminalProfile.value;
  pendingTerminalProfile.value = chosen;
  if (reuse && !chosen) {
    const existing = [...terminalTabs.value].reverse().find((tab) =>
      tab.workspaceId === workspace.id && tab.live && !tab.pending,
    );
    if (existing) {
      activeTerminalId.value = existing.id;
      void nextTick(() => terminalPanel.value?.focus());
      return;
    }
  }
  const pending = terminalTabs.value.find((tab) => tab.pending && tab.workspaceId === workspace.id);
  if (pending) {
    await materializeTerminal(pending);
    return;
  }
  const created = await startTerminal(
    workspace.workPath || workspace.sourcePath,
    workspace.name,
    workspace.id,
    { profile: chosen },
  );
  pendingTerminalProfile.value = undefined;
  terminalTabs.value = [...terminalTabs.value, created];
  activeTerminalId.value = created.id;
}

async function openIntegratedTerminal(workspace: Workspace, relativeDir: string) {
  allowTerminalFocus();
  terminalPick.value = false;
  terminalOpen.value = true;
  const cwd = joinWorkPath(workspace.workPath || workspace.sourcePath, relativeDir);
  const folder = relativeDir ? fileNameOf(relativeDir) : "";
  const title = folder ? `${workspace.name} · ${folder}` : workspace.name;
  const created = await startTerminal(cwd, title, workspace.id);
  terminalTabs.value = [...terminalTabs.value, created];
  activeTerminalId.value = created.id;
}

function createTerminal(profile?: string) {
  if (typeof profile === "string") pendingTerminalProfile.value = profile;
  void openNewTerminalPicker();
}

async function splitTerminal() {
  const active = terminalTabs.value.find((item) => item.id === activeTerminalId.value);
  terminalOpen.value = true;
  if (!active || active.pending) {
    createTerminal();
    return;
  }
  const groupId = active.groupId || active.id;
  if (!active.groupId) active.groupId = groupId;
  const created = await startTerminal(active.cwd, active.title, active.workspaceId, {
    profile: active.profileId,
    groupId,
  });
  const index = terminalTabs.value.findIndex((item) => item.id === active.id);
  const tabs = [...terminalTabs.value];
  tabs.splice(index + 1, 0, created);
  terminalTabs.value = tabs;
  activeTerminalId.value = created.id;
  void nextTick(() => terminalPanel.value?.focus());
}

function patchTerminal(id: string, patch: Partial<TerminalTab>) {
  const index = terminalTabs.value.findIndex((item) => item.id === id);
  const current = terminalTabs.value[index];
  if (!current) return;
  const keys = Object.keys(patch) as Array<keyof TerminalTab>;
  if (keys.every((key) => current[key] === patch[key])) return;
  // 每个终端数据块都会来一次 busy 补丁，只替换这一项，不重建整个数组。
  const tab = { ...current, ...patch };
  terminalTabs.value[index] = tab;
  if (!tab.live) return;
  const running = runningTerminals.value.find((item) => item.id === id);
  if (running) running.title = tab.customTitle || tab.processTitle || tab.title;
}

function setDefaultTerminalProfile(id: string) {
  defaultTerminalProfile.value = id;
  localStorage.setItem("multara.terminal.defaultProfile", id);
}

async function openTerminalPath(payload: { path: string; isDirectory: boolean; line?: number; column?: number }) {
  const located = await locateWorkspaceFiles(payload.path);
  const match = located[0];
  if (!match) return;
  if (payload.isDirectory) {
    leftTab.value = "files";
    void explorer.revealEntry(match.workspaceId, match.path, true);
    return;
  }
  await openEditorFile(match.workspaceId, match.path, {
    start: payload.line,
    end: payload.line,
    column: payload.column,
  });
}

function runActiveFileInTerminal() {
  const file = activeFile.value;
  if (!file) return;
  const workspace = workspaces.value.find((item) => item.id === file.workspaceId);
  const full = joinWorkPath(workspace?.workPath || workspace?.sourcePath || "", file.path);
  const tab = terminalTabs.value.find((item) => item.id === activeTerminalId.value);
  const quoted = /\s/.test(full)
    ? (tab?.profileId === "cmd" ? `"${full}"` : `'${full.replaceAll("'", "''")}'`)
    : full;
  void sendToActiveTerminal(`${quoted}\n`);
}

function runSelectionInTerminal() {
  const editor = codeEditor.value ?? editorWithDiff.value?.getEditor?.() ?? null;
  const model = editor?.getModel();
  const selection = editor?.getSelection();
  if (!editor || !model || !selection || selection.isEmpty()) return;
  const text = model.getValueInRange(selection);
  if (!text.trim()) return;
  void sendToActiveTerminal(text.endsWith("\n") ? text : `${text}\n`);
}

async function sendToActiveTerminal(text: string) {
  terminalOpen.value = true;
  const current = terminalTabs.value.find((item) => item.id === activeTerminalId.value);
  if (!current || current.pending || !current.live) {
    const workspace = workspaces.value.find((item) => item.id === current?.workspaceId) ?? workspaces.value[0];
    if (workspace) await openTerminalFor(workspace);
  }
  await nextTick();
  const id = activeTerminalId.value;
  if (id) terminalPanel.value?.write(id, text);
}

function reorderTerminal(fromId: string, toId: string, after: boolean) {
  const tabs = [...terminalTabs.value];
  const from = tabs.findIndex((item) => item.id === fromId);
  let to = tabs.findIndex((item) => item.id === toId);
  if (from < 0 || to < 0 || from === to) return;
  const [item] = tabs.splice(from, 1);
  if (from < to) to -= 1;
  // 指针过了目标标签中线才插入到它后面，避免来回抖动。
  tabs.splice(after ? to + 1 : to, 0, item!);
  if (tabs.every((tab, index) => tab.id === terminalTabs.value[index]?.id)) return;
  terminalTabs.value = tabs;
}

async function killTerminal(id: string) {
  const tab = terminalTabs.value.find((item) => item.id === id);
  terminalTabs.value = terminalTabs.value.filter((item) => item.id !== id);
  if (tab?.live) {
    forgetTerminal(id);
    try {
      await backend.terminalClose(id);
    } catch {
      /* 终端进程已经结束 */
    }
  }
  if (activeTerminalId.value === id) {
    activeTerminalId.value = visibleTerminalTabs.value.find((item) => !item.pending)?.id
      ?? visibleTerminalTabs.value[0]?.id
      ?? "";
  }
}

function onTerminalPickOutside(event: PointerEvent) {
  if (!terminalPick.value || terminalPickQuery.value.trim()) return;
  const root = terminalPickEl.value;
  if (root && event.target instanceof Node && root.contains(event.target)) return;
  terminalPick.value = false;
}

function workspaceOwnsCwd(cwd: string) {
  const path = cwd.replace(/\\/g, "/").replace(/\/+$/, "");
  return workspaces.value.find((workspace) => {
    const root = (workspace.workPath || workspace.sourcePath).replace(/\\/g, "/").replace(/\/+$/, "");
    return Boolean(root) && (path === root || path.startsWith(`${root}/`));
  });
}

/** 服务还在听端口、但标签不在当前底栏时，把那个终端补回来。 */
async function adoptRunningTerminals() {
  if (props.preview || !workspaces.value.length) return;
  const [open, services] = await Promise.all([
    backend.terminalListOpen().catch(() => []),
    backend.terminalServices().catch(() => []),
  ]);
  const serving = new Set(services.filter((item) => item.ports.length).map((item) => item.id));
  const known = new Set(terminalTabs.value.map((item) => item.id));
  const added: TerminalTab[] = [];
  for (const item of open) {
    if (!serving.has(item.id) || known.has(item.id) || !item.cwd) continue;
    const workspace = workspaceOwnsCwd(item.cwd);
    if (!workspace) continue;
    added.push({
      id: item.id,
      title: item.title || workspace.name,
      cwd: item.cwd,
      workspaceId: workspace.id,
      live: true,
      pending: false,
      message: "",
      groupId: item.id,
      pid: item.pid,
    });
    trackTerminal({
      id: item.id,
      title: item.title || workspace.name,
      projectId: projectId.value,
      workspaceId: workspace.id,
    });
  }
  if (!added.length) return;
  terminalTabs.value = [...terminalTabs.value, ...added];
  terminalOpen.value = true;
}

watch(
  () => workspaces.value.map((workspace) => workspace.id).join("\0"),
  () => {
    if (!workspaces.value.length) return;
    syncActiveTerminalToVisible();
    if (terminalOpen.value && !visibleTerminalTabs.value.length) terminalOpen.value = false;
    void adoptRunningTerminals();
  },
  { immediate: true },
);

watch(terminalOpen, (open) => {
  if (props.preview || !projectId.value) return;
  writeProjectTerminalOpen("workbench", projectId.value, open);
});

function syncActiveTerminalToVisible() {
  const visible = visibleTerminalTabs.value;
  if (!visible.length) return;
  if (visible.some((tab) => tab.id === activeTerminalId.value)) return;
  activeTerminalId.value = visible.find((tab) => !tab.pending)?.id ?? visible[0]?.id ?? "";
}

watch(terminalFocus, (request) => {
  if (!request || props.preview) return;
  const tab = terminalTabs.value.find((item) => item.id === request.id);
  if (!tab) return;
  if (!workspaces.value.some((workspace) => workspace.id === tab.workspaceId)) return;
  terminalOpen.value = true;
  activeTerminalId.value = tab.id;
  if (tab.pending) void materializeTerminal(tab);
});

watch(() => store.terminalReveal?.nonce, () => {
  if (props.preview) return;
  const request = store.terminalReveal;
  if (!request) return;
  const workspaceIds = new Set(workspaces.value.map((item) => item.id));
  const tab = resolveTerminalRevealTab(terminalTabs.value, workspaceIds, request);
  if (!tab) return;
  terminalOpen.value = true;
  activeTerminalId.value = tab.id;
  if (tab.pending) void materializeTerminal(tab);
});

watch(terminalPick, (open) => {
  if (open) window.addEventListener("pointerdown", onTerminalPickOutside, true);
  else {
    terminalPickReuse.value = false;
    window.removeEventListener("pointerdown", onTerminalPickOutside, true);
  }
});

function confirmTerminalPick() {
  const choice = terminalPickChoices.value[terminalPickIndex.value] ?? terminalPickChoices.value[0];
  if (choice) void openTerminalFor(choice);
}

function moveTerminalPick(delta: number) {
  const count = terminalPickChoices.value.length;
  if (!count) return;
  terminalPickIndex.value = (terminalPickIndex.value + delta + count) % count;
}

function beginTerminalResize(event: PointerEvent) {
  event.preventDefault();
  const handle = event.currentTarget instanceof HTMLElement
    ? event.currentTarget
    : event.target instanceof HTMLElement
      ? event.target
      : null;
  try {
    handle?.setPointerCapture(event.pointerId);
  } catch {
    /* 合成事件不能捕获指针 */
  }
  const startY = event.clientY;
  const start = terminalHeight.value;
  const limit = Math.max(200, (workbenchEl.value?.clientHeight ?? window.innerHeight) - 160);
  document.body.classList.add("is-resizing-row");
  const drag = createDragFrame();
  const move = (moveEvent: PointerEvent) => {
    const next = Math.min(limit, Math.max(120, start + startY - moveEvent.clientY));
    drag.schedule(() => {
      terminalHeight.value = next;
    });
  };
  const up = () => {
    drag.flush();
    localStorage.setItem("multara.panel.terminalHeight", String(terminalHeight.value));
    document.body.classList.remove("is-resizing-row");
    handle?.removeEventListener("pointermove", move);
    handle?.removeEventListener("pointerup", up);
    handle?.removeEventListener("pointercancel", up);
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", up);
  };
  handle?.addEventListener("pointermove", move);
  handle?.addEventListener("pointerup", up);
  handle?.addEventListener("pointercancel", up);
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", up);
}

async function applySearchReplace(workspaceId: string, path: string, content: string) {
  const tab = editorTabs.value.find((item) => item.workspaceId === workspaceId && item.path === path && !item.gitDiff);
  if (tab && isEditorTabDirty(tab)) return false;
  if (!props.preview) await backend.writeWorkspaceFile(workspaceId, path, content);
  if (tab) {
    tab.file = { ...tab.file, content, size: content.length };
    tab.original = content;
  }
  return true;
}

function handleEditorTabKeys(event: KeyboardEvent) {
  const target = event.target as HTMLElement | null;
  if (
    target?.closest(
      ".chat-composer, .composer-field, .ui-input, .ui-textarea, .tree-inline-input",
    )
  )
    return;
  const ctrl = event.ctrlKey || event.metaKey;
  const key = event.key.toLowerCase();
  if (tabChord) {
    window.clearTimeout(tabChordTimer);
    tabChord = false;
    if (ctrl && event.shiftKey && key === "c") {
      event.preventDefault();
      const tab = tabMenu.value?.tab ?? activeEditorTab();
      if (tab) void copyText(tab.path);
      return;
    }
    if (key === "u") {
      event.preventDefault();
      void closeSavedEditorTabs();
      return;
    }
    if (key === "w") {
      event.preventDefault();
      void closeAllEditorTabs();
      return;
    }
    return;
  }
  if (ctrl && !event.altKey && !event.shiftKey && key === "k") {
    event.preventDefault();
    tabChord = true;
    tabChordTimer = window.setTimeout(() => {
      tabChord = false;
    }, 1500);
    return;
  }
  if (
    ctrl &&
    !event.altKey &&
    !event.shiftKey &&
    (key === "w" || event.key === "F4")
  ) {
    const tab = activeEditorTab();
    if (!tab) return;
    event.preventDefault();
    void closeEditorTab(tab);
    return;
  }
  if (event.shiftKey && event.altKey && key === "c") {
    const tab = activeEditorTab();
    if (!tab) return;
    event.preventDefault();
    void copyText(tabFullPath(tab));
  }
}

function onEditorTabsWheel(event: WheelEvent) {
  const el = editorTabsEl.value;
  if (!el || Math.abs(event.deltaY) <= Math.abs(event.deltaX)) return;
  if (el.scrollWidth <= el.clientWidth) return;
  event.preventDefault();
  el.scrollLeft += event.deltaY;
}

function onSidebarTabsWheel(event: WheelEvent) {
  const el = sidebarTabsEl.value;
  if (!el || Math.abs(event.deltaY) <= Math.abs(event.deltaX)) return;
  if (el.scrollWidth <= el.clientWidth + 1) return;
  event.preventDefault();
  el.scrollLeft += event.deltaY;
  updateSidebarTabOverflow();
}

function openPdfInBrowser(workspaceId: string, path: string) {
  const workspace = workspaceById(workspaceId);
  const absolute = workspace
    ? joinWorkPath(workspace.workPath || workspace.sourcePath, path)
    : path;
  openBrowserTab(fileUrlFromPath(absolute));
}

async function openEditorFile(
  workspaceId: string,
  path: string,
  options?: {
    pin?: boolean;
    start?: number;
    end?: number;
    column?: number;
    endColumn?: number;
    force?: boolean;
    notifyIfDirty?: boolean;
    revealTree?: boolean;
    activate?: boolean;
  },
) {
  if (/\.pdf$/i.test(path)) {
    openPdfInBrowser(workspaceId, path);
    return;
  }
  const reveal = options?.start
    ? { start: options.start, end: options.end, column: options.column, endColumn: options.endColumn }
    : null;
  const existing = findEditorTab(workspaceId, path);
  if (existing) {
    if (options?.pin) existing.pinned = true;
    const isActive =
      editorTabKey(existing.workspaceId, existing.path) === activeEditorKey.value;
    const shouldReadDisk =
      !props.preview &&
      (Boolean(options?.force) ||
        Boolean(options?.notifyIfDirty) ||
        !isEditorTabDirty(existing));
    if (shouldReadDisk) {
      try {
        const file = await readOpenableFile(workspaceId, path);
        if (options?.force || !userHoldsUnsavedEdits(existing, file.content)) {
          existing.detectedLanguage = file.language;
          adoptEditorModel(workspaceId, path, file.content);
          existing.file = applyFileLanguage(file);
          existing.original = file.content;
          existing.userEdited = false;
          if (isActive) {
            activeFile.value = existing.file;
            originalContent.value = file.content;
          }
        } else if (
          options?.notifyIfDirty &&
          diskChangedUnderEdits(tabSavedContent(existing), tabBuffer(existing), file.content)
        ) {
          noteDiskChange(workspaceId, path, AGENT_DISK_CHANGE());
        }
      } catch (cause) {
        if (options?.force && cause instanceof backend.FileMissingError) {
          const empty = {
            ...(existing.file ?? activeFile.value!),
            workspaceId,
            path,
            content: "",
            size: 0,
          };
          existing.file = empty;
          existing.original = "";
          if (isActive) {
            activeFile.value = empty;
            originalContent.value = "";
          }
        }
      }
    }
    const activated = !isActive && options?.activate !== false;
    if (activated) activateEditorTab(existing);
    else if (
      options?.revealTree ||
      diffStore.missingFiles.has(`${workspaceId}\n${path}`)
    ) {
      void revealOpenedFile();
    }
    if (reveal) {
      pendingReveal.value = reveal;
      await nextTick();
      if (pendingReveal.value) {
        editorWithDiff.value?.reveal(
          pendingReveal.value.start,
          pendingReveal.value.end,
          pendingReveal.value.column,
          pendingReveal.value.endColumn,
        );
        if (codeEditor.value) {
          revealInEditor(
            codeEditor.value,
            pendingReveal.value.start,
            pendingReveal.value.end,
            pendingReveal.value.column,
            pendingReveal.value.endColumn,
          );
        }
        pendingReveal.value = null;
      }
    }
    recordComposerRecent("workbench", { path, workspaceId, isDirectory: false }, projectId.value);
    return;
  }
  error.value = "";
  try {
    const file = await readOpenableFile(workspaceId, path);
    adoptEditorModel(workspaceId, path, file.content);
    const tab: EditorTab = {
      workspaceId,
      path,
      pinned: Boolean(options?.pin),
      file: applyFileLanguage(file),
      original: file.content,
      detectedLanguage: file.language,
    };
    const preview = editorTabs.value.find((item) => !item.pinned);
    if (preview && isEditorTabDirty(preview)) preview.pinned = true;
    const replaceable = editorTabs.value.find((item) => !item.pinned);
    if (replaceable && !options?.pin) {
      editorTabs.value = editorTabs.value.map((item) =>
        item === replaceable ? tab : item,
      );
    } else {
      editorTabs.value = [...editorTabs.value, tab];
    }
    activateEditorTab(tab);
    recordComposerRecent("workbench", { path, workspaceId, isDirectory: false }, projectId.value);
    pendingReveal.value = reveal;
    await nextTick();
    if (pendingReveal.value) {
      editorWithDiff.value?.reveal(
        pendingReveal.value.start,
        pendingReveal.value.end,
        pendingReveal.value.column,
        pendingReveal.value.endColumn,
      );
      pendingReveal.value = null;
    }
  } catch (cause) {
    // 工作区外绝对路径：读盘失败直接抛出，交给 fileReveal 回落成「找不到」。
    if (!workspaceId) throw cause;
    const hasSnapshot = diffStore
      .listSnapshotFiles([workspaceId])
      .some((file) => file.filePath === path);
    if (hasSnapshot) {
      diffStore.markFileMissing(workspaceId, path);
      const ghost = applyFileLanguage({
        workspaceId,
        path,
        content: "",
        language: "plaintext",
        size: 0,
        readOnly: true,
      });
      const tab: EditorTab = {
        workspaceId,
        path,
        pinned: Boolean(options?.pin),
        file: ghost,
        original: "",
        detectedLanguage: ghost.language,
      };
      const preview = editorTabs.value.find((item) => !item.pinned);
      if (preview && isEditorTabDirty(preview)) preview.pinned = true;
      const replaceable = editorTabs.value.find((item) => !item.pinned);
      if (replaceable && !options?.pin) {
        editorTabs.value = editorTabs.value.map((item) =>
          item === replaceable ? tab : item,
        );
      } else {
        editorTabs.value = [...editorTabs.value, tab];
      }
      activateEditorTab(tab);
      return;
    }
    error.value = cause instanceof Error ? cause.message : String(cause);
  }
}

async function openFile(workspaceId: string, entry: FileEntry, pin = false) {
  if (entry.isDirectory) {
    await toggleDirectory(workspaceId, entry);
    return;
  }
  await openEditorFile(workspaceId, entry.path, { pin });
}

async function saveTab(tab: EditorTab) {
  if (isVirtualTab(tab)) return true;
  if (remote.locked("fileWrite")) {
    showToast(remote.lockTip("fileWrite"), "warning");
    return false;
  }
  flushActiveEditorTab();
  const isActive = tabKey(tab) === activeEditorKey.value;
  const file = isActive && activeFile.value ? activeFile.value : tab.file;
  if (file.readOnly) return true;
  // 写盘期间用户还会原地修改 file.content，基线必须用写入的那份文本。
  const content = file.content;
  const previous = tab.original;
  saving.value = true;
  error.value = "";
  try {
    if (!props.preview) {
      await backend.writeWorkspaceFile(tab.workspaceId, tab.path, content);
      refreshNavigationIndex();
    }
    tab.file = file;
    tab.original = content;
    tab.userEdited = file.content !== content;
    pinEditorTab(tab);
    if (isActive) originalContent.value = content;
    refreshGitViews();
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
    return false;
  } finally {
    saving.value = false;
  }
  if (previous !== content) {
    try {
      recordLocalHistory({
        workspaceId: tab.workspaceId,
        path: tab.path,
        source: t("workbench.historySaveSource"),
        content,
      });
    } catch {
      // 本地历史只是附带记录，失败不影响已经写盘成功的保存结果。
    }
  }
  return true;
}

async function saveFile() {
  const tab = activeEditorTab();
  if (!tab || !activeFile.value || activeFile.value.readOnly) return;
  flushActiveEditorTab();
  pinEditorTab(tab);
  if (!dirty.value || saving.value) return;
  await saveTab(tab);
}

async function applyDiskToOpenTab(tab: EditorTab) {
  const isActive = editorTabKey(tab.workspaceId, tab.path) === activeEditorKey.value;
  let content = "";
  let missing = false;
  try {
    const file = await readOpenableFile(tab.workspaceId, tab.path);
    content = file.content;
  } catch (cause) {
    if (!(cause instanceof backend.FileMissingError)) return;
    missing = true;
  }
  if (missing && isEditorTabDirty(tab)) {
    noteDiskChange(tab.workspaceId, tab.path, GIT_DISK_CHANGE());
    return;
  }
  if (missing) {
    // 撤回未跟踪文件后磁盘已删除；关掉标签，避免编辑器里的旧内容再被保存回去。
    editorTabs.value = editorTabs.value.filter((item) => item !== tab);
    if (isActive) {
      const next = editorTabs.value.at(-1);
      if (next) activateEditorTab(next);
      else {
        activeFile.value = null;
        originalContent.value = "";
        activeEditorKey.value = "";
      }
    }
    return;
  }
  if (isVirtualTab(tab)) return;
  if (!userHoldsUnsavedEdits(tab, content)) {
    const next = {
      ...tab.file,
      content,
      readOnly: tab.file.readOnly,
    };
    adoptEditorModel(tab.workspaceId, tab.path, content);
    tab.file = next;
    tab.original = content;
    tab.userEdited = false;
    if (isActive) {
      activeFile.value = next;
      originalContent.value = content;
    }
    return;
  }
  if (diskChangedUnderEdits(tabSavedContent(tab), tabBuffer(tab), content)) {
    noteDiskChange(tab.workspaceId, tab.path, GIT_DISK_CHANGE());
  }
}

async function reconcileOpenEditors(workspaceId: string, paths: string[]) {
  const tabs = editorTabs.value.filter((tab) => {
    if (tab.workspaceId !== workspaceId) return false;
    if (tab.canvas) return false;
    if (!paths.length) return !tab.gitDiff;
    return paths.some((path) => editorPathAffected(tab.path, path));
  });
  for (const tab of tabs) await applyDiskToOpenTab(tab);
}

async function refreshActiveFile(force = false) {
  if (!activeFile.value) return;
  const tab = findEditorTab(activeFile.value.workspaceId, activeFile.value.path);
  try {
    let file = await readOpenableFile(
      activeFile.value.workspaceId,
      activeFile.value.path,
    ).catch((cause) => {
      if (!(cause instanceof backend.FileMissingError)) throw cause;
      diffStore.markFileMissing(activeFile.value!.workspaceId, activeFile.value!.path);
      return {
        ...activeFile.value!,
        content: "",
        size: 0,
        readOnly: true,
      };
    });
    if (!force && tab && userHoldsUnsavedEdits(tab, file.content)) {
      if (diskChangedUnderEdits(tabSavedContent(tab), tabBuffer(tab), file.content)) {
        externalChangeMessage.value = AGENT_DISK_CHANGE();
        externalChangePending.value = true;
      }
      return;
    }
    const detectedLanguage = file.language;
    adoptEditorModel(file.workspaceId, file.path, file.content);
    file = applyFileLanguage(file);
    activeFile.value = file;
    originalContent.value = file.content;
    if (tab) {
      tab.detectedLanguage = detectedLanguage;
      tab.file = file;
      tab.original = file.content;
      tab.userEdited = false;
    }
    externalChangePending.value = false;
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  }
}

function onGitStatusUpdated(repositories: GitRepositoryStatus[]) {
  gitRepositories.value = repositories;
  gitEpoch.value += 1;
}

async function loadLocalHistoryDiff(workspaceId: string, path: string, localId: string) {
  const entry = localHistoryEntry(localId);
  if (!entry) throw new Error(t("workbench.error.localHistoryMissing"));
  const current = props.preview
    ? previewFileContent(path, workspaceId)
    : await backend.readWorkspaceFile(workspaceId, path).catch(() => null);
  return {
    original: entry.content,
    modified: current?.content ?? "",
    binary: false,
    language: current?.language || "plaintext",
    label: t("workbench.compareLocalHistory"),
    short: t("workbench.localHistoryShort"),
    icon: "history",
  };
}

async function openSourceControlChange(target: ScmOpenTarget, opts?: { activate?: boolean }) {
  error.value = "";
  const activate = opts?.activate !== false;
  if (scmOpensAsFile(target.group, target.status)) {
    await openEditorFile(target.workspaceId, target.path, { pin: true, force: true });
    return;
  }
  try {
    const loaded = target.group === "local" && target.localId
      ? await loadLocalHistoryDiff(target.workspaceId, target.path, target.localId)
      : await loadScmDiff(target, {
      readWorktree: async (path) => {
        if (props.preview) {
          const file = previewFileContent(path, target.workspaceId);
          return { content: file.content, language: file.language, media: file.media };
        }
        try {
          const file = await backend.readWorkspaceFile(target.workspaceId, path);
          return { content: file.content, language: file.language, media: file.media };
        } catch (cause) {
          if (cause instanceof backend.FileMissingError) return null;
          throw cause;
        }
      },
      readIndex: async (path) => {
        if (props.preview) return { content: "", binary: false };
        const file = await backend.gitIndexFile(target.workspaceId, path);
        return { content: file.content, binary: file.binary };
      },
      readRevision: async (revision, path) => {
        if (props.preview) return { content: "", binary: false };
        const file = await backend.gitRevisionFile(target.workspaceId, revision, path);
        return { content: file.content, binary: file.binary };
      },
    });
    const id = scmDiffId(target);
    const existing = editorTabs.value.find((tab) => tab.gitDiff?.id === id);
    const file: FileContent = {
      workspaceId: target.workspaceId,
      path: target.path,
      content: loaded.modified,
      language: loaded.language,
      size: loaded.modified.length,
      readOnly: true,
    };
    const source = { group: target.group, status: target.status };
    if (existing?.gitDiff) {
      existing.gitDiff = { ...existing.gitDiff, ...loaded, source };
      existing.file = file;
      existing.original = loaded.modified;
      existing.detectedLanguage = loaded.language;
      if (activate) activateEditorTab(existing);
      return;
    }
    const tab: EditorTab = {
      workspaceId: target.workspaceId,
      path: target.path,
      pinned: true,
      file,
      original: loaded.modified,
      detectedLanguage: loaded.language,
      gitDiff: { id, ...loaded, source },
    };
    editorTabs.value = [...editorTabs.value, tab];
    if (activate) activateEditorTab(tab);
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  }
}

async function reloadScmDiff(tab: EditorTab) {
  const source = tab.gitDiff?.source;
  if (!source || source.group === "commit" || source.group === "local") return;
  const change = entryGitChange(tab.workspaceId, tab.path);
  const still = source.group === "merge"
    ? Boolean(change && mergeConflictKind(change))
    : Boolean(change && change.worktreeStatus !== " " && change.worktreeStatus !== "?");
  if (!still || !change) {
    removeEditorTab(tab);
    return;
  }
  const status = source.group === "merge"
    ? `${change.indexStatus}${change.worktreeStatus}`
    : change.worktreeStatus;
  await openSourceControlChange({
    workspaceId: tab.workspaceId,
    path: tab.path,
    group: source.group,
    status,
  }, { activate: false });
}

async function stageDiffHunk(hunk: DiffHunk) {
  const tab = activeEditorTab();
  if (props.preview || !tab?.gitDiff || tab.gitDiff.source?.group !== "changes") return;
  try {
    await backend.gitStageContents(tab.workspaceId, tab.path, applyKeepHunk(tab.gitDiff.original, hunk));
    await refreshGitViews();
    await reloadScmDiff(tab);
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  }
}

async function revertDiffHunk(hunk: DiffHunk) {
  const tab = activeEditorTab();
  if (props.preview || !tab?.gitDiff || tab.gitDiff.source?.group !== "changes") return;
  try {
    await backend.writeWorkspaceFile(tab.workspaceId, tab.path, applyReversePatch(tab.gitDiff.modified, hunk));
    await refreshGitViews();
    void reconcileOpenEditors(tab.workspaceId, [tab.path]);
    await reloadScmDiff(tab);
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  }
}

async function stageDiffFile() {
  const tab = activeEditorTab();
  if (props.preview || !tab?.gitDiff || tab.gitDiff.source?.group !== "merge") return;
  try {
    const changes = gitRepositoryByWorkspace.value.get(tab.workspaceId)?.changes ?? [];
    const ok = await resolveMergeStage(changes, [tab.path], {
      ...mergeStageDialogs(),
      read: async (path) => (await backend.readWorkspaceFile(tab.workspaceId, path)).content,
      remove: (pending) => backend.gitRemoveFiles(tab.workspaceId, pending),
      stage: (pending) => backend.gitStageFiles(tab.workspaceId, pending, true),
    });
    if (!ok) return;
    await refreshGitViews();
    await reloadScmDiff(tab);
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  }
}

async function onBlameAction(action: BlameWorkbenchAction) {
  if (action.type === "open-changes" || action.type === "blame-prior") {
    const blame = action.blame;
    const file = activeFile.value;
    if (!file) return;
    const hash = action.type === "blame-prior" ? (blame.previous || "") : blame.hash;
    if (!hash) return;
    const parent = action.type === "blame-prior" ? null : (blame.previous || null);
    const short = hash.slice(0, 7);
    await openSourceControlChanges({
      workspaceId: file.workspaceId,
      title: `${short} - ${blame.subject || short}`,
      commit: hash,
      parent,
      targets: [{
        workspaceId: file.workspaceId,
        path: file.path,
        group: "commit",
        commit: hash,
        parent,
        status: "M",
      }],
    });
    return;
  }
  if (action.type === "reveal") {
    try {
      await backend.revealWorkspacePath(action.workspaceId, action.filePath);
    } catch (cause) {
      error.value = cause instanceof Error ? cause.message : String(cause);
    }
    return;
  }
  if (action.type === "remote") {
    try {
      await backend.openExternalUrl(action.url);
    } catch (cause) {
      error.value = cause instanceof Error ? cause.message : String(cause);
    }
    return;
  }
  if (action.type === "graph") {
    leftTab.value = "git";
    await nextTick();
    await sourceControlPanel.value?.revealCommit?.(action.workspaceId, action.hash);
    return;
  }
  if (action.type === "explain") {
    chatPanel.value?.insertText(action.text);
    chatPanel.value?.focus();
  }
}

/**
 * 打开更改：单个 MultiDiff tab，标题 `hash - subject`。
 * 斜体预览 tab（pinned=false）：单击打开；再开其它文件会顶替；双击 / 钉住 / 编辑后固定。
 */
async function openSourceControlChanges(payload: ScmOpenChangesPayload) {
  if (!payload.targets.length) return;
  error.value = "";
  try {
    const files = await Promise.all(
      payload.targets.map(async (target) => {
        const loaded = await loadScmDiff(target, {
          readWorktree: async (path) => {
            if (props.preview) {
              const file = previewFileContent(path, target.workspaceId);
              return { content: file.content, language: file.language, media: file.media };
            }
            try {
              const file = await backend.readWorkspaceFile(target.workspaceId, path);
              return { content: file.content, language: file.language, media: file.media };
            } catch (cause) {
              if (cause instanceof backend.FileMissingError) return null;
              throw cause;
            }
          },
          readIndex: async (path) => {
            if (props.preview) return { content: "", binary: false };
            const file = await backend.gitIndexFile(target.workspaceId, path);
            return { content: file.content, binary: file.binary };
          },
          readRevision: async (revision, path) => {
            if (props.preview) return { content: "", binary: false };
            const file = await backend.gitRevisionFile(target.workspaceId, revision, path);
            return { content: file.content, binary: file.binary };
          },
        });
        return {
          path: target.path,
          status: target.status || "M",
          original: loaded.original,
          modified: loaded.modified,
          language: loaded.language,
          binary: loaded.binary,
        } satisfies CommitDiffFile;
      }),
    );
    const id = `${payload.workspaceId}:commit-multi:${payload.commit}`;
    const first = files[0];
    const existing = editorTabs.value.find((tab) => tab.gitDiff?.id === id);
    const file: FileContent = {
      workspaceId: payload.workspaceId,
      path: first?.path ?? payload.commit,
      content: first?.modified ?? "",
      language: first?.language || "plaintext",
      size: first?.modified.length ?? 0,
      readOnly: true,
    };
    const gitDiff = {
      id,
      original: first?.original ?? "",
      modified: first?.modified ?? "",
      binary: false,
      label: payload.title,
      short: "",
      tabName: payload.title,
      commitFiles: files,
    };
    if (existing?.gitDiff) {
      existing.gitDiff = gitDiff;
      existing.file = file;
      existing.original = file.content;
      existing.detectedLanguage = file.language;
      activateEditorTab(existing);
      return;
    }
    const tab: EditorTab = {
      workspaceId: payload.workspaceId,
      path: file.path,
      pinned: false,
      file,
      original: file.content,
      detectedLanguage: file.language,
      gitDiff,
    };
    const dirtyPreview = editorTabs.value.find((item) => !item.pinned);
    if (dirtyPreview && isEditorTabDirty(dirtyPreview)) dirtyPreview.pinned = true;
    const replaceable = editorTabs.value.find((item) => !item.pinned);
    if (replaceable) {
      editorTabs.value = editorTabs.value.map((item) => (item === replaceable ? tab : item));
    } else {
      editorTabs.value = [...editorTabs.value, tab];
    }
    activateEditorTab(tab);
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  }
}

const draggingTreeKey = ref("");

function attachWorkspacePath(item: {
  workspaceId: string;
  path: string;
  isDirectory?: boolean;
}) {
  if (props.preview) {
    chatPanel.value?.attachWorkspaceFile(item);
    return;
  }
  void store.addWorkspaceFileContext(item.workspaceId, item.path, {
    isDirectory: item.isDirectory,
  });
}

let treeScrollSpeed = 0;
let treeScrollFrame = 0;

/** 拖动时指针靠近文件树上 / 下边缘就自动滚动，离边缘越近越快。 */
function updateTreeAutoScroll(clientY: number) {
  const scroller = fileTreeEl.value;
  if (!scroller) return;
  const rect = scroller.getBoundingClientRect();
  const edge = 36;
  if (clientY < rect.top + edge) treeScrollSpeed = -Math.ceil(((rect.top + edge - clientY) / edge) * 14);
  else if (clientY > rect.bottom - edge) treeScrollSpeed = Math.ceil(((clientY - (rect.bottom - edge)) / edge) * 14);
  else treeScrollSpeed = 0;
  treeScrollSpeed = Math.max(-28, Math.min(28, treeScrollSpeed));
  if (treeScrollSpeed && !treeScrollFrame) {
    const step = () => {
      if (!treeScrollSpeed || !fileTreeEl.value) {
        treeScrollFrame = 0;
        return;
      }
      fileTreeEl.value.scrollTop += treeScrollSpeed;
      treeScrollFrame = requestAnimationFrame(step);
    };
    treeScrollFrame = requestAnimationFrame(step);
  }
}

function stopTreeAutoScroll() {
  treeScrollSpeed = 0;
  if (treeScrollFrame) cancelAnimationFrame(treeScrollFrame);
  treeScrollFrame = 0;
}

let suppressWorkspaceClick = false;

function onWorkspacePointerDown(workspace: { id: string; name: string }, event: PointerEvent) {
  if (event.button === 2) {
    event.preventDefault();
    return;
  }
  if (treeEdit.value) return;
  const item = treeItem(workspace.id, "", true);
  beginWorkspaceFilePointerDrag(
    event,
    { workspaceId: workspace.id, path: "", isDirectory: true },
    {
      label: explorer.isSelected(item.key) && explorer.selectedItems.value.length > 1
        ? t("workbench.selectedItems", { count: explorer.selectedItems.value.length })
        : workspace.name,
      onStart: () => {
        suppressWorkspaceClick = true;
        draggingTreeKey.value = treeKey(workspace.id, "");
        explorer.startDrag(item);
      },
      onMove: (moveEvent) => {
        explorer.updateDragOver(treeItemFromPoint(moveEvent.clientX, moveEvent.clientY), isCopyDrag(moveEvent, explorer.isMac));
        updateTreeAutoScroll(moveEvent.clientY);
      },
      onCancel: () => {
        stopTreeAutoScroll();
        draggingTreeKey.value = "";
        explorer.endDrag();
      },
      onDrop: (payload, zone, dropEvent) => {
        stopTreeAutoScroll();
        requestAnimationFrame(() => {
          draggingTreeKey.value = "";
        });
        void finishTreeDrag(payload, zone, dropEvent);
      },
    },
  );
}

function onWorkspaceHeadClick(workspaceId: string, event: MouseEvent) {
  if (suppressWorkspaceClick) {
    suppressWorkspaceClick = false;
    return;
  }
  if (explorer.clickSelect(treeItem(workspaceId, "", true), event)) toggleWorkspace(workspaceId);
}

function onTreePointerDown(
  workspaceId: string,
  entry: FileEntry,
  event: PointerEvent,
) {
  // 右键会把焦点落到行上，浏览器按布局位置滚动，粘性文件夹会被甩出视野。
  if (event.button === 2) {
    event.preventDefault();
    return;
  }
  if (treeEdit.value) return;
  const item = treeItem(workspaceId, entry.path, entry.isDirectory);
  beginWorkspaceFilePointerDrag(
    event,
    { workspaceId, path: entry.path, isDirectory: entry.isDirectory },
    {
      label: explorer.isSelected(item.key) && explorer.selectedItems.value.length > 1
        ? t("workbench.selectedItems", { count: explorer.selectedItems.value.length })
        : entry.name,
      onStart: () => {
        draggingTreeKey.value = treeKey(workspaceId, entry.path);
        explorer.startDrag(item);
      },
      onMove: (moveEvent) => {
        explorer.updateDragOver(treeItemFromPoint(moveEvent.clientX, moveEvent.clientY), isCopyDrag(moveEvent, explorer.isMac));
        updateTreeAutoScroll(moveEvent.clientY);
      },
      onCancel: () => {
        stopTreeAutoScroll();
        draggingTreeKey.value = "";
        explorer.endDrag();
      },
      onDrop: (payload, zone, dropEvent) => {
        stopTreeAutoScroll();
        requestAnimationFrame(() => {
          draggingTreeKey.value = "";
        });
        void finishTreeDrag(payload, zone, dropEvent);
      },
    },
  );
}

async function finishTreeDrag(
  payload: { workspaceId: string; path: string; isDirectory?: boolean },
  zone: string | null,
  event: PointerEvent | null,
) {
  const copy = event ? isCopyDrag(event, explorer.isMac) : false;
  if (zone === "composer") {
    const sources = distinctParents(explorer.dragSources.value.length
      ? explorer.dragSources.value
      : [treeItem(payload.workspaceId, payload.path, Boolean(payload.isDirectory))]);
    explorer.endDrag();
    for (const item of sources) attachWorkspacePath(item);
    return;
  }
  if (zone === "terminal") {
    insertPathInTerminal(payload.workspaceId, payload.path);
    explorer.endDrag();
    return;
  }
  const target = event ? treeItemFromPoint(event.clientX, event.clientY) : null;
  if (target && (zone === "explorer" || target.path !== payload.path || target.workspaceId !== payload.workspaceId)) {
    await explorer.dropOnTarget(target, copy);
    return;
  }
  if (zone === "workbench" || zone === "editor") {
    const sources = explorer.dragSources.value.length ? explorer.dragSources.value : [treeItem(payload.workspaceId, payload.path, Boolean(payload.isDirectory))];
    explorer.endDrag();
    for (const item of sources) {
      if (!item.isDirectory && item.path) void openEditorFile(item.workspaceId, item.path, { pin: true });
    }
    return;
  }
  if (zone === "explorer" && !target) {
    // 拖到文件树空白处：移动 / 复制到被拖项所在工作区的根目录。
    await explorer.dropOnTarget(treeItem(payload.workspaceId, "", true), copy);
    return;
  }
  explorer.endDrag();
  if (zone) store.reportComposerNotice(t("workbench.composerDropHint"), "", store.activeSessionId);
}

function insertPathInTerminal(workspaceId: string, path: string) {
  const tab = terminalTabs.value.find((item) => item.id === activeTerminalId.value);
  if (!tab?.live) {
    store.reportComposerNotice(t("workbench.openTerminalFirst"), "", store.activeSessionId);
    return;
  }
  const workspace = workspaceById(workspaceId);
  const full = workspace ? joinWorkPath(workspace.workPath || workspace.sourcePath, path) : path;
  const quoted = /\s/.test(full) ? `"${full}"` : full;
  void backend.terminalWrite(tab.id, quoted);
}

function onExplorerKeydown(event: KeyboardEvent, workspaceId?: string, entry?: FileEntry) {
  if (event.isComposing) return;
  const target = event.target as HTMLElement | null;
  if (target?.closest(".tree-inline-input, .explorer-find-input")) return;
  if (event.key === "ContextMenu" || (event.shiftKey && !event.ctrlKey && !event.metaKey && !event.altKey && event.key === "F10")) {
    // 键盘唤起右键菜单：菜单锚在当前行左下，而不是鼠标位置。
    const anchor = event.currentTarget instanceof HTMLElement ? event.currentTarget.getBoundingClientRect() : null;
    const focused = explorer.focusedItem.value;
    const menuWorkspace = workspaceId ?? focused?.workspaceId;
    if (anchor && menuWorkspace) {
      const menuEntry = entry ?? (focused?.path ? fileEntryFromItem(focused) : null);
      openTreeMenu(menuWorkspace, menuEntry, {
        clientX: anchor.left + 24,
        clientY: anchor.bottom,
        preventDefault: () => event.preventDefault(),
        stopPropagation: () => event.stopPropagation(),
      } as MouseEvent);
    }
    return;
  }
  const result = explorerKey(event, { isMac: isMacOS, chordK: explorerChordK });
  if (result?.action === "chord-k") {
    event.preventDefault();
    event.stopPropagation();
    explorerChordK = true;
    window.clearTimeout(explorerChordTimer);
    explorerChordTimer = window.setTimeout(() => {
      explorerChordK = false;
    }, 800);
    return;
  }
  if (explorerChordK && result) explorerChordK = false;
  if (!result) {
    if (event.key.length === 1 && !event.ctrlKey && !event.metaKey && !event.altKey) {
      event.preventDefault();
      event.stopPropagation();
      const item = explorer.typeAhead(event.key);
      if (item) void focusExplorerItem(item);
    }
    return;
  }
  event.preventDefault();
  event.stopPropagation();
  void runExplorerKey(result, workspaceId, entry);
}

async function runExplorerKey(result: ExplorerKeyResult, workspaceId?: string, entry?: FileEntry) {
  const item = entry && workspaceId
    ? treeItem(workspaceId, entry.path, entry.isDirectory)
    : explorer.focusedItem.value;
  const row = item?.path ? explorerRowOf(item.workspaceId, item.path) : null;
  const targets = item ? explorer.actionItems(item) : explorer.actionItems();

  if (result.action === "find") {
    explorer.findOpen.value = true;
    await nextTick();
    fileTreeEl.value?.parentElement?.querySelector<HTMLInputElement>(".explorer-find-input")?.focus();
    return;
  }
  if (result.action === "find-in-folder") {
    if (!item?.isDirectory && item?.path) return;
    const workspaceId = item?.workspaceId ?? lastExplorerWorkspaceId.value ?? workspaces.value[0]?.id;
    if (!workspaceId) return;
    findInFolder(workspaceId, item?.isDirectory ? item.path : "");
    return;
  }
  if (result.action === "new-file" || result.action === "new-folder") {
    startCreateInSelection(result.action === "new-folder");
    return;
  }
  if (result.action === "compare-saved") {
    if (item) await compareWithSaved(item);
    return;
  }
  if (result.action === "scroll-up" || result.action === "scroll-down") {
    const scroller = fileTreeEl.value;
    if (!scroller) return;
    const step = result.action === "scroll-down" ? EXPLORER_SCROLL_STEP : -EXPLORER_SCROLL_STEP;
    scroller.scrollTop += step;
    return;
  }
  if (result.action === "undo") {
    await explorer.undo();
    return;
  }
  if (result.action === "redo") {
    await explorer.redo();
    return;
  }
  if (result.action === "select-all") {
    explorer.selectAllVisible();
    return;
  }
  if (result.action === "collapse-all") {
    collapseExplorer();
    return;
  }
  if (result.action === "paste") {
    await explorer.paste(item ?? null);
    return;
  }
  if (result.action === "cancel-cut") {
    if (explorer.cancelCut()) return;
    if (explorer.findOpen.value) {
      explorer.closeFind();
      return;
    }
    clearTreeSelection();
    return;
  }

  if (result.action === "focus-next" || result.action === "focus-previous") {
    const next = explorer.moveFocusOnly(result.action === "focus-next" ? "next" : "previous");
    if (next) void focusExplorerItem(next);
    return;
  }
  if (result.action === "toggle-select") {
    const toggled = explorer.toggleFocused();
    if (toggled) void focusExplorerItem(toggled);
    return;
  }

  const move: Record<string, "next" | "previous" | "first" | "last" | "pageDown" | "pageUp"> = {
    next: "next",
    previous: "previous",
    first: "first",
    last: "last",
    "page-down": "pageDown",
    "page-up": "pageUp",
  };
  if (move[result.action]) {
    const compact = item && !result.extend && (result.action === "first" || result.action === "last")
      ? stepCompact(item, result.action === "first" ? "first" : "last")
      : null;
    if (compact) {
      explorer.select(compact);
      void focusExplorerItem(compact);
      return;
    }
    const next = explorer.moveSelection(move[result.action], Boolean(result.extend));
    if (next) void focusExplorerItem(next);
    return;
  }
  if (!item) return;

  if (result.action === "left") {
    const previous = stepCompact(item, -1);
    if (previous) {
      explorer.select(previous);
      void focusExplorerItem(previous);
      return;
    }
    const expanded = Boolean(row?.expanded || (item.isDirectory && expandedDirectories.value.has(item.key)));
    if (item.path && (item.isDirectory || row?.expandable) && expanded) {
      if (row) await toggleExpandable(item.workspaceId, row, false);
      else collapseWorkspace(item.workspaceId);
      return;
    }
    const parent = item.path ? treeItem(item.workspaceId, parentPathOf(item.path), true) : null;
    if (parent) {
      explorer.select(parent);
      void focusExplorerItem(parent);
    }
    return;
  }
  if (result.action === "right") {
    const nextSegment = stepCompact(item, 1);
    if (nextSegment) {
      explorer.select(nextSegment);
      void focusExplorerItem(nextSegment);
      return;
    }
    if ((item.isDirectory || row?.expandable) && !(row?.expanded || expandedDirectories.value.has(item.key) || (item.path === "" && expandedWorkspaces.value.has(item.workspaceId)))) {
      if (!item.path) toggleWorkspace(item.workspaceId);
      else if (row) await toggleExpandable(item.workspaceId, row, false);
      return;
    }
    const next = explorer.moveSelection("next", false);
    if (next && next.workspaceId === item.workspaceId && (next.path === item.path || next.path.startsWith(`${item.path}/`) || !item.path)) {
      void focusExplorerItem(next);
    }
    return;
  }
  if (result.action === "rename") {
    const targetItem = item?.path
      ? item
      : (() => {
        const selected = selectedTree.value;
        if (!selected?.path) return null;
        return treeItem(selected.workspaceId, selected.path, selected.isDirectory);
      })();
    if (targetItem?.path) startRename(targetItem.workspaceId, fileEntryFromItem(targetItem));
    return;
  }
  if (result.action === "delete" || result.action === "delete-permanent") {
    await explorer.deleteItems(targets, result.action === "delete-permanent");
    return;
  }
  if (result.action === "copy-path") {
    await explorer.copyPaths(targets.length ? targets : [item], false);
    return;
  }
  if (result.action === "copy-relative") {
    await explorer.copyPaths(targets.length ? targets : [item], true);
    return;
  }
  if (result.action === "copy" || result.action === "cut") {
    await explorer.setClipboard(targets, result.action === "cut");
    return;
  }
  if (result.action === "reveal-os") {
    await backend.revealWorkspacePath(item.workspaceId, item.path || undefined).catch((cause) => {
      error.value = cause instanceof Error ? cause.message : String(cause);
    });
    return;
  }
  if (result.action === "open-side") {
    if (item.path && !item.isDirectory) onTreeOpenPinned(item.workspaceId, fileEntryFromItem(item));
    return;
  }
  if (result.action === "open" || result.action === "open-preserve-focus") {
    const opened = fileEntryFromItem(item);
    if (!item.path) toggleWorkspace(item.workspaceId);
    else await onTreeOpen(item.workspaceId, opened);
    if (result.action === "open-preserve-focus") await focusExplorerItem(item);
  }
}

function fileEntryFromItem(item: ExplorerItem): FileEntry {
  return explorerRowOf(item.workspaceId, item.path) ?? {
    name: item.name,
    path: item.path,
    isDirectory: item.isDirectory,
    depth: item.path.split("/").filter(Boolean).length,
  };
}

function onTreeClick(workspaceId: string, entry: ExplorerRow, event: MouseEvent) {
  if (treeEdit.value || draggingTreeKey.value) return;
  const item = treeItem(workspaceId, entry.path, entry.isDirectory);
  if (event.altKey && entry.expandable) {
    explorer.select(item);
    void toggleExpandable(workspaceId, entry, true);
    return;
  }
  const shouldOpen = explorer.clickSelect(item, event);
  if (!shouldOpen) return;
  if (entry.expandable) void toggleExpandable(workspaceId, entry, false);
  else void onTreeOpen(workspaceId, entry);
}

function onCompactClick(workspaceId: string, path: string, event: MouseEvent) {
  event.preventDefault();
  event.stopPropagation();
  const item = treeItem(workspaceId, path, true);
  explorer.select(item);
  void focusExplorerItem(item);
}

function onTreeKeydown(
  workspaceId: string,
  entry: FileEntry,
  event: KeyboardEvent,
) {
  onExplorerKeydown(event, workspaceId, entry);
}

function focusSelectedTreeRow() {
  const selected = selectedTree.value;
  if (!selected) return;
  const row = fileTreeEl.value?.querySelector(
    `[data-tree-key="${CSS.escape(explorerItemKey(selected.workspaceId, selected.path))}"]`,
  );
  if (row instanceof HTMLElement) row.focus({ preventScroll: true });
}

function revealCollapsedFolder(path: string) {
  void nextTick(() => {
    const scroller = fileTreeEl.value;
    const row = scroller?.querySelector(`[data-tree-path="${CSS.escape(path)}"]`);
    if (!scroller || !(row instanceof HTMLElement)) return;
    const head = scroller.querySelector(".tree-workspace-head");
    const headHeight = head?.getBoundingClientRect().height ?? 0;
    const delta = row.getBoundingClientRect().top - scroller.getBoundingClientRect().top - headHeight;
    if (delta < 0) scroller.scrollTop += delta;
  });
}

async function onTreeOpen(workspaceId: string, entry: FileEntry) {
  if (draggingTreeKey.value) return;
  selectTreeEntry(workspaceId, entry.path, entry.isDirectory);
  await openFile(workspaceId, entry);
  await nextTick();
  focusSelectedTreeRow();
}

function onTreeOpenPinned(workspaceId: string, entry: FileEntry) {
  if (entry.isDirectory) return;
  selectTreeEntry(workspaceId, entry.path, false);
  void openFile(workspaceId, entry, true);
}

function onTreeBlankClick(event: MouseEvent) {
  const target = event.target as HTMLElement | null;
  if (target?.closest(".tree-entry, .tree-workspace-head, .context-menu"))
    return;
  clearTreeSelection();
}

function onTreeBlankContextMenu(event: MouseEvent) {
  const target = event.target as HTMLElement | null;
  if (target?.closest(".tree-entry, .tree-workspace-head, .context-menu")) return;
  const workspaceId = selectedTree.value?.workspaceId ?? workspaces.value[0]?.id;
  if (!workspaceId) return;
  openTreeMenu(workspaceId, null, event);
}

function workbenchDropZone(event: DragEvent) {
  const fromTarget = event.target instanceof Element
    ? event.target
    : event.target instanceof Node
      ? event.target.parentElement
      : null;
  if (fromTarget?.closest("[data-workspace-drop=composer]")) return "composer";
  const fromPoint = document.elementFromPoint(event.clientX, event.clientY);
  return (fromPoint ?? fromTarget)?.closest("[data-workspace-drop]")?.getAttribute("data-workspace-drop") ?? null;
}

function onWorkbenchDragOver(event: DragEvent) {
  const zone = workbenchDropZone(event);
  if (zone === "composer") return;
  const types = event.dataTransfer ? Array.from(event.dataTransfer.types) : [];
  const fromTree = isWorkspaceFileDrag(event.dataTransfer);
  const hasFiles = types.includes("Files");
  if (!fromTree && !hasFiles) return;
  event.preventDefault();
  event.stopPropagation();
  const copy = isCopyDrag(event, explorer.isMac);
  if (event.dataTransfer) event.dataTransfer.dropEffect = fromTree && !copy && zone === "explorer" ? "move" : "copy";
  if (zone === "explorer") {
    explorer.updateDragOver(treeItemFromPoint(event.clientX, event.clientY), copy);
  }
}

function resolveDroppedOsFile(raw: string): { workspaceId: string; path: string } | null {
  return resolvePathInWorkspaces(raw, workspaces.value);
}

async function importOsDroppedItems(items: DroppedItem[], zone: string | null, clientX: number, clientY: number) {
  if (!items.length || !zone || zone === "composer") return;
  const target = treeItemFromPoint(clientX, clientY);
  if (zone === "explorer" && isExternalOsFolderDrop(items) && isExplorerRootDropTarget(target)) {
    osFolderDropPrompt.value = { items, target };
    return;
  }
  if (zone === "terminal" && items[0]?.nativePath) {
    const resolved = resolveDroppedOsFile(items[0].nativePath);
    if (resolved) insertPathInTerminal(resolved.workspaceId, resolved.path);
    return;
  }
  await explorer.importDropped(items, target ?? (selectedTree.value
    ? treeItem(selectedTree.value.workspaceId, selectedTree.value.path, selectedTree.value.isDirectory)
    : null));
}

async function attachDroppedFiles(event: DragEvent) {
  const fromTree = readWorkspaceFileDragData(event.dataTransfer);
  const items = collectDroppedItems(event.dataTransfer);
  if (!fromTree && !items.length) return;
  const zone = workbenchDropZone(event);
  if (zone === "composer") return;
  // 必须拦住默认行为：WebView/Monaco 会按系统编码把文件正文插进当前文档，中文会乱码。
  event.preventDefault();
  event.stopPropagation();
  const target = treeItemFromPoint(event.clientX, event.clientY);
  if (fromTree) {
    if (target) await explorer.dropOnTarget(target, isCopyDrag(event, explorer.isMac));
    else await finishTreeDrag(fromTree, zone, null);
    return;
  }
  await importOsDroppedItems(items, zone, event.clientX, event.clientY);
}

function onNativeOsDrop(event: Event) {
  const detail = (event as CustomEvent<OsDropDetail>).detail;
  const paths = detail?.paths ?? [];
  if (!paths.length) return;
  const hit = event.target instanceof Element ? event.target : null;
  const zone = hit?.closest("[data-workspace-drop]")?.getAttribute("data-workspace-drop") ?? null;
  if (!zone || zone === "composer") return;
  event.stopPropagation();
  void importNativeOsPaths(paths, zone, detail.x, detail.y);
}

async function importNativeOsPaths(paths: string[], zone: string, clientX: number, clientY: number) {
  const items: DroppedItem[] = [];
  for (const nativePath of paths) {
    let isDirectory = false;
    try {
      await backend.listExternalDirectory(nativePath);
      isDirectory = true;
    } catch {
      isDirectory = false;
    }
    items.push({
      name: nativePath.split(/[\\/]/).pop() || nativePath,
      isDirectory,
      nativePath,
    });
  }
  await importOsDroppedItems(items, zone, clientX, clientY);
}

function addTerminalSelectionToChat(payload: { text: string; startLine: number; endLine: number }) {
  const tab = terminalTabs.value.find((item) => item.id === activeTerminalId.value);
  const context = terminalSelectionContext(payload, tab, {
    workspaceId: workspaces.value[0]?.id ?? "",
    title: t("workbench.terminalTab"),
  });
  if (!context) return;
  if (props.preview) {
    chatPanel.value?.insertChip(context);
    return;
  }
  chatPanel.value?.insertChip(store.addComposerContext(context));
}

function addSelectionToChat(
  instance: Monaco.editor.IStandaloneCodeEditor,
  file: { workspaceId: string; path: string },
) {
  const model = instance.getModel();
  const selection = instance.getSelection();
  if (!model || !selection) return;
  const range = selection.isEmpty()
    ? new monaco.Range(
        selection.startLineNumber,
        1,
        selection.startLineNumber,
        model.getLineMaxColumn(selection.startLineNumber),
      )
    : selection;
  const text = model.getValueInRange(range);
  if (!text.trim()) {
    store.reportComposerNotice(t("workbench.emptyLineReference"), "", store.activeSessionId);
    return;
  }
  const oversized = isOversizedInlineSelection(text, range.startLineNumber, range.endLineNumber);
  const context = {
    id: crypto.randomUUID(),
    workspaceId: file.workspaceId,
    path: file.path,
    startLine: range.startLineNumber,
    endLine: range.endLineNumber,
    text: oversized ? "" : text,
  };
  if (props.preview) {
    chatPanel.value?.insertChip(context);
    return;
  }
  const stored = store.addComposerContext(context);
  chatPanel.value?.insertChip(stored);
}

function isAddToChatShortcut(event: KeyboardEvent) {
  if (event.repeat || event.isComposing || event.altKey || event.shiftKey) return false;
  if (!(event.metaKey || event.ctrlKey)) return false;
  return event.code === "KeyI" || event.key === "i" || event.key === "I";
}

function handleAddToChatKey(event: KeyboardEvent) {
  if (!isAddToChatShortcut(event)) return;
  const editor = codeEditor.value;
  const file = activeFile.value;
  if (!editor || !file || activeGitDiff.value) return;
  const host = editor.getDomNode();
  const target = event.target;
  const inEditor = Boolean(host && target instanceof Node && host.contains(target));
  if (!inEditor && !editor.hasTextFocus()) return;
  event.preventDefault();
  event.stopPropagation();
  addSelectionToChat(editor, file);
}

function onEditorContentChange(content: string, fromUser = false) {
  const file = activeFile.value;
  if (!file) return;
  if (file.content !== content) file.content = content;
  const tab = findEditorTab(file.workspaceId, file.path);
  if (tab && fromUser) {
    tab.userEdited = content !== tabSavedContent(tab);
  } else if (tab && !tab.userEdited) {
    tab.original = content;
    if (tabKey(tab) === activeEditorKey.value) originalContent.value = content;
  }
  syncEditorDocument();
}

function onEditorMount(editor: Monaco.editor.IStandaloneCodeEditor) {
  codeEditor.value = markRaw(editor);
  bindEditorZoom(editor, monaco);
  editor.onDidChangeCursorPosition(() => syncEditorDocument());
  // 对齐 VS Code onFocusChange：离开整块编辑器（不是点开查找框）时保存。
  editor.onDidBlurEditorWidget(() => scheduleAutoSaveOnFocusLoss());
  editor.addAction({
    id: "multara-save",
    label: t("workbench.shortcut.save"),
    keybindings: [monaco.KeyMod.CtrlCmd | monaco.KeyCode.KeyS],
    run: saveFile,
  });
  editor.addAction({
    id: "multara-add-to-chat",
    label: t("workbench.shortcut.attach"),
    keybindings: [monaco.KeyMod.CtrlCmd | monaco.KeyCode.KeyI],
    run: () => {
      if (activeFile.value) addSelectionToChat(editor, activeFile.value);
    },
  });
  layoutEditor();
  if (pendingReveal.value) {
    editorWithDiff.value?.reveal(
      pendingReveal.value.start,
      pendingReveal.value.end,
      pendingReveal.value.column,
      pendingReveal.value.endColumn,
    );
    pendingReveal.value = null;
  }
}

/* compact 下默认只读查看（手机软键盘上 Monaco 输入体验差、易误改），点「编辑」解锁；离开 compact 恢复 */
const editUnlocked = ref(false);
const editorLocked = computed(() => viewport.isCompact.value && !editUnlocked.value);
const showEditorUnlock = computed(
  () => editorLocked.value && Boolean(activeFile.value) && !activeFile.value?.readOnly && !activeGitDiff.value && !activeMedia.value,
);
function applyEditorLock() {
  codeEditor.value?.updateOptions(
    editorLockOptions(editorLocked.value, Boolean(activeFile.value?.readOnly || activeFileBeingWritten.value)),
  );
}
watch(viewport.isCompact, (compact) => {
  if (!compact) editUnlocked.value = false;
});
watch(editorLocked, applyEditorLock, { flush: "post" });
// EditorWithDiff 挂载或文件只读状态变化时会自己写 readOnly，锁住期间要盖回去
watch([codeEditor, () => activeFile.value?.readOnly, activeFileBeingWritten], () => {
  if (editorLocked.value) applyEditorLock();
}, { flush: "post" });
function unlockEditor() {
  editUnlocked.value = true;
  void nextTick(() => codeEditor.value?.focus());
}

/* compact 不渲染状态栏，编辑器状态收进工具栏「⋯」 */
const editorInfoMenu = ref<{ x: number; y: number } | null>(null);
const editorInfoItems = computed<ContextMenuItem[]>(() =>
  [
    { id: "goto", label: editorStatus.positionLabel },
    { id: "encoding", label: editorStatus.encoding },
    { id: "eol", label: editorStatus.eol },
    { id: "indent", label: editorStatus.indentText },
    { id: "language", label: editorStatus.languageLabel },
    { id: "blame", label: editorStatus.blameLabel },
  ].filter((item) => item.label),
);
function openEditorInfoMenu(event: MouseEvent) {
  const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
  editorInfoMenu.value = { x: rect.left, y: rect.bottom };
}
function onEditorInfoSelect(id: string) {
  editorInfoMenu.value = null;
  if (id === "goto") editorStatus.requestDocument({ type: "goto" });
}

// 从单视图回到多栏时，把焦点交给刚才在看的那一栏；触屏上聚焦输入框会弹出软键盘，跳过
watch(isSingle, (single, wasSingle) => {
  if (single || !wasSingle || viewport.touch.value) return;
  const focusers: Record<string, () => void> = {
    [WORKBENCH_VIEW.chat]: () => chatPanel.value?.focus(),
    [WORKBENCH_VIEW.editor]: () => codeEditor.value?.focus(),
    [WORKBENCH_VIEW.terminal]: () => terminalPanel.value?.focus(),
  };
  const focusSidebar = () => sidebarEl.value?.querySelector<HTMLElement>(".ui-button.active")?.focus();
  void nextTick(focusers[activeView.value] ?? focusSidebar);
});

function isAgentWriteResult(event: {
  sessionId: string;
  status: string;
  timelineItem: ChatMessage["timeline"][number] | null;
}) {
  const item = event.timelineItem;
  if (event.status !== "running" || item?.eventType !== "tool_result") return false;
  if (item.tool === "Edit" || item.tool === "Write" || item.tool === "Create") return true;
  const kind = itemKind(item);
  return kind === "edit" || kind === "write";
}

function resolveAgentWritePath(event: { sessionId: string; timelineItem: ChatMessage["timeline"][number] | null }) {
  const item = event.timelineItem;
  if (!item) return "";
  const direct = toolPath(item);
  if (direct) return direct;
  const sessionMessages = store.messages[event.sessionId] ?? [];
  for (const message of sessionMessages) {
    const use = message.timeline.find(
      (entry) =>
        entry.eventType === "tool_use" &&
        entry.callId &&
        entry.callId === item.callId,
    );
    if (use) {
      const path = toolPath(use);
      if (path) return path;
    }
  }
  return "";
}

function workspacePathRoots(): WorkspacePathRoot[] {
  return workspaces.value.map((workspace) => ({
    id: workspace.id,
    name: workspace.name,
    roots: [workspace.workPath, workspace.sourcePath].filter(
      (root): root is string => Boolean(root),
    ),
  }));
}

function resolveToolPath(raw: string): LocatedFile | null {
  const path = normalizeFsPath(raw);
  if (!path) return null;
  if (isAbsoluteFsPath(path)) {
    return matchLongestWorkspaceRoot(path, workspacePathRoots());
  }
  const relative = relativeToolPath(path);
  if (!relative || workspaces.value.length !== 1) return null;
  return { workspaceId: workspaces.value[0].id, path: relative };
}

function revealInEditor(
  editor: Monaco.editor.IStandaloneCodeEditor,
  start: number,
  end?: number,
  column?: number,
  endColumn?: number,
) {
  const model = editor.getModel();
  if (!model) return;
  const startLine = Math.max(1, Math.min(start, model.getLineCount()));
  const endLine = Math.max(
    startLine,
    Math.min(end ?? start, model.getLineCount()),
  );
  const range = column
    ? new monaco.Range(startLine, column, endLine, endColumn ?? column)
    : new monaco.Range(startLine, 1, endLine, model.getLineMaxColumn(endLine));
  editor.revealRangeInCenter(range);
  editor.setSelection(range);
  editor.focus();
}

async function openFileAt(
  workspaceId: string,
  path: string,
  start?: number,
  end?: number,
) {
  await openEditorFile(workspaceId, path, { start, end });
}

/** 工作区内相对路径走 workspace 读盘；空 workspaceId + 绝对路径走外部只读预览。 */
async function readOpenableFile(workspaceId: string, path: string): Promise<FileContent> {
  if (props.preview) return previewFileContent(path, workspaceId);
  if (!workspaceId) return backend.readExternalFile(path);
  return backend.readWorkspaceFile(workspaceId, path);
}

async function fileExists(workspaceId: string, path: string) {
  try {
    await backend.readWorkspaceFile(workspaceId, path);
    return true;
  } catch {
    return false;
  }
}

async function locateWorkspaceFiles(raw: string): Promise<LocatedFile[]> {
  const path = normalizeFsPath(raw);
  if (!path) return [];
  if (isAbsoluteFsPath(path)) {
    const match = matchLongestWorkspaceRoot(path, workspacePathRoots());
    return match ? [match] : [];
  }
  const relative = relativeToolPath(path);
  if (!relative) return [];
  const exact: LocatedFile[] = [];
  for (const workspace of workspaces.value) {
    if (await fileExists(workspace.id, relative)) {
      exact.push({ workspaceId: workspace.id, path: relative });
    }
  }
  if (exact.length) return exact;
  const found: LocatedFile[] = [];
  for (const workspace of workspaces.value) {
    let entries: FileEntry[] = [];
    try {
      entries = await backend.listQuickOpenFiles(workspace.id);
    } catch {
      continue;
    }
    for (const entry of entries) {
      const entryPath = entry.path.replaceAll("\\", "/");
      if (entry.isDirectory || !filePathMatchesReference(entryPath, relative)) continue;
      found.push({ workspaceId: workspace.id, path: entryPath });
    }
  }
  return found;
}

/** 明确绝对路径且不在当前工作区时，仍用只读标签预览；读盘失败则返回 false。 */
async function tryOpenExternalAbsolute(
  raw: string,
  start?: number,
  end?: number,
): Promise<boolean> {
  const path = normalizeFsPath(raw);
  if (!path || !isAbsoluteFsPath(path) || props.preview) return false;
  if (matchLongestWorkspaceRoot(path, workspacePathRoots())) return false;
  try {
    await openEditorFile("", path, { start, end });
    return true;
  } catch {
    return false;
  }
}

function choosePickedFile(choice: LocatedFile) {
  const pick = filePick.value;
  filePick.value = null;
  if (!pick) return;
  void openFileAt(choice.workspaceId, choice.path, pick.start, pick.end).then(() =>
    workbenchView.reveal(WORKBENCH_VIEW.editor),
  );
}

watch(filePick, (pick) => {
  if (!pick) return;
  void nextTick(() => filePickDialog.value?.focus());
});

watch(
  () => store.quickOpenRequest?.nonce,
  () => {
    const request = store.quickOpenRequest;
    if (!request) return;
    void openQuickOpen(request.query);
  },
);

watch(
  () => store.fileReveal?.nonce,
  async () => {
    const request = store.fileReveal;
    if (!request) return;
    const nonce = request.nonce;
    const absolute = normalizeFsPath(request.path);
    // 带了 workspaceId 但仍是绝对路径时，优先按根目录归属，避免把绝对路径当相对路径读。
    const matches = request.workspaceId && !isAbsoluteFsPath(absolute)
      ? [{ workspaceId: request.workspaceId, path: request.path }]
      : await locateWorkspaceFiles(request.path);
    if (store.fileReveal?.nonce !== nonce) return;
    if (!matches.length || matches.some((match) => !match.path)) {
      if (await tryOpenExternalAbsolute(request.path, request.startLine, request.endLine)) {
        workbenchView.reveal(WORKBENCH_VIEW.editor);
        return;
      }
      const sessionId = store.activeSessionId;
      if (sessionId && !isAbsoluteFsPath(absolute)) {
        try {
          const file = await backend.readSessionScratchFile(sessionId, request.path);
          if (store.fileReveal?.nonce !== nonce) return;
          if (await tryOpenExternalAbsolute(file.path, request.startLine, request.endLine)) {
            workbenchView.reveal(WORKBENCH_VIEW.editor);
            return;
          }
        } catch {
          // 不在这次会话目录里
        }
      }
      if (store.fileReveal?.nonce !== nonce) return;
      const shown = pathWithoutWorktreeDir(request.path);
      store.reportComposerNotice(
        t("workbench.fileNotFound", { path: shown }),
        shown,
        store.activeSessionId,
      );
      return;
    }
    if (matches.length === 1) {
      await openFileAt(
        matches[0].workspaceId,
        matches[0].path,
        request.startLine,
        request.endLine,
      );
      workbenchView.reveal(WORKBENCH_VIEW.editor);
      return;
    }
    const multiple = workspaces.value.length > 1;
    filePick.value = {
      start: request.startLine,
      end: request.endLine,
      choices: matches.map((match) => {
        const workspace = workspaces.value.find((item) => item.id === match.workspaceId);
        return {
          ...match,
          label: workspaceFileLabel(
            workspace?.name || match.workspaceId,
            match.path,
            multiple,
          ),
        };
      }),
    };
  },
);

function dismissEditorError() {
  error.value = "";
}

function layoutEditor() {
  editorWithDiff.value?.layout(true);
}

let stopThemeWatch: (() => void) | undefined;
const navigationOwner = {};
let stopNavigation: (() => void) | undefined;
/** 切需求先把文件树和聊天画出来，代码索引（拆掉旧模型、建新模型）等浏览器空闲再做。 */
const CODE_INDEX_IDLE_TIMEOUT_MS = 400;
let codeIndexSchedule = 0;
let codeIndexScheduleKind: "idle" | "timeout" | "" = "";

function cancelCodeIndexSchedule() {
  if (!codeIndexSchedule) return;
  if (codeIndexScheduleKind === "idle") cancelIdleCallback(codeIndexSchedule);
  else window.clearTimeout(codeIndexSchedule);
  codeIndexSchedule = 0;
  codeIndexScheduleKind = "";
}

function scheduleCodeIndex() {
  cancelCodeIndexSchedule();
  const roots = workspacePathRoots();
  const run = () => {
    codeIndexSchedule = 0;
    codeIndexScheduleKind = "";
    setNavigationWorkspaces(navigationOwner, roots);
  };
  if (typeof requestIdleCallback === "function") {
    codeIndexScheduleKind = "idle";
    codeIndexSchedule = requestIdleCallback(run, { timeout: CODE_INDEX_IDLE_TIMEOUT_MS });
    return;
  }
  codeIndexScheduleKind = "timeout";
  codeIndexSchedule = window.setTimeout(run, 0);
}

function startCodeNavigation() {
  if (props.preview) return;
  installCodeNavigation();
  const opener = registerWorkspaceOpener({
    owns: (editor) => editor === codeEditor.value,
    open: (target) =>
      openEditorFile(target.workspaceId, target.path, {
        start: target.startLine,
        end: target.endLine,
        column: target.startColumn,
        endColumn: target.endColumn,
      }),
  });
  const stopOpenChecker = codeIndex.registerOpenChecker((workspaceId, path) =>
    Boolean(findEditorTab(workspaceId, path)),
  );
  stopNavigation = () => {
    opener.dispose();
    stopOpenChecker();
    cancelCodeIndexSchedule();
    releaseNavigationWorkspaces(navigationOwner);
  };
}

const unsavedEditorOwner: UnsavedEditorOwner = {
  leave: confirmLeaveDirtyEditors,
  dirty: () => dirtyEditorTabs().length > 0,
  paths: () => dirtyEditorTabs().map((tab) => tab.path),
};
let stopUnsavedEditor: (() => void) | undefined;

function bindGlobalKeys() {
  window.addEventListener("keydown", handleEditorTabKeys);
  window.addEventListener("keydown", handleWorkbenchShortcuts, true);
  window.addEventListener("keydown", handleAddToChatKey, true);
}

function unbindGlobalKeys() {
  window.removeEventListener("keydown", handleEditorTabKeys);
  window.removeEventListener("keydown", handleWorkbenchShortcuts, true);
  window.removeEventListener("keydown", handleAddToChatKey, true);
}

onActivated(() => {
  workbenchLive.value = true;
  // 首次挂载也会触发 onActivated，先移除再注册，保证同一处理器只挂一次。
  unbindGlobalKeys();
  bindGlobalKeys();
  activateUnsavedEditor(unsavedEditorOwner);
  codeIndex.setPaused(projectRunning.value);
});
onDeactivated(() => {
  workbenchLive.value = false;
  unbindGlobalKeys();
});

const stopOsHover = onOsDropHover((zone, point) => {
  if (zone?.getAttribute("data-workspace-drop") !== "explorer" || !point) {
    explorer.updateDragOver(null, false);
    return;
  }
  explorer.updateDragOver(treeItemFromPoint(point.x, point.y), false);
});

let unregisterCloseSurface: (() => void) | null = null;

async function handleSurfaceCtl(payload: SurfaceCtlPayload): Promise<SurfaceCtlResult> {
  if (payload.method === "list") {
    const ids = new Set(workspaces.value.map((item) => item.id));
    return {
      ok: true,
      value: {
        tabs: editorTabs.value.map((tab) => ({
          kind: tab.device ? "device" : tab.browser ? "browser" : tab.canvas ? "canvas" : "file",
          title: editorTabName(tab),
          path: tab.path,
        })),
        browsers: browserTabUrls.value.map((url) => ({ url })),
        terminals: terminalSessions.value
          .filter((item) => ids.has(item.workspaceId))
          .map((item) => ({ id: item.id, title: item.title, cwd: item.cwd, live: item.live })),
      },
    };
  }
  if (payload.method === "open-file") {
    const path = payload.path?.trim();
    if (!path) return { ok: false, reason: "invalid", message: "缺少路径" };
    const line = payload.line ?? undefined;
    if (!isAbsoluteFsPath(path) && store.activeSessionId) {
      try {
        const file = await backend.readSessionScratchFile(store.activeSessionId, path);
        await openEditorFile("", file.path, { pin: true, start: line, end: line });
        return { ok: true, value: { path: file.path } };
      } catch {
        // 再按工作区打开
      }
    }
    const matches = await locateWorkspaceFiles(path);
    if (matches.length === 1 && matches[0].path) {
      await openFileAt(matches[0].workspaceId, matches[0].path, line, line);
      return { ok: true, value: { path: matches[0].path } };
    }
    return { ok: false, reason: "not_found", message: path };
  }
  if (payload.method === "browser-open") {
    const url = payload.url?.trim();
    if (!url) return { ok: false, reason: "invalid", message: "缺少地址" };
    openBrowserTab(url);
    return { ok: true, value: { url } };
  }
  if (payload.method === "browser-list") {
    return { ok: true, value: { browsers: browserTabUrls.value.map((url) => ({ url })) } };
  }
  if (payload.method === "browser-back" || payload.method === "browser-forward" || payload.method === "browser-reload") {
    const browserId = activeBrowser.value?.id ?? "";
    if (!browserId) return { ok: false, reason: "not_open", message: "浏览器没有打开" };
    try {
      if (payload.method === "browser-back") await backend.inboxBrowserBack(browserId);
      else if (payload.method === "browser-forward") await backend.inboxBrowserForward(browserId);
      else await backend.inboxBrowserReload(browserId);
      return { ok: true, value: { method: payload.method } };
    } catch (error) {
      return { ok: false, reason: "failed", message: error instanceof Error ? error.message : String(error) };
    }
  }
  if (payload.method.startsWith("browser")) return { ok: false, reason: "unsupported" };
  return { ok: false, reason: "unsupported" };
}

let unregisterSurface: (() => void) | null = null;

onMounted(() => {
  unregisterSurface = registerSurfaceCtl({
    priority: 1,
    matches: (sessionId) => workbenchLive.value && !props.preview && store.activeSessionId === sessionId,
    handle: handleSurfaceCtl,
  });
  unregisterCloseSurface = registerCloseSurface({
    element: () => editorAreaEl.value,
    ignore: (element) => Boolean(element.closest(".bottom-panel")),
    close: closeActiveEditorTab,
  });
  workbenchEl.value?.addEventListener(OS_DROP_EVENT, onNativeOsDrop);
  startCodeNavigation();
  editorStatus.setLanguages(listSelectableLanguages(monaco.languages.getLanguages()));
  stopThemeWatch = watchDocumentTheme((theme) => {
    editorTheme.value = monacoThemeName(theme);
  });
  stopUnsavedEditor = registerUnsavedEditor(unsavedEditorOwner);
  window.addEventListener("resize", layoutEditor);
  window.addEventListener("blur", onWindowFocusLoss);
  document.addEventListener("visibilitychange", onWindowFocusLoss);
  bindGlobalKeys();
  resizePanel("left", 0);
  resizePanel("right", 0);
  void nextTick(() => {
    editorTabsEl.value?.addEventListener("wheel", onEditorTabsWheel, {
      passive: false,
    });
    bindSidebarTabs();
    bindTreeStickyHead();
  });
  void backend.terminalProfiles().then((list) => {
    terminalProfiles.value = list;
    if (!defaultTerminalProfile.value) {
      defaultTerminalProfile.value = list.find((item) => item.isDefault)?.id ?? "";
    }
  }).catch(() => undefined);
});

onBeforeUnmount(() => {
  unregisterSurface?.();
  unregisterSurface = null;
  window.clearTimeout(autoSaveFocusTimer);
  window.removeEventListener("blur", onWindowFocusLoss);
  document.removeEventListener("visibilitychange", onWindowFocusLoss);
  unregisterCloseSurface?.();
  unregisterCloseSurface = null;
  stopOsHover();
  workbenchEl.value?.removeEventListener(OS_DROP_EVENT, onNativeOsDrop);
  gitChangeRefreshScheduler.dispose();
  diskChangeRefreshScheduler.dispose();
  window.removeEventListener("pointerdown", onTerminalPickOutside, true);
  stopUnsavedEditor?.();
  window.clearTimeout(tabChordTimer);
  stopResizing?.();
  editorTabsEl.value?.removeEventListener("wheel", onEditorTabsWheel);
  sidebarTabsEl.value?.removeEventListener("wheel", onSidebarTabsWheel);
  window.removeEventListener("resize", layoutEditor);
  unbindGlobalKeys();
  sidebarTabsObserver?.disconnect();
  sidebarTabsObserver = null;
  stickyTreeObserver?.disconnect();
  stickyTreeObserver = null;
  stopThemeWatch?.();
  stopNavigation?.();
  codeEditor.value = null;
  if (ownsEditorStatus()) editorStatus.syncActive(null, null);
});

watch(
  () =>
    [
      diffStore.diskEpoch,
      store.activeSessionId,
      workspaces.value.map((workspace) => workspace.id).join("\n"),
    ] as const,
  () => {
    void refreshPendingFileContents();
  },
  { immediate: true },
);

watch(
  () => diffStore.diskEpoch,
  (current, previous) => {
    if (props.preview || !current || current === previous) return;
    diskChangeRefreshScheduler.request();
  },
);

watch(
  () =>
    [
      route.path,
      activeFile.value?.workspaceId,
      activeFile.value?.path,
      activeFile.value?.language,
    ] as const,
  () => {
    if (!ownsEditorStatus()) return;
    const file = activeFile.value;
    editorStatus.syncActive(
      file ? editorLanguageKey(file.workspaceId, file.path) : null,
      file?.language ?? null,
    );
  },
  { immediate: true },
);

watch(
  () => editorStatus.selection,
  (sel) => {
    if (!ownsEditorStatus()) return;
    if (!sel || !activeFile.value) return;
    if (editorLanguageKey(activeFile.value.workspaceId, activeFile.value.path) !== sel.key) {
      return;
    }
    const tab = activeEditorTab();
    const language =
      sel.language === AUTO_DETECT_LANGUAGE
        ? (tab?.detectedLanguage ?? activeFile.value.language)
        : sel.language;
    setActiveLanguage(language);
    editorStatus.syncActive(sel.key, language);
  },
);

watch(
  () =>
    [
      activeFile.value?.workspaceId,
      activeFile.value?.path,
      activeFile.value?.content,
    ] as const,
  () => {
    const file = activeFile.value;
    const tab = activeEditorTab();
    if (!file || !tab || isVirtualTab(tab)) return;
    if (tab.workspaceId !== file.workspaceId || tab.path !== file.path) return;
    tab.file = file;
  },
);

async function persistDirtyEditors() {
  if (props.preview) return;
  for (const tab of dirtyEditorTabs()) {
    if (!(await saveTab(tab))) return;
  }
}

let revertSidebarTab = false;
watch(leftTab, async (next, previous) => {
  await nextTick();
  scrollActiveSidebarTabIntoView();
  updateSidebarTabOverflow();
  if (next === "files") {
    fileTreeEl.value
      ?.querySelector(".tree-entry.selected")
      ?.scrollIntoView({ block: "center" });
  }
  if (revertSidebarTab) {
    revertSidebarTab = false;
    return;
  }
  if (next !== "git") return;
  const dirtyTabs = props.preview ? [] : dirtyEditorTabs();
  if (dirtyTabs.length) {
    const prompt = dirtyTabs.length === 1
      ? t("workbench.openGitSaveOne", { name: fileNameOf(dirtyTabs[0].path) })
      : t("workbench.openGitSaveMany", { count: dirtyTabs.length });
    if (!(await confirmDialog(prompt, { type: "warning" }))) {
      revertSidebarTab = true;
      leftTab.value = previous && previous !== "git" ? previous : "files";
      return;
    }
  }
  await persistDirtyEditors();
  if (sourceControlPanel.value) await sourceControlPanel.value.refresh();
  else await refreshGitStatuses();
});

watch(dirty, (isDirty) => {
  if (ignoreDirtyPin.value || !isDirty || !activeFile.value) return;
  const tab = findEditorTab(
    activeFile.value.workspaceId,
    activeFile.value.path,
  );
  if (tab) tab.pinned = true;
});

watch(
  () => (store.data?.mergeSessions ?? [])
    .filter((item) => item.projectId === projectId.value)
    .map((item) => item.id)
    .join(","),
  (ids, previous) => {
    const before = new Set((previous ?? "").split(",").filter(Boolean));
    if (ids.split(",").some((id) => id && !before.has(id))) leftTab.value = "git";
  },
);

function showMerge(sessionId: string) {
  const merge = store.data?.mergeSessions?.find((item) => item.sessionId === sessionId);
  if (merge) void store.openMergeSession(merge.id);
  else void store.selectSession(sessionId);
  leftTab.value = "git";
}

watch(projectId, async (id, previous) => {
  if (previous && previous !== id) {
    // 路由 beforeEach 已拦过未保存离开；这里只清本实例残留（共用 keep-alive 槽时会原地换需求）。
    if (dirtyEditorTabs().length && !(await confirmDirtyEditorTabs())) return;
    clearEditorTabs();
    externalChangePending.value = false;
    workspaceRoots.value = {};
    directoryChildren.value = {};
    expandedDirectories.value = new Set();
    loadingDirectories.value = new Set();
    detachedWorkspaceIds.value = new Set();
    leftTab.value = "files";
    if (!props.preview) {
      terminalOpen.value = readProjectTerminalOpen("workbench", id);
    }
  }
}, { immediate: true });

watch(
  () => workspaces.value.map((workspace) => workspace.id).join("\0"),
  (ids, previous) => {
    if (ids !== previous) {
      expandedWorkspaces.value = new Set(workspaces.value.map((item) => item.id));
      if (!props.preview) scheduleCodeIndex();
      void loadWorkspaceRoots();
      void refreshGitStatuses();
      for (const workspace of workspaces.value) {
        void loadWorkspaceEditorSettings(workspace.id);
      }
    }
  },
  { immediate: true },
);

watch(
  () => [activeFile.value?.content, activeFile.value?.language, activeFile.value?.path] as const,
  () => syncEditorDocument(),
);

watch(
  () => editorStatus.documentAction,
  (action) => {
    if (!ownsEditorStatus() || !action || !activeFile.value) return;
    const key = editorLanguageKey(activeFile.value.workspaceId, activeFile.value.path);
    if (action.type === "indent" && action.tabSize && action.insertSpaces != null) {
      indentOverrides.value = {
        ...indentOverrides.value,
        [key]: { insertSpaces: action.insertSpaces, tabSize: action.tabSize },
      };
      codeEditor.value?.updateOptions({
        insertSpaces: action.insertSpaces,
        tabSize: action.tabSize,
      });
    }
    if (action.type === "eol" && action.eol) {
      eolOverrides.value = { ...eolOverrides.value, [key]: action.eol };
      const next = convertEol(activeFile.value.content, action.eol);
      if (next !== activeFile.value.content) {
        activeFile.value = { ...activeFile.value, content: next };
        codeEditor.value?.setValue(next);
      }
    }
    if (action.type === "goto") {
      void codeEditor.value?.getAction("editor.action.gotoLine")?.run();
    }
    if (action.type === "reveal" && action.line) {
      editorWithDiff.value?.reveal(action.line);
    }
    syncEditorDocument();
  },
);

const sessionProjectIds = computed(
  () => new Map((store.data?.sessions ?? []).map((session) => [session.id, session.projectId])),
);

function projectRunEvents() {
  return Object.values(store.runStates).filter(
    (event) => sessionProjectIds.value.get(event.sessionId) === projectId.value,
  );
}

const projectRunning = computed(() =>
  projectRunEvents().some((event) => event.status === "running"),
);

watch(
  whileWorkbenchActive(() =>
    projectRunEvents()
      .filter((event) => event.status === "running" && isAgentWriteResult(event))
      .map((event) => `${event.runId}:${event.timelineItem?.seq ?? 0}`)
      .sort()
      .join("|"),
  ),
  async (current, previous) => {
    if (props.preview || !current || current === previous) return;
    diffStore.notifyDiskChanged();
    const events = projectRunEvents().filter(isAgentWriteResult);
    const groups: LocatedFile[][] = [];
    for (const event of events) {
      const path = resolveAgentWritePath(event);
      groups.push(path ? await locateWorkspaceFiles(path) : []);
    }
    const written = groups.flat();
    if (!written.length) {
      await refreshActiveFile();
      return;
    }
    for (const file of written) {
      if (findEditorTab(file.workspaceId, file.path)) {
        await openEditorFile(file.workspaceId, file.path, {
          notifyIfDirty: true,
          activate: false,
        });
      }
    }
  },
);

// 索引暂停是全局状态，只由当前激活的工作台控制；激活时在 onActivated 里同步一次。
watch(
  whileWorkbenchActive(() => projectRunning.value),
  (running) => codeIndex.setPaused(running),
  { immediate: true },
);
onBeforeUnmount(() => {
  if (workbenchActive.value) codeIndex.setPaused(false);
});

watch(
  whileWorkbenchActive(() =>
    projectRunEvents()
      .filter((event) => ["completed", "failed", "stopped"].includes(event.status))
      .map((event) => `${event.runId}:${event.status}`)
      .sort()
      .join("|"),
  ),
  (current, previous) => {
    if (props.preview || !current || current === previous) return;
    diskChangeRefreshScheduler.request();
  },
);

defineExpose({
  insertChip: (item: EditorSelectionContext) =>
    chatPanel.value?.insertChip(item),
  insertText: (value: string) => chatPanel.value?.insertText(value),
  addPastedImage: () => chatPanel.value?.addPastedImage(),
  addAttachment: (name: string, mimeType: string) =>
    chatPanel.value?.addAttachment(name, mimeType),
  attachWorkspaceFile: (file: {
    workspaceId: string;
    path: string;
    isDirectory?: boolean;
  }) => chatPanel.value?.attachWorkspaceFile(file),
  clearComposer: () => chatPanel.value?.clearComposer(),
  focusComposer: () => chatPanel.value?.focus(),
});
</script>

<template>
  <div
    ref="workbenchEl"
    class="workbench"
    :class="workbenchClass"
    data-workspace-drop="workbench"
    :data-view="isSingle ? activeView : undefined"
    :style="workbenchStyle"
    @dragover.capture="onWorkbenchDragOver"
    @drop.capture="attachDroppedFiles"
  >
    <WorkbenchViewTabs
      v-if="isSingle"
      :model-value="activeView"
      :terminal="remote.can('terminal')"
      @update:model-value="workbenchView.setView"
    />
    <ExtensionSlot v-if="isSingle" location="workbench.tab" />
    <aside
      ref="sidebarEl"
      class="workspace-sidebar"
      :class="{ 'is-active': sidebarActive }"
      @pointerdown.capture="workbenchView.noteSidebarIntent()"
      @keydown.enter.capture="workbenchView.noteSidebarIntent()"
    >
      <div
        class="workspace-sidebar-tabs"
        :class="{ 'is-overflowing': sidebarTabsOverflow }"
      >
        <UiButton
          v-if="sidebarTabsOverflow"
          variant="ghost"
          class="sidebar-tab-arrow"
          :tip="t('workbench.sidebarPrev')"
          :disabled="leftTab === 'files'"
          @click="shiftSidebarTab(-1)"
        >
          <ChevronLeft :size="12" />
        </UiButton>
        <div ref="sidebarTabsEl" class="workspace-sidebar-tablist">
          <UiButton
            :class="{ active: leftTab === 'files' }"
            :tip="t('workbench.files')"
            :aria-pressed="leftTab === 'files'"
            @click="leftTab = 'files'"
          >
            <Codicon name="files" /><span class="sidebar-tab-label">{{ t('workbench.files') }}</span>
          </UiButton>
          <UiButton
            :class="{ active: leftTab === 'git' }"
            :tip="t('workbench.git')"
            :aria-label="gitChangeCount ? t('workbench.gitChangesAria', { count: gitChangeCount }) : t('workbench.git')"
            :aria-pressed="leftTab === 'git'"
            @click="leftTab = 'git'"
          >
            <Codicon name="source-control" /><span class="sidebar-tab-label">{{ t('workbench.git') }}</span>
            <span v-if="gitChangeCount" class="sidebar-tab-badge">{{ gitChangeCount > 99 ? "99+" : gitChangeCount }}</span>
          </UiButton>
          <UiButton
            :class="{ active: leftTab === 'search' }"
            :tip="t('workbench.search')"
            :aria-pressed="leftTab === 'search'"
            @click="leftTab = 'search'"
          >
            <Codicon name="search" /><span class="sidebar-tab-label">{{ t('workbench.search') }}</span>
          </UiButton>
        </div>
        <UiButton
          v-if="sidebarTabsOverflow"
          variant="ghost"
          class="sidebar-tab-arrow"
          :tip="t('workbench.sidebarNext')"
          :disabled="leftTab === 'search'"
          @click="shiftSidebarTab(1)"
        >
          <ChevronRight :size="12" />
        </UiButton>
      </div>
      <div class="workspace-sidebar-body">
      <SourceControlPanel
        v-show="leftTab === 'git'"
        ref="sourceControlPanel"
        :project-id="preview ? PREVIEW_PROJECT_ID : projectId"
        :workspaces="gitWorkspaces"
        :active-path="activeFile?.path ?? ''"
        :active-line="editorStatus.line"
        :active-workspace-id="activeFile?.workspaceId ?? ''"
        @merge-focus="showMerge($event.sessionId)"
        @open-change="openSourceControlChange"
        @open-changes="openSourceControlChanges"
        @open-file="(target) => openEditorFile(target.workspaceId, target.path, { pin: true })"
        @attach-file="attachWorkspacePath"
        @updated="onGitStatusUpdated"
        @worktree-changed="reconcileOpenEditors"
      />
      <SearchView
        ref="searchView"
        v-show="leftTab === 'search'"
        :workspaces="workspaces"
        :preview="preview"
        :active="leftTab === 'search'"
        :open-editors="searchOpenEditorPaths"
        :apply-replace="applySearchReplace"
        @open="(workspaceId, path, line) => openFileAt(workspaceId, path, line, line)"
      />
      <template v-if="leftTab === 'files'">
      <div v-if="loading && !hasExplorerTree()" class="tree-empty">
        {{ t("workbench.loadingTree") }}
      </div>
      <div v-else-if="!workspaces.length" class="tree-empty">
        {{ t("workbench.noWorkspaces") }}
      </div>
      <UiPaneView v-else class="explorer-pane">
        <UiPane
          v-if="showOpenEditors"
          :title="t('workbench.openEditors')"
          storage-key="multara.explorer.openEditors"
          size-key="multara.explorer.openEditorsSize"
          :default-expanded="false"
          @contextmenu="openExplorerViewMenu"
        >
          <template #actions>
            <UiButton
              variant="ghost"
              size="icon"
              :tip="t('workbench.saveAll')"
              :disabled="!dirtyEditorTabs().length"
              @click="saveAllOpenEditors"
            >
            <Codicon name="save-all" />
            </UiButton>
            <UiButton
              variant="ghost"
              size="icon"
              :tip="t('workbench.closeAll')"
              :disabled="!editorTabs.length"
              @click="closeAllEditorTabs"
            >
            <Codicon name="close-all" />
            </UiButton>
          </template>
          <p v-if="!editorTabs.length" class="ui-pane-empty">{{ t('workbench.noOpenEditors') }}</p>
          <template v-for="tab in editorTabs" :key="tabKey(tab)">
            <UiTooltip :content="editorTabTitle(tab)">
              <div
                class="ui-pane-item"
                role="button"
                tabindex="0"
                :class="{ 'is-active': activeEditorKey === tabKey(tab), 'is-preview': !tab.pinned }"
                @click="activateEditorTab(tab)"
                @keydown.enter.prevent="activateEditorTab(tab)"
                @auxclick="onOpenEditorAux($event, tab)"
                @contextmenu="openOpenEditorsMenu(tab, $event)"
              >
                <FileTypeIcon v-if="browserFileName(tab)" :name="browserFileName(tab)" />
            <DeviceIcon v-else-if="tab.device" :name="deviceTabIcon(tab.device)" :size="15" />
                <Codicon v-else-if="tab.browser" name="globe" :size="15" />
                <Codicon v-else-if="tab.gitDiff?.commitFiles?.length" name="diff-multiple" :size="15" />
                <FileTypeIcon v-else :name="fileNameOf(tab.path)" />
                <span class="ui-pane-item-label" :class="{ 'is-preview-name': !tab.pinned }">{{ editorTabName(tab) }}</span>
                <span class="ui-pane-item-trail">
                  <i v-if="isEditorTabDirty(tab)" class="ui-pane-dirty" />
                  <UiButton
                    class="ui-pane-close"
                    variant="ghost"
                    size="icon"
                    :tip="t('common.close')"
                    @click="closeEditorTab(tab, $event)"
                  >
                    <Codicon name="close" />
                  </UiButton>
                </span>
              </div>
            </UiTooltip>
          </template>
        </UiPane>
        <UiPane :title="t('workbench.folders')" fill actions-visible storage-key="multara.explorer.folders" :min-body="120" @contextmenu="openExplorerViewMenu">
          <template #actions>
          <UiButton
            variant="ghost"
            size="icon"
            :disabled="remote.locked('fileWrite')"
            :tip="remote.lockTip('fileWrite') || t('workbench.newFile')"
            @click="startCreateInSelection(false)"
          >
            <Codicon name="new-file" />
          </UiButton>
          <UiButton
            variant="ghost"
            size="icon"
            :disabled="remote.locked('fileWrite')"
            :tip="remote.lockTip('fileWrite') || t('workbench.newFolder')"
            @click="startCreateInSelection(true)"
          >
            <Codicon name="new-folder" />
          </UiButton>
          <UiButton
            variant="ghost"
            size="icon"
            :tip="t('workbench.refresh')"
            @click="refreshExplorer"
          >
            <Codicon name="refresh" />
          </UiButton>
          <UiButton
            variant="ghost"
            size="icon"
            :tip="t('workbench.collapseAll')"
            @click="collapseExplorer"
          >
            <Codicon name="collapse-all" />
          </UiButton>
          <!-- <UiButton
            variant="ghost"
            size="icon"
            :tip="t('workbench.revealActiveFile')"
            :disabled="!openedFileTarget()"
            @click="revealActiveExplorerFile"
          >
            <Codicon name="target" />
          </UiButton> -->
          <UiButton
            variant="ghost"
            size="icon"
            :tip="t('workbench.findWithShortcut', { keys: explorerKeys.find })"
            @click="explorerFindOpen = true"
          >
            <Codicon name="search" />
          </UiButton>
          <UiButton
            variant="ghost"
            size="icon"
            :tip="t('workbench.view')"
            @click="openExplorerViewMenu"
          >
            <Codicon name="more" />
          </UiButton>
          </template>
        <div class="explorer-folders" @contextmenu="onTreeBlankContextMenu">
        <div v-motion="'fade'" v-if="explorerFindOpen" class="explorer-find">
          <input
            v-model="explorerFindQuery"
            class="explorer-find-input"
            type="search"
            :placeholder="t('workbench.findPlaceholder')"
            spellcheck="false"
            @keydown.escape.stop.prevent="explorer.closeFind()"
          />
          <UiTooltip
            :content="explorerFindMode === 'filter' ? t('workbench.filterMode') : t('workbench.highlightMode')"
          >
            <button
              type="button"
              class="explorer-find-mode"
              @click="explorerFindMode = explorerFindMode === 'filter' ? 'highlight' : 'filter'"
            >
              <Codicon :name="explorerFindMode === 'filter' ? 'filter' : 'search'" />
            </button>
          </UiTooltip>
          <UiTooltip :content="t('common.close')">
            <button type="button" class="explorer-find-mode" @click="explorer.closeFind()">
              <Codicon name="close" />
            </button>
          </UiTooltip>
        </div>
        <div
          ref="fileTreeEl"
          class="file-tree vs-scroll"
          data-workspace-drop="explorer"
          @click="onTreeBlankClick"
          @contextmenu="onTreeBlankContextMenu"
          @dragstart.prevent
        >
          <section
            v-for="workspace in workspaces"
            :key="workspace.id"
            class="tree-workspace"
          >
            <div
              class="tree-workspace-head"
              :class="[
                `is-${workspaceMode(workspace)}`,
                {
                  selected: isWorkspaceTreeSelected(workspace.id),
                  focused: explorer.isFocused(explorerItemKey(workspace.id, '')),
                  'is-cut': explorerCutKeys.has(explorerItemKey(workspace.id, '')),
                  'is-drop': explorerDragOver?.key === explorerItemKey(workspace.id, '') && explorerDragOver.valid,
                  'is-drop-invalid': explorerDragOver?.key === explorerItemKey(workspace.id, '') && !explorerDragOver.valid,
                },
              ]"
              role="button"
              tabindex="0"
              :data-tree-key="explorerItemKey(workspace.id, '')"
              @pointerdown="onWorkspacePointerDown(workspace, $event)"
              @click="onWorkspaceHeadClick(workspace.id, $event)"
              @keydown="onExplorerKeydown($event, workspace.id)"
              @contextmenu="openTreeMenu(workspace.id, null, $event)"
            >
              <Codicon
                name="chevron-down"
                class="tree-chevron"
                :class="{ 'is-open': expandedWorkspaces.has(workspace.id) }"
                :size="10"
              />
              <FileTypeIcon
                :name="workspace.kind === 'git' ? '.gitignore' : workspace.name"
                :directory="workspace.kind !== 'git'"
                :open="expandedWorkspaces.has(workspace.id)"
              />
              <UiTooltip :content="workspaceModeHint(workspace)">
                <div class="tree-workspace-copy">
                  <strong>{{ workspace.name }}</strong>
                  <small>{{
                    workspaceSubtitle(
                      workspace,
                      gitRepositoryByWorkspace.get(workspace.id)?.branch,
                    )
                  }}</small>
                </div>
              </UiTooltip>
              <span
                class="workspace-mode-pill"
                :class="`pill-${workspaceMode(workspace)}`"
              >
                {{ workspaceModeLabel(workspace) }}
              </span>
            </div>
            <template v-if="expandedWorkspaces.has(workspace.id)">
              <ExplorerTreeList :nodes="explorerNodes(workspace.id)">
                <template #row="{ entry, sticky }">
                <div
                  class="tree-entry"
                  role="button"
                  tabindex="0"
                  :draggable="false"
                  :class="[
                    treeGitClass(workspace.id, entry),
                    {
                      'is-sticky': sticky,
                      selected: isTreeSelected(workspace.id, entry.path) || compactRowActive(workspace.id, entry),
                      focused: explorer.isFocused(treeKey(workspace.id, entry.path)) || compactRowActive(workspace.id, entry),
                      loading: loadingDirectories.has(treeKey(workspace.id, entry.path)),
                      dragging: draggingTreeKey === treeKey(workspace.id, entry.path),
                      'is-cut': explorerCutKeys.has(treeKey(workspace.id, entry.path)),
                      'is-ignored': explorer.isIgnored(workspace.id, entry.path),
                      'is-excluded': entry.excluded,
                      'is-nested': entry.nestedChild,
                      'is-drop': explorerDragOver?.key === treeKey(workspace.id, entry.path) && explorerDragOver.valid,
                      'is-drop-invalid': explorerDragOver?.key === treeKey(workspace.id, entry.path) && !explorerDragOver.valid,
                    },
                  ]"
                  :data-tree-path="entry.path"
                  :data-tree-key="treeKey(workspace.id, entry.path)"
                  :style="{
                    paddingLeft: `${treeRowPad(entry.depth)}px`,
                    '--tree-depth': entry.depth,
                  }"
                  @click="entry.creating ? undefined : onTreeClick(workspace.id, entry, $event)"
                  @dblclick="onTreeOpenPinned(workspace.id, entry)"
                  @keydown="onTreeKeydown(workspace.id, entry, $event)"
                  @pointerdown="onTreePointerDown(workspace.id, entry, $event)"
                  @contextmenu="openTreeMenu(workspace.id, entry, $event)"
                >
                  <span
                    v-for="level in entry.depth"
                    :key="`guide:${level}`"
                    class="tree-indent-guide"
                    :class="{ innermost: level === entry.depth }"
                    :style="{ left: `${treeGuideLeft(level)}px` }"
                  />
                  <Codicon
                    v-if="entry.expandable"
                    name="chevron-down"
                    class="tree-chevron"
                    :class="{ 'is-open': entry.expanded }"
                    :size="10"
                  />
                  <span v-else class="tree-chevron" />
                  <FileTypeIcon
                    :name="entry.creating ? (treeEdit?.name || 'untitled') : (entry.compact ? entry.compact.names.at(-1)! : entry.name)"
                    :directory="entry.creating ? treeEdit?.mode === 'folder' : entry.isDirectory"
                    :open="entry.expanded"
                  />
                  <input
                    v-if="treeEdit && (entry.creating || treeEdit.path === entry.path)"
                    :ref="setTreeEditInput"
                    v-model="treeEdit.name"
                    class="tree-inline-input"
                    spellcheck="false"
                    @click.stop
                    @pointerdown.stop
                    @keydown.stop="onTreeEditKeydown"
                    @blur="onTreeEditBlur"
                  />
                  <UiTooltip v-else-if="entry.compact" :content="explorerHoverTitle(entry)">
                    <span class="tree-name tree-compact">
                      <template v-for="(name, index) in entry.compact.names" :key="entry.compact.paths[index]">
                        <span v-if="index" class="tree-compact-sep">/</span>
                        <span
                          class="tree-compact-seg"
                          :class="{
                            'is-current': explorer.isFocused(treeKey(workspace.id, entry.compact!.paths[index])) || isTreeSelected(workspace.id, entry.compact!.paths[index]),
                            'is-drop': explorerDragOver?.key === treeKey(workspace.id, entry.compact!.paths[index]) && explorerDragOver.valid,
                            'is-drop-invalid': explorerDragOver?.key === treeKey(workspace.id, entry.compact!.paths[index]) && !explorerDragOver.valid,
                          }"
                          :data-tree-key="treeKey(workspace.id, entry.compact!.paths[index])"
                          @click="onCompactClick(workspace.id, entry.compact!.paths[index], $event)">{{ name }}</span>
                      </template>
                    </span>
                  </UiTooltip>
                  <UiTooltip v-else :content="explorerHoverTitle(entry)">
                    <span class="tree-name">
                      <span
                        v-for="(part, index) in treeNameParts(entry)"
                        :key="index"
                        :class="{ 'is-match': part.hit }"
                      >{{ part.text }}</span>
                    </span>
                  </UiTooltip>
                  <span
                    v-if="(entry.creating || treeEdit?.path === entry.path) && treeEditNotice"
                    class="tree-edit-error"
                    :class="`is-${treeEditNotice.severity}`"
                  >{{ treeEditNotice.message }}</span>
                  <UiTooltip
                    v-if="entry.symlinkTarget"
                    :content="`${entry.symlinkTarget} · ${t('workbench.symlinkSuffix')}`"
                  >
                    <span class="tree-symlink">
                      <ArrowUpRight :size="12" />
                    </span>
                  </UiTooltip>
                  <UiTooltip
                    v-if="treeGitStatus(workspace.id, entry)"
                    :content="treeGitBadgeTitle(workspace.id, entry)"
                  >
                    <GitStatusBadge :letter="treeGitStatus(workspace.id, entry)" :bubble="entry.isDirectory" />
                  </UiTooltip>
                </div>
                </template>
              </ExplorerTreeList>
            </template>
          </section>
        </div>
        </div>
        </UiPane>
        <UiPane
          v-if="showOutlineView"
          :title="t('workbench.outline')"
          storage-key="multara.explorer.outline"
          size-key="multara.explorer.outlineSize"
          :default-expanded="false"
          @contextmenu="openExplorerViewMenu"
        >
          <template #actions>
            <UiButton
              variant="ghost"
              size="icon"
              :tip="outlineFollowCursor ? t('workbench.outlineFollowOn') : t('workbench.outlineFollowOff')"
              :class="{ 'is-active-action': outlineFollowCursor }"
              @click="toggleOutlineFollow"
            >
              <Codicon name="target" />
            </UiButton>
            <UiButton variant="ghost" size="icon" :tip="t('workbench.collapseAll')" @click="outlinePane?.collapseAll()">
              <Codicon name="collapse-all" />
            </UiButton>
          </template>
          <EditorOutline
            ref="outlinePane"
            :items="activeOutline"
            :active-line="activeSymbol?.line ?? editorStatus.line"
            :follow-cursor="outlineFollowCursor"
            @reveal="(line) => editorWithDiff?.reveal(line)"
          />
        </UiPane>
        <UiPane
          v-if="showTimeline"
          ref="timelineUiPane"
          :title="t('workbench.timeline')"
          storage-key="multara.explorer.timeline"
          size-key="multara.explorer.timelineSize"
          :default-expanded="false"
          @contextmenu="openExplorerViewMenu"
        >
          <template #actions>
            <UiButton
              variant="ghost"
              size="icon"
              :tip="timelinePane?.pinned ? t('workbench.timelineUnpin') : t('workbench.timelinePinFile')"
              @click="timelinePane?.togglePin()"
            >
              <Codicon :name="timelinePane?.pinned ? 'pinned' : 'pin'" />
            </UiButton>
            <UiButton variant="ghost" size="icon" :tip="t('workbench.refresh')" @click="timelinePane?.refresh()">
              <Codicon name="refresh" />
            </UiButton>
            <UiButton
              variant="ghost"
              size="icon"
              :tip="t('workbench.filterTimeline')"
              @click="timelinePane?.openFilter($event)"
            >
              <Codicon name="filter" />
            </UiButton>
          </template>
          <ExplorerTimeline
            ref="timelinePane"
            :workspace-id="activeEditorTab()?.workspaceId ?? ''"
            :path="activeEditorTab()?.path ?? ''"
            :git="activeEditorIsGit()"
            :preview="preview"
            @open="openSourceControlChange"
            @restore="restoreLocalHistoryEntry"
          />
        </UiPane>
      </UiPaneView>
      </template>
      </div>
    </aside>
    <ContextMenu
      v-if="treeMenu"
      :x="treeMenu.x"
      :y="treeMenu.y"
      :items="treeMenuItems"
      @select="onTreeMenuSelect"
      @close="treeMenu = null"
    />
    <ContextMenu
      v-if="explorerViewMenu"
      :x="explorerViewMenu.x"
      :y="explorerViewMenu.y"
      :items="explorerViewMenuItems"
      @select="toggleExplorerView"
      @close="explorerViewMenu = null"
    />
    <ContextMenu
      v-if="tabMenu"
      :x="tabMenu.x"
      :y="tabMenu.y"
      :items="tabMenuItems"
      @select="onTabMenuSelect"
      @close="tabMenu = null"
    />
    <ContextMenu
      v-if="openEditorsMenu"
      :x="openEditorsMenu.x"
      :y="openEditorsMenu.y"
      :items="openEditorsMenuItems"
      @select="onOpenEditorsMenuSelect"
      @close="openEditorsMenu = null"
    />
    <ExplorerDialog
      v-if="explorerDialog"
      :request="explorerDialog"
      @resolve="explorer.resolveDialog"
    />
    <div
      v-if="showResizeHandles && !isDrawer"
      class="panel-resize-handle"
      role="separator"
      :aria-label="t('workbench.resizeProjectSidebar')"
      aria-orientation="vertical"
      tabindex="0"
      @pointerdown="beginResize('left', $event)"
      @keydown="resizeWithKeyboard('left', $event)"
    />

    <section
      ref="editorAreaEl"
      class="editor-area"
      :class="{ 'is-active': editorAreaActive }"
      data-workspace-drop="editor"
    >
      <header class="editor-tabbar">
        <UiButton
          v-if="isDrawer"
          variant="ghost"
          size="icon"
          class="workbench-files-toggle"
          :tip="t('responsive.workbench.toggleFiles')"
          :aria-expanded="drawerOpen"
          :aria-pressed="drawerOpen"
          @click="drawerOpen = !drawerOpen"
        >
          <Codicon name="list-tree" :size="16" />
        </UiButton>
        <div ref="editorTabsEl" class="editor-tabs vs-scroll">
          <EditorTabButton
            v-for="tab in editorTabs"
            :key="tabKey(tab)"
            :tip="editorTabTitle(tab)"
            :name="editorTabName(tab)"
            :active="activeEditorKey === tabKey(tab)"
            :preview="!tab.pinned"
            :dirty="isEditorTabDirty(tab)"
            :diff-badge="tab.gitDiff?.badge || ''"
            :diff-icon="tab.gitDiff?.icon || ''"
            @select="activateEditorTab(tab)"
            @pin="pinEditorTab(tab)"
            @close="closeEditorTab(tab, $event)"
            @contextmenu="openTabMenu(tab, $event)"
          >
            <FileTypeIcon v-if="browserFileName(tab)" :name="browserFileName(tab)" />
            <DeviceIcon v-else-if="tab.device" :name="deviceTabIcon(tab.device)" :size="15" />
            <Codicon v-else-if="tab.browser" name="globe" :size="15" />
            <Codicon v-else-if="tab.canvas" name="dashboard" :size="15" />
            <Codicon v-else-if="tab.gitDiff?.commitFiles?.length" name="diff-multiple" :size="15" />
            <FileTypeIcon v-else :name="fileNameOf(tab.path)" />
          </EditorTabButton>
        </div>
        <UiButton
          variant="ghost"
          size="icon"
          class="editor-add-tab"
          :tip="t('workbench.deviceTab')"
          @click="openDeviceTab"
        >
          <DeviceIcon name="phone" :size="16" />
        </UiButton>
        <UiButton
          variant="ghost"
          size="icon"
          class="editor-add-tab"
          :tip="t('workbench.addTab')"
          :aria-expanded="Boolean(addTabMenu)"
          @click="openAddTabMenu"
        >
          <Codicon name="add" :size="16" />
        </UiButton>
        <UiButton
          v-if="activeConflictCount && !activeMedia"
          size="small"
          class="workbench-editor-action"
          @click="toggleMergeEditor"
        >
          {{ mergeEditorSides ? t('scm.closeMergeEditor') : t('scm.resolveInMergeEditor') }}
        </UiButton>
        <UiButton
          v-if="showEditorUnlock"
          size="small"
          class="workbench-editor-action"
          @click="unlockEditor"
        >
          <Codicon name="edit" :size="14" />{{ t('responsive.workbench.edit') }}
        </UiButton>
        <UiButton
          v-if="viewport.isCompact.value && activeFile && editorInfoItems.length"
          variant="ghost"
          size="icon"
          class="workbench-editor-action"
          :tip="t('responsive.workbench.editorMore')"
          :aria-expanded="Boolean(editorInfoMenu)"
          @click="openEditorInfoMenu"
        >
          <Codicon name="ellipsis" :size="16" />
        </UiButton>
      </header>
      <ContextMenu
        v-if="editorInfoMenu"
        :x="editorInfoMenu.x"
        :y="editorInfoMenu.y"
        :items="editorInfoItems"
        @select="onEditorInfoSelect"
        @close="editorInfoMenu = null"
      />
      <ContextMenu
        v-if="addTabMenu"
        :x="addTabMenu.x"
        :y="addTabMenu.y"
        :items="[
          { id: 'browser', label: t('workbench.newBrowserTab'), icon: 'globe' },
          { id: 'device', label: t('workbench.newDeviceTab'), icon: 'device-mobile' },
        ]"
        @select="(id) => (id === 'device' ? openDeviceTab() : openBrowserTab())"
        @close="addTabMenu = null"
      />
      <InboxBrowser
        v-for="browser in browserTabs"
        :key="browser.id"
        v-show="activeBrowser?.id === browser.id && !activeDevice"
        class="editor-browser"
        :links="[]"
        :session-id="store.activeSessionId || ''"
        :browser-id="browser.id"
        :active="workbenchLive && activeBrowser?.id === browser.id"
        log-label="编码"
        :open-url="browserRequestTarget === browser.id ? workbenchBrowserRequest : ''"
        @navigate="onBrowserNavigated(browser.id, $event)"
      />
      <DevicePanel
        v-show="activeDevice"
        class="device-panel"
        :mode="activeDeviceTab?.device && activeDeviceTab.device !== 'list' ? 'screen' : 'list'"
        :device-id="typeof activeDeviceTab?.device === 'object' ? activeDeviceTab.device.id : ''"
        :active="workbenchLive && activeDevice"
        :preview="preview"
        @open-device="openDeviceScreen"
        @close="closeActiveDeviceTab"
        @float="onDeviceFloat"
      />
      <UiNotice
        v-if="error"
        class="editor-notice"
        tone="error"
        :message="error"
        @close="dismissEditorError"
      />
      <div v-if="externalChangePending" class="editor-external-change">
        <span>{{ externalChangeMessage }}</span>
        <UiButton size="small" @click="externalChangePending = false"
          >{{ t('workbench.keepEditorContent') }}</UiButton
        >
        <UiButton size="small" @click="refreshActiveFile(true)"
          >{{ t('workbench.loadDiskVersion') }}</UiButton
        >
      </div>
      <UiFrame
        v-if="activeCanvas && !activeBrowser"
        :key="`${activeCanvas.sessionId}/${activeCanvas.instanceId}`"
        class="editor-canvas"
        :session-id="activeCanvas.sessionId"
        :instance-id="activeCanvas.instanceId"
        :title="activeCanvas.title"
        :view-id="canvasViewId"
        @close="closeActiveCanvasInstance"
      />
      <EditorBreadcrumbs
        v-if="activeFile && !activeCanvas && !activeBrowser"
        :parts="activeBreadcrumbs"
        :symbol="activeSymbol"
        @reveal="(line) => editorWithDiff?.reveal(line)"
      />
      <div
        v-if="activeFile && !activeCanvas && !activeBrowser"
        class="editor-main"
        :class="{ 'is-merge-editor': mergeEditorSides }"
      >
        <MergeEditorInputs
          v-if="mergeEditorSides"
          :current="mergeEditorSides.current"
          :incoming="mergeEditorSides.incoming"
        />
        <MarkdownSourceSwitch
          v-if="markdownToggleVisible"
          :model-value="markdownMode"
          :source-label="htmlActive ? 'HTML' : 'Markdown'"
          @update:model-value="setMarkdownMode"
        />
        <div v-motion="'dropdown'" v-if="pendingDiffFiles.length" class="chat-editor-overlay-widget">
          <UiButton
            variant="ghost"
            size="icon"
            :tip="t('diff.prevPendingFile')"
            @click="goPendingDiffFile(-1)"
          >
            <ChevronLeft :size="13" />
          </UiButton>
          <span class="diff-file-nav-index">{{ pendingDiffLabel }}</span>
          <UiButton
            variant="ghost"
            size="icon"
            :tip="t('diff.nextPendingFile')"
            @click="goPendingDiffFile(1)"
          >
            <ChevronRight :size="13" />
          </UiButton>
          <template v-if="editorDiffGroupCount">
            <UiButton
              class="diff-hunk-nav"
              variant="ghost"
              size="icon"
              :tip="t('diff.prevHunk')"
              @click="stepDiffGroup(-1)"
            >
              <ChevronUp :size="13" />
            </UiButton>
            <span class="diff-file-nav-index">{{ editorDiffGroupIndex + 1 }}/{{ editorDiffGroupCount }}</span>
            <UiButton
              variant="ghost"
              size="icon"
              :tip="t('diff.nextHunk')"
              @click="stepDiffGroup(1)"
            >
              <ChevronDown :size="13" />
            </UiButton>
          </template>
          <template v-if="showDiffFallbackActions">
            <UiButton
              class="diff-file-action diff-file-action-keep"
              size="small"
              :tip="t('diff.keepAllFilesTitle')"
              :disabled="diffFileActionBusy"
              @click="acceptAllPendingFiles"
            >
              {{ t('diff.keepAllFiles') }}
            </UiButton>
            <UiButton
              class="diff-file-action"
              variant="ghost"
              size="small"
              :tip="t('diff.nextChangeFileTitle')"
              :disabled="diffFileActionBusy"
              @click="goNextChangeFile"
            >
              {{ t('diff.nextChangeFile') }}
            </UiButton>
          </template>
          <template v-else>
            <UiButton
              class="diff-file-action diff-file-action-keep"
              size="small"
              :tip="activeFileBeingWritten ? t('diff.writingFile') : t('diff.keepAllTitle')"
              :disabled="acceptFileActionDisabled"
              @click="acceptAllCurrentFile"
            >
              {{ t('diff.keep') }}
            </UiButton>
            <UiButton
              class="diff-file-action"
              variant="ghost"
              size="small"
              :tip="activeFileBeingWritten ? t('diff.writingFile') : t('diff.undoAllWriteBackTitle')"
              :disabled="undoFileActionDisabled"
              @click="undoAllCurrentFile"
            >
              {{ t('diff.undo') }}
            </UiButton>
          </template>
        </div>
        <MediaPreview
          v-if="activeMedia"
          :kind="activeMedia"
          :src="activeFile.content"
          :name="activeFile.path"
        />
        <CommitMultiDiffEditor
          v-else-if="activeGitDiff?.commitFiles?.length"
          :diff-id="activeGitDiff.id"
          :files="activeGitDiff.commitFiles"
          :theme="editorTheme"
        />
        <GitDiffEditor
          v-else-if="activeGitDiff"
          :diff-id="activeGitDiff.id"
          :original="activeGitDiff.original"
          :modified="activeGitDiff.modified"
          :language="activeFile.language"
          :file-path="activeFile.path"
          :theme="editorTheme"
          :binary="activeGitDiff.binary"
          :actions="diffEditorActions"
          :stage-hunk="stageDiffHunk"
          :revert-hunk="revertDiffHunk"
          :stage-file="stageDiffFile"
        />
        <template v-else>
          <iframe
            v-if="markdownMode === 'preview' && htmlActive"
            class="html-file-preview"
            sandbox=""
            :srcdoc="activeFile.content"
            :title="activeFile.path"
          />
          <MarkdownPreview
            v-else-if="markdownMode === 'preview'"
            :content="activeFile.content"
            :path="activeFile.path"
            @open="openMarkdownLink"
          />
          <EditorWithDiff
            v-show="markdownMode !== 'preview'"
            ref="editorWithDiff"
          :file-path="activeFile.path"
          :workspace-id="activeFile.workspaceId"
          :content="activeFile.content"
          :language="activeFile.language"
          :read-only="activeFile.readOnly"
          :theme="editorTheme"
          :tab-size="activeEditorOptions.tabSize"
          :insert-spaces="activeEditorOptions.insertSpaces"
          :sticky-scroll="stickyScroll"
          :word-wrap="wordWrap"
          :git-epoch="gitEpoch"
          :writing="activeFileBeingWritten"
          @change="onEditorContentChange"
          @mount="onEditorMount"
          @pending-chunks="onEditorPendingChunks"
          @diff-groups="onEditorDiffGroups"
          @open-changes="openSourceControlChanges"
          @git-mutate="refreshGitViews"
          @blame-action="onBlameAction"
          @compare-conflict="openConflictCompare"
        />
        </template>
      </div>
      <div v-else-if="!activeCanvas && !activeBrowser && !activeDevice" class="editor-welcome">
        <div class="editor-shortcut-groups">
          <section v-for="group in editorShortcutGroups" :key="group.title" class="editor-shortcut-card">
            <h2>{{ group.title }}</h2>
            <ul class="editor-shortcut-hints">
              <li v-for="item in group.items" :key="item.label">
                <span>{{ item.label }}</span>
                <span class="editor-shortcut-keys">
                  <span v-for="(chord, chordIndex) in item.keys" :key="chordIndex" class="editor-shortcut-chord">
                    <kbd v-for="key in chord" :key="key">{{ key }}</kbd>
                  </span>
                </span>
              </li>
            </ul>
          </section>
        </div>
      </div>
      <TerminalPanel
        v-show="terminalOpen"
        :data-open="terminalOpen ? 'true' : 'false'"
        ref="terminalPanel"
        :sessions="visibleTerminalTabs"
        :active-id="activeTerminalId"
        :height="terminalHeight"
        :new-title="newTerminalTitle"
        :profiles="terminalProfiles"
        :default-profile="defaultTerminalProfile"
        :open="terminalOpen"
        @close="terminalOpen = false"
        @new="createTerminal"
        @split="splitTerminal"
        @select="selectTerminal"
        @kill="killTerminal"
        @reorder="reorderTerminal"
        @resize="beginTerminalResize"
        @patch="patchTerminal"
        @add-to-chat="addTerminalSelectionToChat"
        @open-path="openTerminalPath"
        @open-url="(url) => backend.openExternalUrl(url)"
        @default-profile="setDefaultTerminalProfile"
        @run-file="runActiveFileInTerminal"
        @run-selection="runSelectionInTerminal"
      />
      <QuickOpen
        v-if="quickOpenVisible"
        :key="quickOpenSeed"
        :files="quickOpenFiles"
        :loading="quickOpenLoading"
        :initial-query="quickOpenSeed"
        @close="closeQuickOpen"
        @open="openQuickOpenFile"
      />
      <div v-motion="'dropdown'"
        v-if="terminalPick"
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
          v-for="(workspace, index) in terminalPickChoices"
          :key="workspace.id"
          type="button"
          :class="{ active: index === terminalPickIndex }"
          @click="openTerminalFor(workspace)"
          @mouseenter="terminalPickIndex = index"
        >
          <Codicon :name="workspace.kind === 'git' ? 'repo' : 'folder'" :size="16" />
          <span>{{ workspace.name }}</span>
        </button>
        <p v-if="!terminalPickChoices.length">{{ t('workbench.noMatchingProjects') }}</p>
      </div>
      <EditorZoomHud v-if="activeFile" />
    </section>

    <div
      v-if="showResizeHandles"
      class="panel-resize-handle"
      role="separator"
      :aria-label="t('workbench.resizeChatSidebar')"
      aria-orientation="vertical"
      tabindex="0"
      @pointerdown="beginResize('right', $event)"
      @keydown="resizeWithKeyboard('right', $event)"
    />

    <aside class="project-chat" :class="{ 'is-active': chatActive }">
      <!-- 不按需求重建。ChatPanel 已跟着 projectId 换会话；整块销毁会在切换时同步拆掉消息树。 -->
      <ChatPanel
        ref="chatPanel"
        :project-id="preview ? PREVIEW_PROJECT_ID : projectId"
        compact
        session-commands
        :preview="preview"
        :preview-interactive="previewInteractive"
        :preview-messages="previewMessages"
        :preview-composer-text="previewComposerText"
        :preview-session-title="previewSessionTitle"
        :preview-busy="previewBusy"
        :allow-target-change="!preview"
      />
    </aside>

    <UiModal
      v-if="filePick"
      @click.self="filePick = null"
    >
      <div
        ref="filePickDialog"
        class="modal file-pick"
        role="dialog"
        aria-modal="true"
        :aria-label="t('workbench.filePickTitle')"
        tabindex="-1"
        @keydown.escape="filePick = null"
      >
        <h2>{{ t('workbench.filePickTitle') }}</h2>
        <div class="file-pick-list vs-scroll">
          <button
            v-for="choice in filePick.choices"
            :key="`${choice.workspaceId}\n${choice.path}`"
            type="button"
            class="file-pick-row"
            @click="choosePickedFile(choice)"
          >
            {{ choice.label }}
          </button>
        </div>
      </div>
    </UiModal>
    <UiModal v-if="osFolderDropPrompt" @click.self="closeOsFolderDropPrompt">
      <div class="modal explorer-os-folder-drop" role="dialog" aria-modal="true" :aria-label="osFolderDropMessage">
        <h2>{{ osFolderDropMessage }}</h2>
        <div class="modal-actions">
          <UiButton @click="closeOsFolderDropPrompt">{{ t("common.cancel") }}</UiButton>
          <UiButton @click="resolveOsFolderDrop('copy')">{{ osFolderDropCopyLabel }}</UiButton>
          <UiButton variant="primary" @click="resolveOsFolderDrop('add')">{{ osFolderDropAddLabel }}</UiButton>
        </div>
      </div>
    </UiModal>
    <AddWorkspaceModal
      v-if="showAddWorkspaceModal && projectId"
      :project-id="projectId"
      :initial-paths="addWorkspaceInitialPaths"
      @close="closeAddWorkspaceModal"
      @added="closeAddWorkspaceModal"
    />
  </div>
</template>
