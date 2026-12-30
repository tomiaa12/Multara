<script setup lang="ts">
import { appStorage } from "../../utils/safe-storage";
import { computed, nextTick, ref, watch } from "vue";
import type { Workspace } from "../../domain/types";
import { t } from "../../i18n";
import * as backend from "../../services/backend";
import { isApplePlatform } from "../../utils/platform";
import Codicon from "../ui/Codicon.vue";
import FileTypeIcon from "../FileTypeIcon.vue";
import UiTooltip from "../ui/UiTooltip.vue";
import ExplorerTreeList from "./ExplorerTreeList.vue";
import GitStatusBadge from "./GitStatusBadge.vue";
import { buildExplorerRows, type ExplorerRowNode } from "./explorer/explorer-rows";
import { buildTreeGitIndex, type TreeGitIndex } from "./tree-git-index";
import { gitStatusClass, gitStatusTitle } from "./tree-git-status";
import { renameSelection, wellFormedFileName } from "./explorer/explorer-names";
import { explorerKey } from "./explorer-keys";
import { typeNavigate } from "./explorer/explorer-selection";
import { treeGuideLeft, treeRowPad } from "./tree-layout";
import { fileNameOf } from "./workspace-mode";
import type { FileEntry } from "../../domain/types";

const EXPANDED_PREFIX = "multara.fileTree.expanded.";

const props = defineProps<{
  workspace?: Workspace;
  /** 展开状态按这个键和工作区分开记，收件箱和工作台不要用同一个。 */
  stateKey: string;
  /** 嵌进多仓库列表时不再自己滚动。 */
  embedded?: boolean;
  selectedPath?: string;
  /** 不走工作区目录时用这个读子项，例如 Skill 目录。 */
  listDirectory?: (path: string) => Promise<FileEntry[]>;
}>();

const emit = defineEmits<{
  open: [path: string];
  pin: [path: string];
  renamed: [payload: { workspaceId: string; from: string; to: string; isDirectory: boolean }];
}>();

const allowRename = computed(() => Boolean(props.workspace) && !props.listDirectory);
const levels = ref<Record<string, FileEntry[]>>({});
const expanded = ref(new Set<string>());
const loading = ref(false);
const failed = ref(false);
const focusedPath = ref("");
const renameEdit = ref<{
  path: string;
  parentPath: string;
  name: string;
  isDirectory: boolean;
  depth: number;
} | null>(null);
const renameInput = ref<HTMLInputElement | null>(null);
const gitIndex = ref<TreeGitIndex | null>(null);
const treeEl = ref<HTMLElement | null>(null);

function gitLetter(path: string, isDirectory: boolean) {
  const index = gitIndex.value;
  if (!index) return "";
  if (isDirectory) return index.folders.get(path)?.letter ?? "";
  return index.files.get(path) ?? "";
}

function gitTitle(path: string, isDirectory: boolean) {
  const letter = gitLetter(path, isDirectory);
  if (!letter) return "";
  if (!isDirectory) return gitStatusTitle(letter);
  const count = gitIndex.value?.folders.get(path)?.count ?? 0;
  return count > 0 ? t("git.folderDirty", { count }) : gitStatusTitle(letter);
}

async function refreshGitStatus() {
  const workspace = props.workspace;
  if (!workspace || workspace.kind !== "git" || !workspace.projectId) {
    gitIndex.value = null;
    return;
  }
  try {
    const repositories = await backend.listProjectGitStatus(workspace.projectId);
    const repository = repositories.find((item) => item.workspaceId === workspace.id);
    gitIndex.value = buildTreeGitIndex(repository?.changes ?? []);
  } catch {
    gitIndex.value = null;
  }
}

const storageKey = computed(() => `${EXPANDED_PREFIX}${props.stateKey}.${props.workspace?.id ?? "local"}`);

const nodes = computed<ExplorerRowNode[]>(() => buildExplorerRows({
  workspaceId: props.workspace?.id ?? props.stateKey,
  workspaceName: props.workspace?.name ?? "",
  roots: levels.value[""],
  childrenOf: (path) => levels.value[path],
  isExpanded: (path) => expanded.value.has(path),
  isNestExpanded: () => false,
  sort: { sortOrder: "default", lexicographic: "default", reverse: false },
  compactFolders: true,
  nestingPatterns: null,
  isHidden: () => false,
  forceVisible: () => false,
  breakCompactAt: () => false,
  missingFiles: [],
}));

