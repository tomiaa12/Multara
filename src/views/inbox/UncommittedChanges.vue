<script setup lang="ts">
import { appStorage } from "../../utils/safe-storage";
import { computed, onMounted, ref, watch } from "vue";
import { t } from "../../i18n";
import * as backend from "../../services/backend";
import CommitMultiDiffEditor, { type CommitDiffFile } from "../../components/scm/CommitMultiDiffEditor.vue";
import { stubCommitDiffFile } from "../../components/scm/commit-multi-diff-load";
import Codicon from "../../components/ui/Codicon.vue";
import ContextMenu, { type ContextMenuItem } from "../../components/ui/ContextMenu.vue";
import FileTypeIcon from "../../components/FileTypeIcon.vue";
import UiButton from "../../components/ui/UiButton.vue";
import { loadScmDiff } from "../../components/workbench/scm-diff";
import { scmGroups, scmResourceLetter, type ScmGroupId, type ScmOpenTarget } from "../../components/workbench/scm-groups";
import { fileNameOf } from "../../components/workbench/workspace-mode";
import { beginWorkspaceFilePointerDrag, type WorkspaceFileDragPayload } from "../../components/chat/workspace-file-drag";

const SIDE_KEY = "multara.inbox.uncommitted.sideBySide";
const WRAP_KEY = "multara.inbox.uncommitted.wordWrap";
const FILES_KEY = "multara.inbox.uncommitted.files";
const MODE_KEY = "multara.inbox.uncommitted.filesMode";
const POS_KEY = "multara.inbox.uncommitted.filesPos";
const GROUP_ORDER: ScmGroupId[] = ["changes", "merge", "staged"];

const props = withDefaults(defineProps<{
  projectId: string;
  theme: string;
  /** 与文件 / Git 侧栏共用宽度，可拖。 */
  sideWidth?: number;
}>(), {
  sideWidth: 280,
});

const emit = defineEmits<{
  "resize-side": [event: PointerEvent, invert?: boolean];
  "attach-file": [file: WorkspaceFileDragPayload];
}>();

const files = ref<CommitDiffFile[]>([]);
const targets = ref<ScmOpenTarget[]>([]);
const loading = ref(false);
const sideBySide = ref(appStorage.getItem(SIDE_KEY) !== "0");
const wordWrap = ref(appStorage.getItem(WRAP_KEY) !== "0");
const filesOpen = ref(appStorage.getItem(FILES_KEY) !== "0");
const filesMode = ref<"list" | "tree">(appStorage.getItem(MODE_KEY) === "tree" ? "tree" : "list");
const filesPos = ref<"left" | "right">(appStorage.getItem(POS_KEY) === "left" ? "left" : "right");
const expandEpoch = ref(0);
const focusPath = ref("");
const menu = ref<{ x: number; y: number } | null>(null);

function remember(key: string, value: string) {
  appStorage.setItem(key, value);
}

const menuItems = computed<ContextMenuItem[]>(() => [
  { id: "expand", label: t("inbox.changes.expandAll") },
  { id: "wrap", label: t("inbox.changes.wordWrap"), checked: wordWrap.value },
  { type: "sep" },
  { id: "inline", label: t("inbox.changes.diffInline"), checked: !sideBySide.value },
  { id: "side", label: t("inbox.changes.diffSide"), checked: sideBySide.value },
  { type: "sep" },
  { id: "files", label: t("inbox.changes.showFiles"), checked: filesOpen.value },
  { id: "list", label: t("inbox.changes.filesList"), checked: filesMode.value === "list" },
  { id: "tree", label: t("inbox.changes.filesTree"), checked: filesMode.value === "tree" },
  { id: "pos-left", label: t("inbox.changes.filesLeft"), checked: filesPos.value === "left" },
  { id: "pos-right", label: t("inbox.changes.filesRight"), checked: filesPos.value === "right" },
]);

type FileRow = { key: string; workspaceId: string; depth: number; name: string; path: string; directory: boolean };
type DirNode = { dirs: Map<string, DirNode>; files: string[] };

