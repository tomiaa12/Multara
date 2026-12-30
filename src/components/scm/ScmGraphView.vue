<script setup lang="ts">
import { appStorage } from "../../utils/safe-storage";
import { computed, nextTick, ref, watch } from "vue";
import type { GitCommitFile, GitHistoryItem, GitRepositoryStatus, Workspace } from "../../domain/types";
import { copyText } from "../../utils/clipboard";
import Codicon from "../ui/Codicon.vue";
import ContextMenu from "../ui/ContextMenu.vue";
import FileTypeIcon from "../FileTypeIcon.vue";
import UiButton from "../ui/UiButton.vue";
import UiPane from "../ui/UiPane.vue";
import UiTooltip from "../ui/UiTooltip.vue";
import * as backend from "../../services/backend";
import { fileNameOf } from "../workbench/workspace-mode";
import {
  historyCircleColor,
  historyCircleIndex,
  historyColorMap,
  historyGraph,
  historyGraphRails,
  historyRefBadges,
  historyRowGraphWidth,
  HISTORY_REF_ICON,
  isHistoryHead,
  layoutHistoryGraph,
  SCM_LANE_HEIGHT,
  SCM_LANE_WIDTH,
  type HistoryGraphRow,
} from "../workbench/scm-history";
import type { ScmOpenChangesPayload, ScmOpenTarget } from "../workbench/scm-groups";
import GitStatusBadge from "../workbench/GitStatusBadge.vue";
import ScmInspectBranchPicker from "./ScmInspectBranchPicker.vue";
import { gitStatusClass } from "../workbench/tree-git-status";
import { t } from "../../i18n";

const props = withDefaults(defineProps<{
  workspaces: Workspace[];
  workspaceId: string;
  epoch: number;
  live?: boolean;
  branch?: string;
  upstream?: string | null;
  repositories?: GitRepositoryStatus[];
  pinned?: boolean;
}>(), {
  repositories: () => [],
  pinned: false,
});
const emit = defineEmits<{
  open: [target: ScmOpenTarget];
  openChanges: [payload: ScmOpenChangesPayload];
  error: [message: string];
  updated: [];
  selectWorkspace: [id: string];
  togglePin: [];
}>();

const menu = ref<{
  x: number;
  y: number;
  commit: GitHistoryItem;
  row: HistoryGraphRow;
  file?: GitCommitFile;
} | null>(null);

const menuItems = computed(() => menu.value?.file
  ? [{ id: "open-file", label: t("scm.graph.openFile") }]
  : [
      { id: "changes", label: t("scm.graph.openChanges") },
      { type: "sep" as const },
      { id: "detach", label: t("scm.graph.detachCheckout") },
      { id: "branch", label: t("scm.graph.createBranch") },
      { id: "tag", label: t("scm.graph.createTag") },
      { id: "cherry-pick", label: t("scm.graph.cherryPick") },
      { type: "sep" as const },
      { id: "copy-hash", label: t("scm.graph.copyHash") },
      { id: "copy-message", label: t("scm.graph.copyMessage") },
    ]);

const previewHistory: GitHistoryItem[] = [
  { hash: "h1", parents: ["h2"], subject: "修改图片资源", author: "Ada", committedAt: "", refs: ["HEAD -> feat/demo", "origin/feat/demo"] },
  { hash: "h2", parents: ["h3", "h4"], subject: "Merge branch 'hotfix/user'", author: "Ada", committedAt: "", refs: [] },
  { hash: "h4", parents: ["h5"], subject: "修正标题文字颜色", author: "Bo", committedAt: "", refs: ["hotfix/user"] },
  { hash: "h3", parents: ["h5"], subject: "feat: 登录页视觉验收", author: "Cy", committedAt: "", refs: ["origin/main"] },
  { hash: "h5", parents: [], subject: "补充公募交易文件", author: "Ada", committedAt: "", refs: ["main"] },
];

const PAGE = 40;
const collapsed = ref(appStorage.getItem("multara.scm.graphCollapsed") === "1");
const graphExpanded = computed({
  get: () => !collapsed.value,
  set: (value: boolean) => {
    collapsed.value = !value;
    if (!collapsed.value && !items.value.length) void load(true);
  },
});
const items = ref<GitHistoryItem[]>([]);
const hasMore = ref(false);
const loading = ref(false);
const openHash = ref("");
const filesByHash = ref<Record<string, GitCommitFile[]>>({});
const filesLoading = ref("");

