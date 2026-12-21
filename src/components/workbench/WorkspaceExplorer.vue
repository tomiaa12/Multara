<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import { vMotion } from "../../ui/motion";
import { copyText as writeClipboard } from "../../utils/clipboard";
import { isApplePlatform } from "../../utils/platform";
import { confirmDialog } from "../ui/confirm-dialog";
import { t } from "../../i18n";
import { ArrowUpRight } from "@lucide/vue";
import type { FileContent, FileEntry, GitFileStatus, GitRepositoryStatus, Workspace } from "../../domain/types";
import ExplorerTreeList from "./ExplorerTreeList.vue";
import FileTypeIcon from "../FileTypeIcon.vue";
import ContextMenu, { type ContextMenuItem } from "../ui/ContextMenu.vue";
import { explorerKey, explorerShortcutLabels, type ExplorerKeyResult } from "./explorer-keys";
import ExplorerDialog from "./explorer/ExplorerDialog.vue";
import { applyFind, buildExplorerRows, soleCompressibleChild, type ExplorerRow, type ExplorerRowNode } from "./explorer/explorer-rows";
import { isExcluded } from "./explorer/explorer-glob";
import { explorerHoverTitle, highlightName } from "./explorer/explorer-format";
import { renameSelection, validateFileName, wellFormedFileName } from "./explorer/explorer-names";
import { isCopyDrag } from "./explorer/explorer-dnd";
import { distinctParents } from "./explorer/explorer-selection";
import { collectDroppedItems, type DroppedItem } from "./explorer/explorer-import";
import { explorerItemKey, useExplorer, type ExplorerItem } from "./explorer/use-explorer";
import { treeGuideLeft, treeRowPad } from "./tree-layout";
import * as explorerBackend from "../../services/explorer-backend";
import * as backend from "../../services/backend";
import {
  fileNameOf,
  joinWorkPath,
  workspaceBranchName,
  workspaceMode,
  workspaceModeHint,
  workspaceModeLabel,
  workspaceSubtitle,
} from "./workspace-mode";
import { mergeFetchedRecordEntry, recordFromFetchedKeys } from "./async-record";
import GitStatusBadge from "./GitStatusBadge.vue";
import { gitStatusForWorkspaces } from "./git-status-scope";
import { gitStatusClass, gitStatusLetter, gitStatusTitle } from "./tree-git-status";
import { buildTreeGitIndex } from "./tree-git-index";
import { resolvePathInWorkspaces, beginWorkspaceFilePointerDrag, isWorkspaceFileDrag, readWorkspaceFileDragData } from "../chat/workspace-file-drag";
import { OS_DROP_EVENT, type OsDropDetail } from "../chat/os-file-drop";
import { scmGroups, type ScmOpenChangesPayload, type ScmOpenTarget } from "./scm-groups";
import { mergeStageDialogs, resolveMergeStage } from "./scm-stage-conflict";
import {
  previewDirectoryChildren,
  previewFileContent,
  previewGitRepository,
  previewGitRepositoryB,
  previewRootEntries,
  previewWorkspace,
  previewWorkspaceB,
} from "./preview-workspace";
import { createRefreshScheduler } from "./refresh-scheduler";
import { useRemoteStore } from "../../stores/remote";
import { gateMenuItems, type MenuGate } from "../remote/remote-gate";
import { useAppStore } from "../../stores/app";
import AddWorkspaceModal from "../dashboard/AddWorkspaceModal.vue";

const props = withDefaults(defineProps<{
  workspaces: Workspace[];
  preview?: boolean;
  projectId?: string;
  activeFile?: { workspaceId: string; path: string } | null;
  openEditorFiles?: Array<{ workspaceId: string; path: string }>;
  missingFiles?: Iterable<string>;
  dirtyCount?: (workspaceId: string, path: string) => number;
}>(), {
  preview: false,
  projectId: "",
  activeFile: null,
  openEditorFiles: () => [],
});