function treeRows(workspaceId: string, list: ScmOpenTarget[]): FileRow[] {
  const root: DirNode = { dirs: new Map(), files: [] };
  for (const file of list) {
    const parts = file.path.split("/");
    let node = root;
    for (const part of parts.slice(0, -1)) {
      let next = node.dirs.get(part);
      if (!next) {
        next = { dirs: new Map(), files: [] };
        node.dirs.set(part, next);
      }
      node = next;
    }
    node.files.push(file.path);
  }
  const flat: FileRow[] = [];
  const walk = (node: DirNode, prefix: string, depth: number) => {
    for (const [name, child] of node.dirs) {
      const path = prefix ? `${prefix}/${name}` : name;
      flat.push({ key: `${workspaceId}:dir:${path}`, workspaceId, depth, name, path, directory: true });
      walk(child, path, depth + 1);
    }
    for (const filePath of node.files) {
      flat.push({ key: `${workspaceId}:file:${filePath}`, workspaceId, depth, name: fileNameOf(filePath), path: filePath, directory: false });
    }
  };
  walk(root, "", 0);
  return flat;
}

const rows = computed<FileRow[]>(() => {
  if (filesMode.value === "list") {
    return targets.value.map((file) => ({
      key: `${file.workspaceId}:file:${file.path}`,
      workspaceId: file.workspaceId,
      depth: 0,
      name: fileNameOf(file.path),
      path: file.path,
      directory: false,
    }));
  }
  const byWorkspace = new Map<string, ScmOpenTarget[]>();
  for (const target of targets.value) {
    const list = byWorkspace.get(target.workspaceId) ?? [];
    list.push(target);
    byWorkspace.set(target.workspaceId, list);
  }
  return [...byWorkspace].flatMap(([workspaceId, list]) => treeRows(workspaceId, list));
});

/** 无更改时不拆文件列表栏，避免主区与侧栏各显示一遍空状态。 */
const showFilesPane = computed(() => filesOpen.value && files.value.length > 0);

let loadTicket = 0;

async function load() {
  if (!props.projectId) {
    files.value = [];
    targets.value = [];
    return;
  }
  const ticket = ++loadTicket;
  loading.value = true;
  try {
    const repos = await backend.listProjectGitStatus(props.projectId);
    if (ticket !== loadTicket) return;
    const next: ScmOpenTarget[] = [];
    const seen = new Set<string>();
    for (const repo of repos ?? []) {
      const groups = scmGroups(repo.changes ?? []);
      for (const group of GROUP_ORDER) {
        for (const file of groups[group]) {
          const key = `${repo.workspaceId}\n${file.path}`;
          if (seen.has(key)) continue;
          seen.add(key);
          next.push({
            workspaceId: repo.workspaceId,
            path: file.path,
            group,
            status: scmResourceLetter(file, group),
          });
        }
      }
    }
    targets.value = next;
    files.value = next.map((target) => stubCommitDiffFile(target));
  } catch {
    if (ticket !== loadTicket) return;
    files.value = [];
    targets.value = [];
  } finally {
    if (ticket === loadTicket) loading.value = false;
  }
}

async function loadUncommittedFile(file: CommitDiffFile): Promise<CommitDiffFile> {
  const target = targets.value.find((item) => item.path === file.path);
  if (!target) throw new Error(file.path);
  const diff = await loadScmDiff(target, {
    readWorktree: async (path) => {
      try {
        const next = await backend.readWorkspaceFile(target.workspaceId, path);
        return {
          content: next.content,
          language: next.language,
          media: next.media,
        };
      } catch (cause) {
        if (cause instanceof backend.FileMissingError) return null;
        throw cause;
      }
    },
    readIndex: async (path) => {
      const next = await backend.gitIndexFile(target.workspaceId, path);
      return { content: next.content, binary: next.binary };
    },
    readRevision: async (revision, path) => {
      const next = await backend.gitRevisionFile(target.workspaceId, revision, path);
      return { content: next.content, binary: next.binary };
    },
  });
  return {
    ...file,
    original: diff.original,
    modified: diff.modified,
    language: diff.language,
    binary: diff.binary,
    loaded: true,
  };
}

function patchUncommittedFile(file: CommitDiffFile) {
  files.value = files.value.map((item) => (item.path === file.path ? file : item));
}

let draggingRow = "";