function readExpanded() {
  try {
    const raw = JSON.parse(appStorage.getItem(storageKey.value) || "[]");
    if (!Array.isArray(raw)) return new Set<string>();
    return new Set(raw.filter((item) => typeof item === "string"));
  } catch {
    return new Set<string>();
  }
}

function writeExpanded() {
  appStorage.setItem(storageKey.value, JSON.stringify([...expanded.value]));
}

async function loadDir(path: string) {
  const entries = props.listDirectory
    ? await props.listDirectory(path)
    : await backend.listWorkspaceDirectory(props.workspace?.id ?? "", path || undefined);
  levels.value = { ...levels.value, [path]: entries ?? [] };
}

async function reload() {
  loading.value = true;
  failed.value = false;
  levels.value = {};
  expanded.value = readExpanded();
  try {
    await loadDir("");
  } catch {
    failed.value = true;
    loading.value = false;
    return;
  }
  const next = new Set(expanded.value);
  for (const path of next) {
    if (!path) continue;
    try {
      await loadDir(path);
    } catch {
      next.delete(path);
    }
  }
  expanded.value = next;
  writeExpanded();
  loading.value = false;
}

async function toggle(path: string) {
  const next = new Set(expanded.value);
  if (next.has(path)) {
    next.delete(path);
  } else {
    next.add(path);
    if (!levels.value[path]) await loadDir(path);
  }
  expanded.value = next;
  writeExpanded();
  focusRow(path);
}

function parentPathOf(path: string) {
  const parts = path.split("/").filter(Boolean);
  return parts.length > 1 ? parts.slice(0, -1).join("/") : "";
}

function joinRelative(parentPath: string, name: string) {
  return parentPath ? `${parentPath}/${name}` : name;
}

function rowSelected(path: string) {
  return (props.selectedPath ?? focusedPath.value) === path;
}

function onRowClick(entry: { path: string; isDirectory: boolean; depth: number }, event: MouseEvent) {
  focusedPath.value = entry.path;
  const row = event.currentTarget;
  if (row instanceof HTMLElement) row.focus({ preventScroll: true });
  if (entry.isDirectory) {
    void toggle(entry.path);
    return;
  }
  emit("open", entry.path);
}

async function commitRename() {
  const edit = renameEdit.value;
  const workspace = props.workspace;
  if (!edit || !workspace) return;
  const name = wellFormedFileName(edit.name).replace(/\\/g, "/");
  const nextPath = joinRelative(edit.parentPath, name);
  renameEdit.value = null;
  if (!name || nextPath === edit.path) return;
  try {
    await backend.renameWorkspaceEntry(workspace.id, edit.path, nextPath);
    focusedPath.value = nextPath;
    emit("renamed", {
      workspaceId: workspace.id,
      from: edit.path,
      to: nextPath,
      isDirectory: edit.isDirectory,
    });
    await loadDir(edit.parentPath);
  } catch {
    focusedPath.value = edit.path;
  }
}

function onRenameKeydown(event: KeyboardEvent) {
  if (event.key === "Enter") {
    event.preventDefault();
    event.stopPropagation();
    void commitRename();
    return;
  }
  if (event.key === "Escape") {
    event.preventDefault();
    event.stopPropagation();
    renameEdit.value = null;
  }
}

async function startRename(entry: { path: string; isDirectory: boolean; depth: number }) {
  if (!allowRename.value || !props.workspace) return;
  const name = fileNameOf(entry.path);
  renameEdit.value = {
    path: entry.path,
    parentPath: parentPathOf(entry.path),
    name,
    isDirectory: entry.isDirectory,
    depth: entry.depth,
  };
  await nextTick();
  const input = renameInput.value;
  if (!input) return;
  const [start, end] = renameSelection(name, entry.isDirectory);
  input.focus({ preventScroll: true });
  input.setSelectionRange(start, end);
}

let typeBuffer = "";
let typeTimer = 0;

function visibleRows(list: ExplorerRowNode[]) {
  const rows: ExplorerRowNode["entry"][] = [];
  const walk = (items: ExplorerRowNode[]) => {
    for (const node of items) {
      rows.push(node.entry);
      if (node.expanded) walk(node.children);
    }
  };
  walk(list);
  return rows;
}