const emit = defineEmits<{
  error: [message: string];
  openFile: [workspaceId: string, path: string, pin: boolean];
  renameEditors: [workspaceId: string, from: string, to: string];
  closeEditors: [workspaceId: string, path: string];
  attach: [item: { workspaceId: string; path: string; isDirectory?: boolean }];
  findInFolder: [workspaceId: string, folder: string];
  openTerminal: [workspace: Workspace, relative: string];
  addWorkspace: [paths: string[]];
  detachWorkspace: [workspace: Workspace];
  openGitChange: [target: ScmOpenTarget];
  compareFiles: [left: ExplorerItem, right: ExplorerItem];
  compareWithSaved: [item: ExplorerItem];
  openTimeline: [workspaceId: string, path: string];
  gitChanged: [];
  reconcileEditors: [workspaceId: string, paths: string[]];
  insertTerminalPath: [workspaceId: string, path: string];
  notice: [message: string];
  viewMenu: [event: MouseEvent];
}>();

const store = useAppStore();
const remote = useRemoteStore();
const workspaces = computed(() => props.workspaces);
const projectId = computed(() => props.projectId ?? "");
const loading = ref(false);
const isMacOS = isApplePlatform();
const explorerKeys = explorerShortcutLabels(isMacOS);
const workspaceRoots = ref<Record<string, FileEntry[]>>({});
const directoryChildren = ref<Record<string, FileEntry[]>>({});
const expandedDirectories = ref(new Set<string>());
const expandedWorkspaces = ref(new Set<string>());
const loadingDirectories = ref(new Set<string>());
const gitRepositories = shallowRef<GitRepositoryStatus[]>([]);
const gitChangeRefreshScheduler = createRefreshScheduler(() => refreshGitStatuses());
const missingFileSet = computed(() => new Set(props.missingFiles ?? []));

function reportError(message: string) {
  emit("error", message);
}

function workspaceById(id: string): Workspace | undefined {
  return workspaces.value.find((item) => item.id === id);
}

async function copyText(value: string) {
  try {
    await writeClipboard(value);
  } catch {
    reportError(t("explorer.clipboard.failed"));
  }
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

const gitRepositoryByWorkspace = computed(
  () =>
    new Map(
      gitRepositories.value.map((repository) => [
        repository.workspaceId,
        repository,
      ]),
    ),
);

let gitStatusTicket = 0;

async function refreshGitStatuses() {
  const ticket = ++gitStatusTicket;
  if (props.preview) {
    gitRepositories.value = [previewGitRepository, previewGitRepositoryB];
    return;
  }
  try {
    const next = await backend.listProjectGitStatus(props.projectId ?? "");
    if (ticket !== gitStatusTicket) return;
    gitRepositories.value = gitStatusForWorkspaces(
      next,
      workspaces.value.map((item) => item.id),
    );
  } catch {
    if (ticket !== gitStatusTicket) return;
    gitRepositories.value = [];
  }
}

async function refreshGitViews() {
  await refreshGitStatuses();
  emit("gitChanged");
}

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
  if (props.preview || !(props.projectId ?? "")) return;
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
  for (const tab of props.openEditorFiles ?? []) {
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
  afterMutation: () => { void refreshGitViews(); },
  gitChanged: () => gitChangeRefreshScheduler.request(),
  renameEditors: (workspaceId, from, to) => {
    emit("renameEditors", workspaceId, from, to);
  },
  closeEditors: (workspaceId, path) => emit("closeEditors", workspaceId, path),
  dirtyEditors: (workspaceId, path) => props.dirtyCount?.(workspaceId, path) ?? 0,
  openFile: (workspaceId, path) => Promise.resolve(emit("openFile", workspaceId, path, true)),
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
    emit("closeEditors", item.workspaceId, item.path);
  },
  reportError: (message) => {
    reportError(message);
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
    reportError(cause instanceof Error ? cause.message : String(cause));
  } finally {
    if (generation === treeLoadGeneration && showLoading) loading.value = false;
  }
}

