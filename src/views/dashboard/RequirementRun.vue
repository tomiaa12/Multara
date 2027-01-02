<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { ChevronLeft, Plus, Search } from "@lucide/vue";
import { createDragFrame } from "../../ui/drag-frame";
import { LIST_DETAIL_MODE, type ListDetailMode, useListDetail } from "../../ui/list-detail";
import { useViewport } from "../../ui/viewport";
import ChatPanel from "../../components/ChatPanel.vue";
import RequirementRunMenu from "../../components/dashboard/RequirementRunMenu.vue";
import ContextMenu, { type ContextMenuItem } from "../../components/ui/ContextMenu.vue";
import SegmentedTabs from "../../components/ui/SegmentedTabs.vue";
import type { EditorSelectionContext } from "../../domain/types";
import { isWorkflowNodeSession } from "../../domain/workflow";
import { t } from "../../i18n";
import { useAppStore } from "../../stores/app";
import InboxToolRail from "../inbox/InboxToolRail.vue";
import {
  matchesHomeFilter,
  orderHomeProjects,
  type HomeProject,
} from "./project-home";
import { RUN_RAIL_MAX, RUN_RAIL_MIN, readRunRail, requestedRunProjectId, writeRunRail } from "./requirement-home-mode";
import { applyStoredOrder, runMenuOrder } from "./requirement-run-menu";

const props = defineProps<{
  rows: HomeProject[];
  tabs: { id: string; label: string; count?: number; pinCount?: boolean }[];
  error: string;
  mode: string;
}>();

const emit = defineEmits<{
  "switch-mode": [value: string];
  create: [];
  open: [row: HomeProject];
  edit: [id: string, name: string, note: string];
  archive: [id: string, archived: boolean];
  remove: [id: string, name: string];
  "add-workspace": [id: string];
  "manage-workspaces": [row: HomeProject];
  layout: [payload: { content: boolean; files: boolean; width: number; terminal: boolean }];
  rail: [width: number];
  /** 列表 / 详情布局模式，外层容器据此只显示一栏 */
  pane: [mode: ListDetailMode];
  "edit-statuses": [];
}>();

const store = useAppStore();

const rail = ref<{ openWorkspaceFile: (workspaceId: string, path: string, startLine?: number) => void } | null>(null);

function onReviewFile(file: { workspaceId: string; filePath: string }) {
  rail.value?.openWorkspaceFile(file.workspaceId, file.filePath);
}
const filter = ref("all");
const query = ref("");
const selectedId = ref<string | null>(null);
const menuFollowsSession = ref(false);
const viewport = useViewport();
const { mode: paneMode, back: backToList } = useListDetail(selectedId, { allowSplitOnMedium: true });
const railResizable = computed(() => paneMode.value === LIST_DETAIL_MODE.split && !viewport.touch.value && !viewport.isNarrow.value);
const chatPanel = ref<{ focus: () => void; insertChip: (context: EditorSelectionContext) => void } | null>(null);
const pickedWorkspaceId = ref("");
const statusMenuAt = ref<{ x: number; y: number } | null>(null);
const railWidth = ref(readRunRail());
const headEl = ref<HTMLElement | null>(null);
const createMeasure = ref<HTMLElement | null>(null);
const createCompact = ref(false);
let createLockWidth = 0;
let headObserver: ResizeObserver | null = null;

const modeTabs = computed(() => [
  { id: "code", label: t("dashboard.mode.code") },
  { id: "run", label: t("dashboard.mode.run") },
]);

const visible = computed(() =>
  applyStoredOrder(
    orderHomeProjects(
      props.rows.filter((row) => matchesHomeFilter(row, filter.value, query.value)),
      filter.value,
    ),
    runMenuOrder.value,
  ),
);

const menu = ref<{ x: number; y: number; row: HomeProject } | null>(null);

const selected = computed(() => props.rows.find((row) => row.id === selectedId.value) ?? null);

const menuSessionId = computed(() => {
  if (!menuFollowsSession.value || !selectedId.value) return "";
  const session = store.data?.sessions.find((item) => item.id === store.activeSessionId);
  return session?.projectId === selectedId.value ? session.id : "";
});