const colorMap = computed(() => historyColorMap(props.branch, props.upstream));
const rows = computed(() => layoutHistoryGraph(items.value, colorMap.value));
const paneTitle = computed(() => {
  const title = t("scm.graph.title");
  return props.pinned ? t("scm.inspect.pinnedTitle", { title }) : title;
});
const showWorkspacePicker = computed(() =>
  props.workspaces.some((item) => item.kind === "git"),
);

function rowBadges(row: HistoryGraphRow) {
  return historyRefBadges(row.commit, historyCircleColor(row), colorMap.value);
}

watch([() => props.workspaceId, () => props.epoch, () => props.live], () => {
  items.value = [];
  hasMore.value = false;
  openHash.value = "";
  filesByHash.value = {};
  if (props.live === false) {
    items.value = previewHistory;
    return;
  }
  if (props.workspaceId && !collapsed.value) void load(true);
}, { immediate: true });

let historyTicket = 0;

async function load(reset: boolean) {
  const workspaceId = props.workspaceId;
  if (!workspaceId || props.live === false) return;
  const ticket = ++historyTicket;
  loading.value = true;
  try {
    const page = await backend.gitLog(workspaceId, reset ? 0 : items.value.length, PAGE);
    if (ticket !== historyTicket) return;
    items.value = reset ? page.items : [...items.value, ...page.items];
    hasMore.value = page.hasMore;
  } catch (cause) {
    if (ticket !== historyTicket) return;
    emit("error", cause instanceof Error ? cause.message : String(cause));
  } finally {
    if (ticket === historyTicket) loading.value = false;
  }
}

function openMenu(event: MouseEvent, row: HistoryGraphRow, file?: GitCommitFile) {
  event.preventDefault();
  event.stopPropagation();
  menu.value = { x: event.clientX, y: event.clientY, commit: row.commit, row, file };
}

async function onMenu(id: string) {
  const current = menu.value;
  menu.value = null;
  if (!current) return;
  if (id === "open-file" && current.file) {
    openFile(current.row, current.file);
    return;
  }
  if (id === "changes") {
    void openChanges(current.row);
    return;
  }
  if (id === "copy-hash" || id === "copy-message") {
    const text = id === "copy-hash" ? current.commit.hash : current.commit.subject;
    await copyText(text);
    return;
  }
  const promptLabel = id === "branch" ? t("scm.graph.branchNamePrompt") : t("scm.graph.tagNamePrompt");
  const name = id === "branch" || id === "tag" ? window.prompt(promptLabel)?.trim() ?? "" : "";
  if ((id === "branch" || id === "tag") && !name) return;
  try {
    await backend.gitGraphCommitAction(props.workspaceId, id, current.commit.hash, name);
    emit("updated");
  } catch (cause) {
    emit("error", cause instanceof Error ? cause.message : String(cause));
  }
}

async function toggleCommit(hash: string) {
  if (openHash.value === hash) {
    openHash.value = "";
    return;
  }
  openHash.value = hash;
  await ensureCommitFiles(hash);
}

function openFile(row: HistoryGraphRow, file: GitCommitFile) {
  emit("open", {
    workspaceId: props.workspaceId,
    path: file.path,
    group: "commit",
    commit: row.commit.hash,
    parent: row.commit.parents[0] ?? null,
    status: file.status,
  });
}

async function ensureCommitFiles(hash: string) {
  if (filesByHash.value[hash] || !props.workspaceId) return filesByHash.value[hash] ?? [];
  const workspaceId = props.workspaceId;
  filesLoading.value = hash;
  try {
    const files = await backend.gitCommitFiles(workspaceId, hash);
    filesByHash.value = { ...filesByHash.value, [hash]: files };
    return files;
  } catch (cause) {
    emit("error", cause instanceof Error ? cause.message : String(cause));
    return [];
  } finally {
    filesLoading.value = "";
  }
}