function refreshExplorer() {
  void loadWorkspaceRoots({ silent: true });
  void refreshGitViews();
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
        reportError(cause instanceof Error ? cause.message : String(cause));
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
  const missing = missingFileSet.value.has(`${file.workspaceId}\n${file.path}`);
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
      reportError(cause instanceof Error ? cause.message : String(cause));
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
        reportError(cause instanceof Error ? cause.message : String(cause));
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

function treeGitClass(workspaceId: string, entry: FileEntry) {
  return gitStatusClass(treeGitStatus(workspaceId, entry));
}

function collapseExplorer() {
  expandedDirectories.value = new Set();
  expandedWorkspaces.value = new Set();
}

function findInFolder(workspaceId: string, folderPath: string) {
  const folder = folderPath.replace(/\\/g, "/").replace(/^\/+|\/+$/g, "");
  emit("findInFolder", workspaceId, folder);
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
        emit("renameEditors", edit.workspaceId, edit.path, nextPath);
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
        emit("renameEditors", edit.workspaceId, edit.path, nextPath);
        explorer.recordRename(edit.workspaceId, edit.path, nextPath);
        await reloadTreeLevel(edit.workspaceId, edit.parentPath);
        if (nested) await reloadTreeLevel(edit.workspaceId, parentPathOf(nextPath)).catch(() => undefined);
        void refreshGitViews();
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
        void refreshGitViews();
      }
      treeEdit.value = null;
      await revealTreeEntry(edit.workspaceId, nextPath, isDirectory);
      if (!isDirectory) {
        emit("openFile", edit.workspaceId, nextPath, true);
      }
    }
  } catch (cause) {
    reportError(cause instanceof Error ? cause.message : String(cause));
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
    emit("findInFolder", workspace.id, folder);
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
    emit("detachWorkspace", workspace);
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
      reportError(cause instanceof Error ? cause.message : String(cause));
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
    emit("compareFiles", explorer.compareSource.value, treeItem(workspace.id, menu.entry.path, false));
    return;
  }
  if (id === "compare-selected") {
    const files = targets.filter((item) => !item.isDirectory);
    if (files.length === 2) emit("compareFiles", files[0], files[1]);
    return;
  }
  if (id === "open-timeline" && menu.entry) {
    emit("openTimeline", workspace.id, menu.entry.path);
    return;
  }
  if (id === "copy-remote" && menu.entry) {
    void copyRemoteLink(workspace.id, menu.entry.path);
    return;
  }
  if (id === "git-open-changes" && menu.entry) {
    const change = entryGitChange(workspace.id, menu.entry.path);
    if (change) {
      emit("openGitChange", {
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
    emit("openTerminal", workspace, relative);
    return;
  }
  if (id === "reveal") {
    void backend
      .revealWorkspacePath(workspace.id, menu.entry?.path)
      .catch((cause) => {
        reportError(cause instanceof Error ? cause.message : String(cause));
      });
    return;
  }
  if (id === "attach" && menu.entry) {
    for (const item of targets) {
      emit("attach", { workspaceId: item.workspaceId, path: item.path, isDirectory: item.isDirectory });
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
      for (const item of files) emit("openFile", item.workspaceId, item.path, true);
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
    reportError(cause instanceof Error ? cause.message : String(cause));
  }
  void refreshGitViews();
  if (id === "git-discard") {
    await loadWorkspaceRoots({ silent: true, preserve: true });
    for (const [workspaceId, paths] of byWorkspace) emit("reconcileEditors", workspaceId, paths);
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
    void refreshGitViews();
  } catch (cause) {
    reportError(cause instanceof Error ? cause.message : String(cause));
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
      reportError(t("workbench.error.noOrigin"));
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
    reportError(cause instanceof Error ? cause.message : String(cause));
  }
}

function treeNameParts(entry: ExplorerRow) {
  return highlightName(entry.name, entry.matches);
}

const draggingTreeKey = ref("");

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
    for (const item of sources) emit("attach", item);
    return;
  }
  if (zone === "terminal") {
    emit("insertTerminalPath", payload.workspaceId, payload.path);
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
      if (!item.isDirectory && item.path) emit("openFile", item.workspaceId, item.path, true);
    }
    return;
  }
  if (zone === "explorer" && !target) {
    // 拖到文件树空白处：移动 / 复制到被拖项所在工作区的根目录。
    await explorer.dropOnTarget(treeItem(payload.workspaceId, "", true), copy);
    return;
  }
  explorer.endDrag();
  if (zone) emit("notice", t("workbench.composerDropHint"));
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
    emit("findInFolder", workspaceId, item?.isDirectory ? item.path : "");
    return;
  }
  if (result.action === "new-file" || result.action === "new-folder") {
    startCreateInSelection(result.action === "new-folder");
    return;
  }
  if (result.action === "compare-saved") {
    if (item) emit("compareWithSaved", item);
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
      reportError(cause instanceof Error ? cause.message : String(cause));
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
  if (entry.isDirectory) {
    await toggleDirectory(workspaceId, entry);
    return;
  }
  emit("openFile", workspaceId, entry.path, false);
  await nextTick();
  focusSelectedTreeRow();
}