function dragFile(row: FileRow, event: PointerEvent) {
  const clearDrag = () => requestAnimationFrame(() => { draggingRow = ""; });
  beginWorkspaceFilePointerDrag(event, {
    workspaceId: row.workspaceId,
    path: row.path,
    isDirectory: row.directory,
  }, {
    label: row.name,
    onStart: () => { draggingRow = row.key; },
    onDrop: (file, zone) => {
      clearDrag();
      if (zone === "composer") emit("attach-file", file);
    },
    onCancel: clearDrag,
  });
}

function pickFile(row: FileRow) {
  if (row.directory || draggingRow === row.key) return;
  focusPath.value = row.path;
}

function openMenu(event: MouseEvent) {
  const button = event.currentTarget;
  if (!(button instanceof HTMLElement)) return;
  const rect = button.getBoundingClientRect();
  menu.value = { x: rect.left, y: rect.bottom };
}

function onMenu(id: string) {
  const keepsOpen = id !== "expand";
  if (!keepsOpen) menu.value = null;
  if (id === "expand") {
    expandEpoch.value += 1;
    return;
  }
  if (id === "wrap") {
    wordWrap.value = !wordWrap.value;
    remember(WRAP_KEY, wordWrap.value ? "1" : "0");
    return;
  }
  if (id === "inline" || id === "side") {
    sideBySide.value = id === "side";
    remember(SIDE_KEY, sideBySide.value ? "1" : "0");
    return;
  }
  if (id === "files") {
    filesOpen.value = !filesOpen.value;
    remember(FILES_KEY, filesOpen.value ? "1" : "0");
    return;
  }
  if (id === "list" || id === "tree") {
    filesMode.value = id;
    remember(MODE_KEY, id);
    return;
  }
  if (id === "pos-left" || id === "pos-right") {
    filesPos.value = id === "pos-left" ? "left" : "right";
    remember(POS_KEY, filesPos.value);
  }
}

onMounted(() => {
  void load();
});

watch(() => props.projectId, () => {
  void load();
});

defineExpose({ refresh: load });
</script>

<template>
  <section class="uncommitted-changes" :class="{ 'files-left': showFilesPane && filesPos === 'left' }">
    <header class="uncommitted-changes-bar">
      <strong>{{ t("inbox.tool.uncommitted") }}</strong>
      <UiButton variant="ghost" size="icon" :tip="t('inbox.changes.menu')" @click="openMenu">
        <Codicon name="ellipsis" :size="16" />
      </UiButton>
    </header>
    <div class="uncommitted-changes-body">
      <div class="uncommitted-changes-diff">
        <p v-if="loading" class="tree-empty">{{ t("scm.loadingStatus") }}</p>
        <p v-else-if="!files.length" class="tree-empty">{{ t("inbox.changes.empty") }}</p>
        <CommitMultiDiffEditor
          v-else
          diff-id="uncommitted"
          :files="files"
          :theme="theme"
          :side-by-side="sideBySide"
          :word-wrap="wordWrap"
          :expand-epoch="expandEpoch"
          :focus-path="focusPath"
          :load-file="loadUncommittedFile"
          @update-file="patchUncommittedFile"
          @update-files="files = $event"
        />
      </div>
      <aside
        v-if="showFilesPane"
        class="uncommitted-changes-files vs-scroll"
        :style="{ width: `${sideWidth}px` }"
      >
        <div
          class="inbox-files-resize"
          role="separator"
          aria-orientation="vertical"
          :aria-label="t('inbox.tool.resize')"
          @pointerdown="emit('resize-side', $event, filesPos === 'left')"
        />
        <button
          v-for="row in rows"
          :key="row.key"
          type="button"
          class="uncommitted-changes-file"
          :class="{ active: !row.directory && row.path === focusPath }"
          :style="{ paddingLeft: `${8 + row.depth * 12}px` }"
          @pointerdown="dragFile(row, $event)"
          @click="pickFile(row)"
        >
          <FileTypeIcon :name="row.name" :directory="row.directory" />
          <span>{{ row.name }}</span>
        </button>
      </aside>
    </div>
    <ContextMenu
      v-if="menu"
      fit
      :x="menu.x"
      :y="menu.y"
      :items="menuItems"
      @select="onMenu"
      @close="menu = null"
    />
  </section>
</template>