function focusRow(path: string) {
  focusedPath.value = path;
  void nextTick(() => {
    const row = treeEl.value?.querySelector(`[data-tree-path="${CSS.escape(path)}"]`);
    if (row instanceof HTMLElement) {
      row.focus({ preventScroll: true });
      row.scrollIntoView({ block: "nearest" });
    }
  });
}

function onTypeAhead(char: string) {
  const fresh = typeBuffer.length === 0;
  window.clearTimeout(typeTimer);
  typeBuffer += char.toLowerCase();
  typeTimer = window.setTimeout(() => {
    typeBuffer = "";
  }, 800);
  const rows = visibleRows(nodes.value);
  const names = new Map(rows.map((entry) => [
    entry.path,
    entry.compact ? entry.compact.names.join("/") : entry.name,
  ]));
  const current = focusedPath.value || props.selectedPath || "";
  const path = typeNavigate(rows.map((entry) => entry.path), names, current || null, typeBuffer, fresh);
  if (path) focusRow(path);
}

function onRowKeydown(entry: { path: string; isDirectory: boolean; depth: number }, event: KeyboardEvent) {
  if (event.isComposing || renameEdit.value) return;
  if (event.target instanceof HTMLElement && event.target.closest(".tree-inline-input")) return;
  if (event.key.length === 1 && !event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey) {
    event.preventDefault();
    event.stopPropagation();
    onTypeAhead(event.key);
    return;
  }
  const result = explorerKey(event, { isMac: isApplePlatform() });
  if (!result) return;
  if (result.action === "rename") {
    if (!allowRename.value) return;
    event.preventDefault();
    event.stopPropagation();
    void startRename(entry);
    return;
  }
  if (result.action !== "open") return;
  event.preventDefault();
  event.stopPropagation();
  focusedPath.value = entry.path;
  if (entry.isDirectory) {
    void toggle(entry.path);
    return;
  }
  emit("open", entry.path);
}

function onPin(entry: { path: string; isDirectory: boolean }) {
  if (entry.isDirectory) return;
  emit("pin", entry.path);
}

watch(() => props.workspace?.id ?? props.stateKey, () => {
  void reload();
  void refreshGitStatus();
}, { immediate: true });
</script>

<template>
  <div ref="treeEl" class="workspace-file-tree file-tree" :class="embedded ? 'is-embedded' : 'vs-scroll'">
    <p v-if="loading && !nodes.length" class="tree-empty">{{ t("scm.loadingStatus") }}</p>
    <p v-else-if="failed" class="tree-empty">{{ t("inbox.tool.emptyTree") }}</p>
    <p v-else-if="!nodes.length" class="tree-empty">{{ t("inbox.tool.emptyTree") }}</p>
    <ExplorerTreeList v-else :nodes="nodes">
      <template #row="{ entry, sticky }">
        <div
          class="tree-entry"
          role="button"
          tabindex="0"
          :data-tree-path="entry.path"
          :class="[gitStatusClass(gitLetter(entry.path, entry.isDirectory)), { 'is-sticky': sticky, selected: rowSelected(entry.path) }]"
          :style="{ paddingLeft: `${treeRowPad(entry.depth)}px`, '--tree-depth': entry.depth }"
          @click="onRowClick(entry, $event)"
          @dblclick.stop="onPin(entry)"
          @keydown="onRowKeydown(entry, $event)"
        >
          <span
            v-for="level in entry.depth"
            :key="level"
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
            :name="entry.compact ? entry.compact.names.at(-1) || entry.name : entry.name"
            :directory="entry.isDirectory"
            :open="entry.expanded"
          />
          <input
            v-if="renameEdit?.path === entry.path"
            ref="renameInput"
            v-model="renameEdit.name"
            class="tree-inline-input"
            spellcheck="false"
            @click.stop
            @pointerdown.stop
            @keydown.stop="onRenameKeydown"
            @blur="commitRename"
          />
          <UiTooltip v-else :content="entry.compact ? entry.compact.names.join('/') : entry.name">
            <span class="tree-name">{{ entry.compact ? entry.compact.names.join(" / ") : entry.name }}</span>
          </UiTooltip>
          <UiTooltip v-if="gitLetter(entry.path, entry.isDirectory)" :content="gitTitle(entry.path, entry.isDirectory)">
            <GitStatusBadge :letter="gitLetter(entry.path, entry.isDirectory)" :bubble="entry.isDirectory" />
          </UiTooltip>
        </div>
      </template>
    </ExplorerTreeList>
  </div>
</template>