/** 「打开更改」：一个 MultiDiff tab，标题为 `hash - subject`（不展开行内文件列表） */
async function openChanges(row: HistoryGraphRow) {
  const hash = row.commit.hash;
  const files = await ensureCommitFiles(hash);
  if (!files.length) return;
  const parent = row.commit.parents[0] ?? null;
  const shortHash = hash.slice(0, 7);
  const subject = row.commit.subject || shortHash;
  emit("openChanges", {
    workspaceId: props.workspaceId,
    title: `${shortHash} - ${subject}`,
    commit: hash,
    parent,
    targets: files.map((file) => ({
      workspaceId: props.workspaceId,
      path: file.path,
      group: "commit" as const,
      commit: hash,
      parent,
      status: file.status,
    })),
  });
}

function dotX(index: number) {
  return SCM_LANE_WIDTH * (index + 1);
}

function rowGraphWidth(row: HistoryGraphRow) {
  return historyRowGraphWidth(row);
}

function dotClass(hole: boolean, color: number) {
  return hole ? `scm-graph-dot is-hole scm-lane-${color}` : `scm-graph-dot scm-lane-${color}`;
}

function letter(status: string) {
  return status === "?" ? "U" : status || "M";
}

function commitMatches(hash: string, needle: string) {
  return hash === needle || hash.startsWith(needle) || needle.startsWith(hash);
}

async function revealCommit(hash: string) {
  const needle = hash.trim();
  if (!needle) return;
  collapsed.value = false;
  if (props.live === false) {
    const preview = previewHistory.find((item) => commitMatches(item.hash, needle));
    openHash.value = preview?.hash ?? "";
    await nextTick();
    scrollToCommit(openHash.value || needle);
    return;
  }
  if (!items.value.length) await load(true);
  let found = items.value.find((item) => commitMatches(item.hash, needle));
  while (!found && hasMore.value) {
    await load(false);
    found = items.value.find((item) => commitMatches(item.hash, needle));
  }
  openHash.value = found?.hash ?? "";
  if (found) await ensureCommitFiles(found.hash);
  await nextTick();
  scrollToCommit(found?.hash ?? needle);
}

function scrollToCommit(hash: string) {
  if (!hash) return;
  document
    .querySelector<HTMLElement>(`.scm-history[data-commit-hash="${CSS.escape(hash)}"]`)
    ?.scrollIntoView({ block: "nearest" });
}

defineExpose({ revealCommit });
</script>