const sessionId = computed(() => {
  const projectId = selected.value?.id;
  if (!projectId) return "";
  const taskIds = new Set((store.data?.tasks ?? []).map((task) => task.sessionId));
  const sessions = (store.data?.sessions ?? []).filter(
    (item) => item.projectId === projectId && !taskIds.has(item.id) && !isWorkflowNodeSession(item.id),
  );
  if (sessions.some((item) => item.id === store.activeSessionId)) return store.activeSessionId;
  const remembered = store.lastActiveSessionId(projectId);
  if (remembered && sessions.some((item) => item.id === remembered)) return remembered;
  return sessions[0]?.id ?? "";
});

// 与编码模式一致：有会话专属 workspace（如合并冲突临时库）时只展示专属，不再并上原工作区。
const toolWorkspaces = computed(() => {
  if (!sessionId.value) {
    return (store.data?.workspaces ?? []).filter(
      (item) => item.projectId === selected.value?.id && !item.sessionId,
    );
  }
  return store.sessionWorkspaces(sessionId.value);
});

const activeWorkspace = computed(() =>
  toolWorkspaces.value.find((item) => item.id === pickedWorkspaceId.value) ?? toolWorkspaces.value[0] ?? null,
);

const menuItems = computed<ContextMenuItem[]>(() => {
  const row = menu.value?.row;
  if (!row) return [];
  const openable = row.workspaces.length > 0 && !store.isProjectPreparing(row.id);
  // 与编码模式「项目」列一致：有项目或有正在准备的项目才能打开管理弹窗
  const hasProjects = row.workspaces.length > 0 || store.workspaceJobs.some((job) => job.projectId === row.id);
  return [
    { id: "open", label: t("dashboard.menu.openWorkbench"), disabled: !openable },
    { type: "sep" },
    { id: "edit", label: t("dashboard.edit") },
    { id: "manage", label: t("dashboard.menu.manageProjects"), disabled: !hasProjects },
    { id: "add", label: t("dashboard.menu.addProject") },
    { id: "archive", label: row.archived ? t("dashboard.unarchive") : t("dashboard.menu.archive") },
    { type: "sep" },
    { id: "delete", label: t("dashboard.delete") },
  ];
});

watch(() => props.tabs.map((tab) => tab.id).join("|"), () => {
  if (!props.tabs.some((tab) => tab.id === filter.value)) filter.value = "all";
});

watch(paneMode, (mode) => emit("pane", mode), { immediate: true });
// 单栏时不自动补选首项，否则一进页面就跳到详情
watch([visible, paneMode], ([list, mode]) => {
  if (list.some((row) => row.id === selectedId.value)) return;
  selectedId.value = mode === LIST_DETAIL_MODE.split ? list[0]?.id ?? null : null;
  menuFollowsSession.value = false;
}, { immediate: true });

watch(selectedId, () => {
  pickedWorkspaceId.value = "";
});

async function focusChat() {
  await nextTick();
  // 触屏上聚焦会立刻弹出软键盘挡住内容
  if (!viewport.touch.value) chatPanel.value?.focus();
}

/** 用户点需求：只选中一级，不选中二级对话。展开收起由菜单按文件夹行处理。 */
async function selectProject(id: string) {
  selectedId.value = id;
  menuFollowsSession.value = false;
  await focusChat();
}

watch([requestedRunProjectId, () => props.rows], ([id, rows]) => {
  if (!id || !rows.length) return;
  requestedRunProjectId.value = null;
  const row = rows.find((item) => item.id === id);
  if (!row) return;
  if (!matchesHomeFilter(row, filter.value, query.value)) {
    filter.value = row.archived ? "archived" : "all";
    query.value = "";
  }
  void selectProject(id);
}, { immediate: true });

async function selectSession(projectId: string, sessionId: string) {
  selectedId.value = projectId;
  menuFollowsSession.value = true;
  store.addOpenSessionTab(projectId, sessionId);
  await store.selectSession(sessionId);
  await focusChat();
}