function onTreeOpenPinned(workspaceId: string, entry: FileEntry) {
  if (entry.isDirectory) return;
  selectTreeEntry(workspaceId, entry.path, false);
  emit("openFile", workspaceId, entry.path, true);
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
    if (resolved) emit("insertTerminalPath", resolved.workspaceId, resolved.path);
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

function openedFileTarget() {
  const file = props.activeFile;
  if (!file?.workspaceId || !file.path) return null;
  if (!workspaces.value.some((workspace) => workspace.id === file.workspaceId)) return null;
  return { workspaceId: file.workspaceId, path: file.path };
}


watch(
  () => workspaces.value.map((workspace) => workspace.id).join("\0"),
  (ids, previous) => {
    if (ids !== previous) {
      expandedWorkspaces.value = new Set(workspaces.value.map((item) => item.id));
      void loadWorkspaceRoots();
      void refreshGitStatuses();
    }
  },
  { immediate: true },
);

watch(
  () => [props.activeFile?.workspaceId, props.activeFile?.path] as const,
  () => {
    void revealOpenedFile();
  },
  { immediate: true },
);

watch(
  () => workspaces.value.map((item) => item.id).join("\0"),
  () => nextTick(bindTreeStickyHead),
);

let fsUnlisten: (() => void) | null = null;
onMounted(() => {
  void nextTick(bindTreeStickyHead);
  void explorerBackend
    .onFsChanged((change) => {
      if (!workspaces.value.some((item) => item.id === change.workspaceId)) return;
      void loadWorkspaceRoots({ silent: true, preserve: true });
      gitChangeRefreshScheduler.request();
    })
    .then((stop) => {
      fsUnlisten = stop;
    });
});

onBeforeUnmount(() => {
  fsUnlisten?.();
  gitChangeRefreshScheduler.dispose();
  stickyTreeObserver?.disconnect();
  stopTreeAutoScroll();
});

defineExpose({
  revealOpenedFile,
  revealEntry: (workspaceId: string, path: string, isDirectory: boolean) => explorer.revealEntry(workspaceId, path, isDirectory),
  refresh: refreshExplorer,
  load: loadWorkspaceRoots,
  startCreateInSelection,
  focusSelectedTreeRow,
  selectedTree,
  onExplorerKeydown,
  handleDragOver: onWorkbenchDragOver,
  handleDrop: attachDroppedFiles,
  handleNativeOsDrop: onNativeOsDrop,
  dropWorkspaceUi: (workspaceId: string) => {
    if (selectedTree.value?.workspaceId === workspaceId) clearTreeSelection();
    expandedWorkspaces.value = new Set([...expandedWorkspaces.value].filter((id) => id !== workspaceId));
    const prefix = `${workspaceId}:`;
    expandedDirectories.value = new Set([...expandedDirectories.value].filter((key) => !key.startsWith(prefix)));
    const roots = { ...workspaceRoots.value };
    delete roots[workspaceId];
    workspaceRoots.value = roots;
    const children = { ...directoryChildren.value };
    for (const key of Object.keys(children)) {
      if (key.startsWith(prefix)) delete children[key];
    }
    directoryChildren.value = children;
    gitRepositories.value = gitRepositories.value.filter((item) => item.workspaceId !== workspaceId);
  },
  findOpen: () => {
    explorer.findOpen.value = true;
  },
});
</script>

<template>
  <div v-if="loading && !hasExplorerTree()" class="tree-empty">
    {{ t("workbench.loadingTree") }}
  </div>
  <div v-else-if="!workspaces.length" class="tree-empty">
    {{ t("workbench.noWorkspaces") }}
  </div>
  <UiPaneView v-else class="explorer-pane workspace-explorer">
    <slot name="before" />
        <UiPane :title="t('workbench.folders')" fill actions-visible storage-key="multara.explorer.folders" :min-body="120" @contextmenu="$emit('viewMenu', $event)">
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
            @click="$emit('viewMenu', $event)"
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

    <slot name="after" />
  </UiPaneView>
  <ContextMenu
    v-if="treeMenu"
    :x="treeMenu.x"
    :y="treeMenu.y"
    :items="treeMenuItems"
    @select="onTreeMenuSelect"
    @close="treeMenu = null"
  />
  <ExplorerDialog
    v-if="explorerDialog"
    :request="explorerDialog"
    @resolve="explorer.resolveDialog"
  />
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
</template>