<template>
  <UiPane
    v-model:expanded="graphExpanded"
    :title="paneTitle"
    storage-key="multara.scm.graphCollapsed"
    size-key="multara.scm.graphSize"
    :default-size="200"
    :min-body="120"
    :actions-visible="pinned"
  >
    <template #title-extra>
      <div v-if="showWorkspacePicker" class="scm-graph-workspace-wrap" @click.stop @keydown.stop>
        <ScmInspectBranchPicker
          class="scm-graph-workspace"
          :workspace-id="workspaceId"
          :workspaces="workspaces"
          :repositories="repositories"
          :pinned="pinned"
          @update:workspace-id="emit('selectWorkspace', $event)"
        />
      </div>
    </template>
    <template #actions>
      <UiButton
        variant="ghost"
        size="icon"
        :tip="pinned ? t('scm.inspect.unpinWorkspace') : t('scm.inspect.pinWorkspace')"
        :aria-pressed="pinned ? 'true' : 'false'"
        @click="emit('togglePin')"
      >
        <Codicon :name="pinned ? 'pinned' : 'pin'" />
      </UiButton>
      <UiButton
        v-if="live !== false"
        variant="ghost"
        size="icon"
        :tip="t('scm.graph.refresh')"
        :disabled="loading"
        @click="load(true)"
      >
        <Codicon v-if="loading" name="loading" class="codicon-modifier-spin" />
        <Codicon v-else name="refresh" />
      </UiButton>
    </template>
    <div class="scm-graph-body">
      <p v-if="loading && !rows.length" class="tree-empty">{{ t('scm.graph.loadingCommits') }}</p>
      <p v-else-if="!rows.length" class="tree-empty">{{ t('scm.graph.noCommits') }}</p>
      <div
        v-for="row in rows"
        :key="row.commit.hash"
        class="scm-history"
        :data-commit-hash="row.commit.hash"
        :class="{ 'is-head': isHistoryHead(row.commit), 'is-open': openHash === row.commit.hash }"
      >
        <div
          class="scm-history-row"
          :class="{ 'is-current': isHistoryHead(row.commit), 'is-selected': openHash === row.commit.hash }"
          role="button"
          tabindex="0"
          :title="`${row.commit.subject}\n${row.commit.author}`"
          @click="toggleCommit(row.commit.hash)"
          @keydown.enter.prevent="toggleCommit(row.commit.hash)"
          @keydown.space.prevent="toggleCommit(row.commit.hash)"
          @contextmenu="openMenu($event, row)"
        >
          <span class="scm-history-graph" :class="{ 'is-current': isHistoryHead(row.commit) }">
            <svg class="scm-history-lane" :width="rowGraphWidth(row)" :height="SCM_LANE_HEIGHT" aria-hidden="true">
              <path
                v-for="(path, index) in historyGraph(row, openHash === row.commit.hash).paths"
                :key="`p-${index}`"
                :class="`scm-lane scm-lane-${path.color}`"
                :d="path.d"
                :stroke-width="path.width"
              />
              <circle
                v-for="(dot, index) in historyGraph(row, openHash === row.commit.hash).dots"
                :key="`d-${index}`"
                :class="dotClass(dot.hole, dot.color)"
                :cx="dotX(dot.index)"
                :cy="SCM_LANE_WIDTH"
                :r="dot.r"
              />
            </svg>
          </span>
          <span class="scm-history-copy">
            <span class="scm-history-subject">{{ row.commit.subject || row.commit.hash.slice(0, 7) }}</span>
            <span v-if="row.commit.author" class="scm-history-author">{{ row.commit.author }}</span>
          </span>
          <span class="scm-history-refs">
            <template v-for="badge in rowBadges(row)" :key="badge.key">
              <UiTooltip :content="badge.title">
                <em :class="`scm-ref scm-lane-${badge.color}`">
                  <span v-if="badge.count" class="scm-ref-count">{{ badge.count }}</span>
                  <Codicon :name="HISTORY_REF_ICON[badge.kind]" :size="12" />
                  <span v-if="badge.name" class="scm-ref-name">{{ badge.name }}</span>
                </em>
              </UiTooltip>
            </template>
          </span>
          <span class="scm-history-actions" @click.stop @mousedown.stop>
            <UiButton
              variant="ghost"
              size="icon"
              :tip="t('scm.graph.openChanges')"
              @click.stop="openChanges(row)"
            >
              <Codicon name="diff-multiple" :size="12" />
            </UiButton>
          </span>
        </div>
        <div v-if="openHash === row.commit.hash" class="scm-history-files">
          <p v-if="filesLoading === row.commit.hash" class="tree-empty">{{ t('scm.graph.loadingFiles') }}</p>
          <div
            v-for="file in filesByHash[row.commit.hash] ?? []"
            :key="file.path"
            class="scm-history-file"
          >
            <span class="scm-history-graph">
              <svg class="scm-history-lane" :width="rowGraphWidth(row)" :height="SCM_LANE_HEIGHT" aria-hidden="true">
                <path
                  v-for="(path, index) in historyGraphRails(row.output, historyCircleIndex(row))"
                  :key="`r-${index}`"
                  :class="`scm-lane scm-lane-${path.color}`"
                  :d="path.d"
                  :stroke-width="path.width"
                />
              </svg>
            </span>
            <button
              type="button"
              class="scm-file"
              :class="gitStatusClass(letter(file.status))"
              @click="openFile(row, file)"
              @contextmenu="openMenu($event, row, file)"
            >
              <FileTypeIcon :name="fileNameOf(file.path)" />
              <span class="scm-file-label">
                <span class="scm-file-name">{{ fileNameOf(file.path) }}</span>
                <UiTooltip :content="file.path">
                  <span class="scm-file-path">{{ file.path }}</span>
                </UiTooltip>
              </span>
              <GitStatusBadge :letter="letter(file.status)" />
            </button>
          </div>
        </div>
      </div>
      <UiButton
        v-if="hasMore"
        size="small"
        :disabled="loading"
        @click="load(false)"
      >
        {{ t('scm.graph.loadMore') }}
      </UiButton>
    </div>
    <ContextMenu
      v-if="menu"
      :x="menu.x"
      :y="menu.y"
      :items="menuItems"
      @close="menu = null"
      @select="onMenu"
    />
  </UiPane>
</template>