function onChatActivateSession(sessionId: string) {
  const session = store.data?.sessions.find((item) => item.id === sessionId);
  if (!session?.projectId) return;
  selectedId.value = session.projectId;
  menuFollowsSession.value = true;
}

const statusMenuItems = computed<ContextMenuItem[]>(() => [
  { id: "edit", label: t("dashboard.status.edit") },
]);

function onStatusContext(event: MouseEvent) {
  event.preventDefault();
  menu.value = null;
  statusMenuAt.value = { x: event.clientX, y: event.clientY };
}

function onStatusMenu(id: string) {
  statusMenuAt.value = null;
  if (id === "edit") emit("edit-statuses");
}

function onRowContext(row: HomeProject, event: MouseEvent) {
  event.preventDefault();
  statusMenuAt.value = null;
  selectedId.value = row.id;
  menu.value = { x: event.clientX, y: event.clientY, row };
}

function onMenu(id: string) {
  const row = menu.value?.row;
  menu.value = null;
  if (!row) return;
  if (id === "open") emit("open", row);
  if (id === "edit") emit("edit", row.id, row.name, row.note);
  if (id === "manage") emit("manage-workspaces", row);
  if (id === "add") emit("add-workspace", row.id);
  if (id === "archive") emit("archive", row.id, row.archived);
  if (id === "delete") emit("remove", row.id, row.name);
}

function fitCreate() {
  const head = headEl.value;
  const title = head?.querySelector("h1");
  const measure = createMeasure.value;
  if (!head || !(title instanceof HTMLElement) || !measure) return;
  const overflow = title.scrollWidth - title.clientWidth;
  if (!createCompact.value) {
    if (overflow > 1) {
      createCompact.value = true;
      createLockWidth = head.clientWidth;
    }
    return;
  }
  if (head.clientWidth <= createLockWidth) return;
  const button = head.querySelector(".req-run-create");
  const gap = button instanceof HTMLElement ? Number.parseFloat(getComputedStyle(button).columnGap) || 0 : 0;
  if (title.clientWidth - title.scrollWidth < measure.offsetWidth + gap) return;
  createCompact.value = false;
}

function beginRailResize(event: PointerEvent) {
  const handle = event.currentTarget;
  if (!(handle instanceof HTMLElement)) return;
  event.preventDefault();
  handle.setPointerCapture(event.pointerId);
  const startX = event.clientX;
  const startWidth = railWidth.value;
  document.body.classList.add("is-resizing-panels");
  const drag = createDragFrame();
  const move = (moveEvent: PointerEvent) => {
    const next = Math.min(RUN_RAIL_MAX, Math.max(RUN_RAIL_MIN, startWidth + (moveEvent.clientX - startX)));
    drag.schedule(() => {
      railWidth.value = next;
      emit("rail", next);
    });
  };
  const finish = () => {
    handle.removeEventListener("pointermove", move);
    handle.removeEventListener("pointerup", finish);
    handle.removeEventListener("pointercancel", finish);
    drag.flush();
    if (handle.hasPointerCapture(event.pointerId)) handle.releasePointerCapture(event.pointerId);
    document.body.classList.remove("is-resizing-panels");
    railWidth.value = writeRunRail(railWidth.value);
    emit("rail", railWidth.value);
    fitCreate();
  };
  handle.addEventListener("pointermove", move);
  handle.addEventListener("pointerup", finish);
  handle.addEventListener("pointercancel", finish);
}

onMounted(() => {
  emit("rail", railWidth.value);
  fitCreate();
  const head = headEl.value;
  if (!head) return;
  headObserver = new ResizeObserver(() => fitCreate());
  headObserver.observe(head);
});

onBeforeUnmount(() => {
  headObserver?.disconnect();
  headObserver = null;
});
</script>

<template>
  <aside class="inbox-rail req-run-rail">
    <header>
      <div ref="headEl" class="req-run-head">
        <h1>{{ t("dashboard.title") }}</h1>
        <UiButton
          class="req-run-create"
          variant="primary"
          :size="createCompact ? 'icon' : undefined"
          :tip="createCompact ? t('dashboard.create') : ''"
          @click="emit('create')"
        >
          <Plus :size="15" />
          <span v-if="!createCompact">{{ t("dashboard.create") }}</span>
        </UiButton>
        <span ref="createMeasure" class="req-run-create-measure" aria-hidden="true">{{ t("dashboard.create") }}</span>
      </div>
      <div v-if="error" class="error-card">{{ error }}</div>
      <div class="req-run-filters">
        <div class="req-mode-row">
          <span class="req-mode-label">{{ t("dashboard.modeLabel") }}</span>
          <SegmentedTabs
            :model-value="mode"
            :label="t('dashboard.modeLabel')"
            :items="modeTabs"
            @update:model-value="emit('switch-mode', $event)"
          />
        </div>
        <div class="req-status-line" @contextmenu="onStatusContext">
          <SegmentedTabs v-model="filter" :label="t('dashboard.filterLabel')" :items="tabs" />
        </div>
        <label class="ds-search">
          <Search :size="14" />
          <UiInput v-model="query" type="search" :placeholder="t('dashboard.search')" />
        </label>
      </div>
    </header>
    <RequirementRunMenu
      v-if="visible.length"
      :rows="visible"
      :selected-id="selectedId"
      :active-session-id="menuSessionId"
      @select-project="selectProject"
      @select-session="selectSession"
      @context="onRowContext"
    />
    <div v-else class="ds-empty inbox-rail-empty">
      <h3>{{ t("dashboard.noMatch") }}</h3>
      <p>{{ t("dashboard.noMatchHint") }}</p>
    </div>
    <div
      v-if="railResizable"
      class="panel-resize-handle req-run-rail-resize"
      role="separator"
      :aria-label="t('app.resizeSidebar')"
      aria-orientation="vertical"
      :aria-valuemin="RUN_RAIL_MIN"
      :aria-valuemax="RUN_RAIL_MAX"
      :aria-valuenow="railWidth"
      tabindex="0"
      @pointerdown="beginRailResize"
    />
  </aside>

  <section class="inbox-detail chat-surface">
    <header v-if="paneMode === LIST_DETAIL_MODE.detail" class="chat-surface-header">
      <UiButton class="list-detail-back" variant="ghost" size="icon" :tip="t('responsive.listDetail.back')" @click="backToList"><ChevronLeft :size="16" /></UiButton>
      <div><strong>{{ selected?.name }}</strong></div>
    </header>
    <ChatPanel
      v-if="selected"
      ref="chatPanel"
      class="inbox-thread"
      :project-id="selected.id"
      compact
      session-commands
      review-in-place
      @review-file="onReviewFile"
      @activate-session="onChatActivateSession"
    />
    <div v-else class="ds-empty req-run-empty">
      <h3>{{ t("dashboard.run.emptyTitle") }}</h3>
      <p>{{ t("dashboard.run.emptyHint") }}</p>
    </div>
  </section>

  <!-- 按需求缓存右侧栏：切走再回来保留打开的文件 / 更改 / 浏览器 / 终端等界面 -->
  <KeepAlive :max="16">
    <InboxToolRail
      v-if="selected"
      :key="selected.id"
      ref="rail"
      :workspaces="toolWorkspaces"
      :workspace-id="activeWorkspace?.id ?? ''"
      :session-id="sessionId"
      :project-id="selected.id"
      kind="project"
      log-label="执行"
      :task-id="null"
      @pick-workspace="pickedWorkspaceId = $event"
      @layout="emit('layout', $event)"
      @add-to-chat="chatPanel?.insertChip($event)"
    />
  </KeepAlive>

  <ContextMenu
    v-if="statusMenuAt"
    :x="statusMenuAt.x"
    :y="statusMenuAt.y"
    :items="statusMenuItems"
    fit
    @select="onStatusMenu"
    @close="statusMenuAt = null"
  />
  <ContextMenu
    v-if="menu"
    :x="menu.x"
    :y="menu.y"
    :items="menuItems"
    @select="onMenu"
    @close="menu = null"
  />
</template>
