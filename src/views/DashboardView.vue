<script setup lang="ts">
import { appStorage } from "../utils/safe-storage";
import { computed, nextTick, onMounted, ref, watch } from "vue";
import {
  Archive,
  ArchiveRestore,
  ArrowRight,
  FolderPlus,
  Pencil,
  Plus,
  Search,
  SearchX,
  Trash2,
  X,
} from "@lucide/vue";
import { useRouter } from "vue-router";
import { t } from "../i18n";
import AddWorkspaceModal from "../components/dashboard/AddWorkspaceModal.vue";
import FolderCleanupDialog from "../components/dashboard/FolderCleanupDialog.vue";
import StatusManageDialog from "../components/dashboard/StatusManageDialog.vue";
import ContextMenu, { type ContextMenuItem } from "../components/ui/ContextMenu.vue";
import DeleteProjectDialog, {
  type DeleteWorkspaceChoice,
} from "../components/dashboard/DeleteProjectDialog.vue";
import RequirementEmptyState from "../components/dashboard/RequirementEmptyState.vue";
import RequirementWorkspacesDialog from "../components/dashboard/RequirementWorkspacesDialog.vue";
import WorkspacePickerFields from "../components/dashboard/WorkspacePickerFields.vue";
import {
  buildWorkspaceRequests,
  validatePicker,
  type PickerItem,
} from "../components/dashboard/workspace-picker";
import AgentLiveStatus from "../components/AgentLiveStatus.vue";
import OverflowSummary, {
  type OverflowSummaryItem,
} from "../components/ui/OverflowSummary.vue";
import SegmentedTabs from "../components/ui/SegmentedTabs.vue";
import TagManageDialog from "../components/ui/TagManageDialog.vue";
import TagPicker from "../components/ui/TagPicker.vue";
import { confirmDialog } from "../components/ui/confirm-dialog";
import { useAppStore } from "../stores/app";
import { useRemoteStore } from "../stores/remote";
import {
  buildHomeIndex,
  buildHomeProject,
  homeWorkerItems,
  matchesHomeFilter,
  orderHomeProjects,
  type HomeProject,
} from "./dashboard/project-home";
import {
  addRequirementStatus,
  assignRequirementStatus,
  removeRequirementStatus,
  renameRequirementStatus,
  reorderRequirementStatuses,
  saveRequirementStatuses,
  sharedRequirementStatuses,
  statusIsLocked,
  type RequirementStatus,
  type RequirementStatusState,
} from "./dashboard/requirement-statuses";
import {
  addRequirementCategory,
  assignRequirementTags,
  projectMatchesTags,
  recolorRequirementCategory,
  removeRequirementCategory,
  renameRequirementCategory,
  saveRequirementCategories,
  sharedRequirementCategories,
  type RequirementCategory,
  type RequirementCategoryState,
} from "./dashboard/requirement-categories";
import RequirementRun from "./dashboard/RequirementRun.vue";
import { LIST_DETAIL_MODE, type ListDetailMode } from "../ui/list-detail";
import { SHELL_APPBAR_ACTIONS_ID } from "../components/shell/shell";
import { useAppBarActions } from "./use-appbar-actions";
import {
  isRequirementHomeMode,
  readRunRail,
  requirementHomeMode,
  setRequirementHomeMode,
} from "./dashboard/requirement-home-mode";

const TAG_FILTER_MAX_HEIGHT = 52;
const CELL_PREVIEW = 1;
const AVATAR_VISIBLE = 3;

defineOptions({ name: "DashboardView" });

const store = useAppStore();
const remote = useRemoteStore();
const router = useRouter();
const showCreate = ref(false);
const projectName = ref("");
const note = ref("");
const busy = ref(false);
const error = ref("");
const workspaceProjectId = ref("");
const showWorkspacePicker = ref(false);
const showCleanup = ref(false);
const filter = ref("all");
const statuses = sharedRequirementStatuses();
const showStatuses = ref(false);
const statusMenu = ref<{ x: number; y: number; projectId: string; statusId: string | null } | null>(null);
const query = ref("");
const categories = sharedRequirementCategories();
const categoryFilter = ref<string[]>([]);
const draftTags = ref<string[]>([]);
const editingId = ref("");
const draftWorkspaces = ref<PickerItem[]>([]);
const workspacePicker = ref<InstanceType<typeof WorkspacePickerFields> | null>(null);
const branchPrefix = computed(() => store.data?.settings.branchPrefix || "feat");
const showManage = ref(false);
const tagsExpanded = ref(false);
const tagsOverflow = ref(false);
const tagChips = ref<HTMLElement | null>(null);
const deleteTarget = ref<{ id: string; name: string } | null>(null);
const manageWorkspacesTarget = ref<{ id: string; name: string } | null>(null);

const rows = computed(() => {
  const data = store.data;
  if (!data) return [];
  const index = buildHomeIndex(data, store.runStates);
  const assignments = statuses.value.assignments;
  return data.projects.map((project) => ({
    ...buildHomeProject(project, data, store.runStates, Date.now(), index),
    statusId: assignments[project.id] ?? null,
  }));
});

const visibleRows = computed(() =>
  orderHomeProjects(
    rows.value.filter((row) => {
      if (!matchesHomeFilter(row, filter.value, query.value)) return false;
      return projectMatchesTags(categories.value.assignments[row.id], categoryFilter.value);
    }),
    filter.value,
  ),
);
const categoryTabs = computed(() => categories.value.categories);
const saveLabel = computed(() => {
  if (busy.value) return t("common.saving");
  if (editingId.value) return t("common.save");
  return t("dashboard.createProject");
});
function tagsFor(projectId: string): RequirementCategory[] {
  return (categories.value.assignments[projectId] ?? [])
    .map((id) => categories.value.categories.find((item) => item.id === id))
    .filter((item): item is RequirementCategory => Boolean(item));
}
const hasProjects = computed(() => Boolean(store.data?.projects.length));
const compactHome = computed(() => rows.value.length > 5);
const showAppBarActions = useAppBarActions();
const activeRows = computed(() => rows.value.filter((row) => !row.archived));
const archivedCount = computed(() => rows.value.length - activeRows.value.length);
const runningCount = computed(() => activeRows.value.filter((row) => row.filters.includes("running")).length);

function statusName(item: RequirementStatus): string {
  if (item.kind === "all") return t("dashboard.tab.all");
  if (item.kind === "running") return t("dashboard.tab.running");
  if (item.kind === "archived") return t("dashboard.tab.archived");
  return item.name || t(`dashboard.status.${item.id}`);
}

function statusCount(id: string): number {
  if (id === "all") return activeRows.value.length;
  if (id === "running") return runningCount.value;
  if (id === "archived") return archivedCount.value;
  return activeRows.value.filter((row) => row.statusId === id).length;
}

const homeTabs = computed(() =>
  statuses.value.items.map((item) => ({
    id: item.id,
    label: statusName(item),
    count: statusCount(item.id),
  })),
);
const statusEditorItems = computed(() =>
  statuses.value.items.map((item) => ({
    id: item.id,
    name: statusName(item),
    locked: statusIsLocked(item),
    fixed: item.kind === "all",
  })),
);
const statusMenuItems = computed<ContextMenuItem[]>(() => {
  const current = statusMenu.value?.statusId ?? null;
  return [
    { id: "none", label: t("dashboard.status.none"), checked: !current },
    ...statuses.value.items
      .filter((item) => !statusIsLocked(item))
      .map((item) => ({ id: item.id, label: statusName(item), checked: item.id === current })),
  ];
});

watch(homeTabs, (tabs) => {
  if (!tabs.some((tab) => tab.id === filter.value)) filter.value = "all";
});

function setFilter(next: string) {
  filter.value = next;
}

function persistStatuses(next: RequirementStatusState) {
  statuses.value = next;
  saveRequirementStatuses(appStorage, next);
}

function statusTaken(id: string, name: string): boolean {
  const trimmed = name.trim();
  return statuses.value.items.some((item) => item.id !== id && statusName(item) === trimmed);
}

function renameStatus(id: string, name: string) {
  const trimmed = name.trim();
  if (!trimmed || statusTaken(id, trimmed)) return;
  persistStatuses(renameRequirementStatus(statuses.value, id, trimmed));
}

function createStatus(name: string) {
  const trimmed = name.trim();
  if (!trimmed || statusTaken("", trimmed)) return;
  persistStatuses(addRequirementStatus(statuses.value, trimmed, crypto.randomUUID()));
}

function rowStatusLabel(row: HomeProject): string {
  if (row.archived) return t("dashboard.tab.archived");
  const assigned = statuses.value.items.find((item) => item.id === row.statusId);
  if (assigned) return statusName(assigned);
  if (row.filters.includes("running")) return t("dashboard.tab.running");
  return "—";
}

function openStatusMenu(row: HomeProject, event: MouseEvent) {
  const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
  statusMenu.value = { x: rect.left, y: rect.bottom + 4, projectId: row.id, statusId: row.statusId };
}

function onStatusPick(id: string) {
  const projectId = statusMenu.value?.projectId;
  statusMenu.value = null;
  if (!projectId) return;
  persistStatuses(assignRequirementStatus(statuses.value, projectId, id === "none" ? null : id));
}

function persistCategories(next: RequirementCategoryState) {
  categories.value = next;
  saveRequirementCategories(appStorage, next);
}

function toggleCategory(id: string) {
  categoryFilter.value = categoryFilter.value.includes(id)
    ? categoryFilter.value.filter((item) => item !== id)
    : [...categoryFilter.value, id];
}

function createCategory(name: string) {
  const id = crypto.randomUUID();
  const next = addRequirementCategory(categories.value, name, id);
  if (next === categories.value) return "";
  persistCategories(next);
  return id;
}

function onPickerCreate(name: string) {
  const id = createCategory(name);
  if (id) draftTags.value = [...draftTags.value, id];
}

function assignDraftTags(projectId: string) {
  persistCategories(assignRequirementTags(categories.value, projectId, draftTags.value));
}

function openCreate() {
  editingId.value = "";
  projectName.value = "";
  note.value = "";
  draftTags.value = [];
  draftWorkspaces.value = [];
  showCreate.value = true;
}

function openEdit(projectId: string, name: string, projectNote: string) {
  editingId.value = projectId;
  projectName.value = name;
  note.value = projectNote;
  draftTags.value = [...(categories.value.assignments[projectId] ?? [])];
  draftWorkspaces.value = [];
  showCreate.value = true;
}

function closeEditor() {
  showCreate.value = false;
  editingId.value = "";
  draftWorkspaces.value = [];
}

async function measureTags() {
  await nextTick();
  const el = tagChips.value;
  if (!el) {
    tagsOverflow.value = false;
    return;
  }
  const collapsed = el.classList.contains("is-collapsed");
  if (collapsed) el.classList.remove("is-collapsed");
  tagsOverflow.value = el.scrollHeight > TAG_FILTER_MAX_HEIGHT;
  if (collapsed) el.classList.add("is-collapsed");
}

watch(() => categories.value.categories.length, () => {
  void measureTags();
});
onMounted(() => {
  void measureTags();
});

function openWorkspacePicker(projectId: string) {
  error.value = "";
  workspaceProjectId.value = projectId;
  showWorkspacePicker.value = true;
}

function closeWorkspacePicker() {
  showWorkspacePicker.value = false;
  workspaceProjectId.value = "";
}

function onWorkspacesAdded() {
  closeWorkspacePicker();
}

function projectJobs(projectId: string) {
  return store.workspaceJobs.filter((job) => job.projectId === projectId);
}

function canOpenProject(projectId: string, workspaceCount: number) {
  return workspaceCount > 0 && !store.isProjectPreparing(projectId);
}

function openProject(row: HomeProject) {
  if (!canOpenProject(row.id, row.workspaces.length)) {
    if (store.isProjectPreparing(row.id)) error.value = t("dashboard.preparingBlocked");
    return;
  }
  void router.push(`/projects/${row.id}`);
}

function tagItems(projectId: string): OverflowSummaryItem[] {
  return tagsFor(projectId).map((tag) => ({
    id: tag.id,
    label: tag.name,
    color: tag.color,
  }));
}

function projectCountLabel(row: HomeProject) {
  const n = row.workspaces.length + projectJobs(row.id).length;
  return t("overflowSummary.count", { n, unit: t("dashboard.unit.project") });
}

function openManageWorkspaces(row: HomeProject, event?: MouseEvent) {
  event?.stopPropagation();
  if (!row.workspaces.length && !projectJobs(row.id).length) return;
  manageWorkspacesTarget.value = { id: row.id, name: row.name };
}

const manageWorkspaces = computed(() =>
  (store.data?.workspaces ?? []).filter(
    (item) => item.projectId === manageWorkspacesTarget.value?.id,
  ),
);

async function saveProject() {
  if (!projectName.value.trim() || busy.value) return;
  if (!editingId.value && workspacePicker.value?.picking) return;
  busy.value = true;
  error.value = "";
  try {
    if (editingId.value) {
      await store.updateProject(editingId.value, projectName.value, note.value);
      assignDraftTags(editingId.value);
      closeEditor();
      return;
    }
    const problem = validatePicker(draftWorkspaces.value, []);
    if (problem?.code === "branch") {
      error.value = t("workspace.needBranchName", { name: problem.name ?? "" });
      return;
    }
    const requests = buildWorkspaceRequests(draftWorkspaces.value);
    const project = await store.createProject(projectName.value, "");
    if (!project) return;
    assignDraftTags(project.id);
    closeEditor();
    projectName.value = "";
    note.value = "";
    draftTags.value = [];
    if (requests.length) store.queueAddWorkspaces(project.id, requests);
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  } finally {
    busy.value = false;
  }
}

async function toggleArchive(projectId: string, archived: boolean) {
  error.value = "";
  try {
    await store.setProjectArchived(projectId, !archived);
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  }
}

const deleteWorkspaces = computed(() =>
  (store.data?.workspaces ?? []).filter((item) => item.projectId === deleteTarget.value?.id),
);

async function askRemoveProject(projectId: string, projectName: string) {
  if (store.projectHasActiveRuns(projectId) || rows.value.find((item) => item.id === projectId)?.filters.includes("running")) {
    // 弹层确认，避免只写页面顶部 error 用户看不到
    await confirmDialog(t("dashboard.deleteBlockedRunning"), {
      type: "warning",
      primary: t("common.gotIt"),
      cancel: false,
    });
    return;
  }
  error.value = "";
  deleteTarget.value = { id: projectId, name: projectName };
}

async function confirmRemoveProject(choices: DeleteWorkspaceChoice[]) {
  const target = deleteTarget.value;
  if (!target) return;
  deleteTarget.value = null;
  error.value = "";
  try {
    await store.deleteProject(target.id, choices);
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  }
}

function openWorkbenchFromDelete() {
  const target = deleteTarget.value;
  if (!target) return;
  error.value = t("dashboard.deleteConflictGotoWorkbench");
  deleteTarget.value = null;
  void router.push(`/projects/${target.id}`);
}

function openWorkbenchFromManage() {
  const target = manageWorkspacesTarget.value;
  if (!target) return;
  manageWorkspacesTarget.value = null;
  void router.push(`/projects/${target.id}`);
}

const homeModeTabs = computed(() => [
  { id: "code", label: t("dashboard.mode.code") },
  { id: "run", label: t("dashboard.mode.run") },
]);
const runActive = computed(() => hasProjects.value && requirementHomeMode.value === "run");
const runStage = ref({ content: false, width: 0, terminal: false });
const runRail = ref(readRunRail());
const runPane = ref<ListDetailMode>(LIST_DETAIL_MODE.split);

function onHomeMode(value: string) {
  if (!isRequirementHomeMode(value)) return;
  setRequirementHomeMode(value);
}

function onRunLayout(payload: { content: boolean; width: number; terminal: boolean }) {
  runStage.value = { content: payload.content, width: payload.width, terminal: payload.terminal };
}

function onRunRail(width: number) {
  runRail.value = width;
}

const runShellStyle = computed(() => {
  if (!runActive.value) return undefined;
  return {
    "--req-run-rail": `${runRail.value}px`,
    ...(runStage.value.content ? { "--inbox-stage-width": `${runStage.value.width}px` } : {}),
  };
});
</script>

<template>
  <div
    :class="{
      page: !runActive,
      'req-home': !runActive,
      'is-empty': !runActive && !hasProjects,
      'inbox-page': runActive,
      'req-run': runActive,
      'has-stage': runActive && runStage.content,
      'has-terminal': runActive && runStage.terminal,
    }"
    :style="runShellStyle"
    :data-pane="runActive ? runPane : undefined"
  >
    <Teleport v-if="showAppBarActions && (runActive || hasProjects)" defer :to="`#${SHELL_APPBAR_ACTIONS_ID}`">
      <button type="button" class="shell-appbar-icon" :aria-label="t('dashboard.create')" @click="openCreate">
        <Plus :size="20" />
      </button>
    </Teleport>
    <RequirementRun
      v-if="runActive"
      :rows="rows"
      :tabs="homeTabs"
      :error="error"
      :mode="requirementHomeMode"
      @switch-mode="onHomeMode"
      @create="openCreate"
      @open="openProject"
      @edit="openEdit"
      @archive="toggleArchive"
      @remove="askRemoveProject"
      @add-workspace="openWorkspacePicker"
      @manage-workspaces="openManageWorkspaces"
      @layout="onRunLayout"
      @rail="onRunRail"
      @pane="runPane = $event"
      @edit-statuses="showStatuses = true"
    />
    <template v-else-if="!hasProjects">
      <div v-if="error" class="error-card">{{ error }}</div>
      <RequirementEmptyState @create="openCreate" />
    </template>

    <template v-else>
      <header v-if="!compactHome" class="page-header">
        <div>
          <h1>{{ t("dashboard.title") }}</h1>
          <p>{{ t("dashboard.subtitle") }}</p>
        </div>
        <div class="header-actions">
          <UiButton class="req-cleanup" variant="ghost" @click="showCleanup = true">
            {{ t("dashboard.cleanup") }}
          </UiButton>
          <UiButton class="req-header-create" variant="primary" @click="openCreate">
            <Plus :size="15" /> {{ t("dashboard.create") }}
          </UiButton>
        </div>
      </header>

      <div v-if="error" class="error-card">{{ error }}</div>

      <section class="page-section">
        <div class="req-filters">
          <div class="req-mode-row">
            <span class="req-mode-label">{{ t("dashboard.modeLabel") }}</span>
            <SegmentedTabs
              :model-value="requirementHomeMode"
              :label="t('dashboard.modeLabel')"
              :items="homeModeTabs"
              @update:model-value="onHomeMode"
            />
            <div v-if="compactHome" class="req-mode-actions">
              <UiButton class="req-cleanup" variant="ghost" size="small" @click="showCleanup = true">
                {{ t("dashboard.cleanup") }}
              </UiButton>
              <UiButton class="req-mode-create" variant="primary" @click="openCreate">
                <Plus :size="15" /> {{ t("dashboard.create") }}
              </UiButton>
            </div>
          </div>
          <div class="page-toolbar">
            <div class="page-toolbar-group">
              <div class="req-status-line">
                <span class="req-mode-label">{{ t("dashboard.statusLabel") }}</span>
                <SegmentedTabs v-model="filter" :label="t('dashboard.filterLabel')" :items="homeTabs" />
                <button type="button" class="req-status-edit" @click="showStatuses = true">{{ t("dashboard.status.edit") }}</button>
              </div>
            </div>
            <label class="ds-search req-search">
              <Search :size="14" />
              <UiInput v-model="query" type="search" :placeholder="t('dashboard.search')" />
            </label>
          </div>
          <div class="req-filter-bar">
            <UiButton class="req-manage-tags-align" size="small" variant="ghost" @click="showManage = true">{{ t("dashboard.manageTags") }}</UiButton>
            <div class="tag-filter">
              <div
                ref="tagChips"
                class="tag-filter-chips"
                :class="{ 'is-collapsed': !tagsExpanded }"
              >
                <button
                  v-for="item in categoryTabs"
                  :key="item.id"
                  type="button"
                  class="tag-filter-chip"
                  :class="{ 'is-on': categoryFilter.includes(item.id) }"
                  @click="toggleCategory(item.id)"
                >
                  <i class="tag-dot" :style="{ background: item.color }" />
                  {{ item.name }}
                </button>
              </div>
              <button
                v-if="tagsOverflow"
                type="button"
                class="tag-filter-chip"
                @click="tagsExpanded = !tagsExpanded"
              >
                {{ tagsExpanded ? t("dashboard.tagsCollapse") : t("dashboard.tagsExpand") }}
              </button>
            </div>
          </div>
        </div>

      <div v-if="visibleRows.length" class="ds-table-wrap req-table-wrap">
        <table class="ds-table req-table">
          <thead>
            <tr>
              <th class="req-col-name">{{ t("dashboard.col.name") }}</th>
              <th class="req-col-status">{{ t("dashboard.col.status") }}</th>
              <th class="req-col-fluid">{{ t("dashboard.col.tags") }}</th>
              <th class="req-col-fluid">{{ t("dashboard.col.projects") }}</th>
              <th class="req-col-agents">{{ t("dashboard.col.workers") }}</th>
              <th class="req-col-actions">{{ t("dashboard.col.actions") }}</th>
            </tr>
          </thead>
          <tbody>
            <tr
              v-for="row in visibleRows"
              :key="row.id"
              class="req-table-row"
              :class="{ 'is-archived': row.archived }"
              tabindex="0"
              @click="openProject(row)"
              @keydown.enter="openProject(row)"
            >
              <td class="req-col-name">
                <div class="req-table-name">
                  <i v-if="row.unreadCount" class="inbox-unread-dot" />
                  <strong>{{ row.name }}</strong>
                  <UiCountBadge
                    v-if="row.unreadCount"
                    tone="primary"
                    :count="row.unreadCount"
                  />
                  <span
                    v-if="row.pillText"
                    class="ds-badge"
                    :data-tone="row.pill === 'running' ? 'primary' : undefined"
                  >
                    <i v-if="row.pill === 'running'" class="ds-dot" data-tone="primary" />
                    {{ row.pillText }}
                  </span>
                  <span v-if="row.archived" class="ds-badge">{{ t("dashboard.archivedBadge") }}</span>
                </div>
                <p v-if="row.note.trim()" class="req-note">{{ row.note }}</p>
              </td>
              <td class="req-col-status" @click.stop>
                <span v-if="row.archived" class="req-status-value">{{ rowStatusLabel(row) }}</span>
                <button
                  v-else
                  type="button"
                  class="req-status-value"
                  :aria-label="t('dashboard.status.pick')"
                  @click="openStatusMenu(row, $event)"
                >{{ rowStatusLabel(row) }}</button>
              </td>
              <td class="req-col-fluid">
                <OverflowSummary
                  :items="tagItems(row.id)"
                  :preview="CELL_PREVIEW"
                  :unit="t('dashboard.unit.tag')"
                  :dialog-title="t('dashboard.overflowTagsTitle')"
                  empty-text="—"
                />
              </td>
              <td class="req-col-fluid" @click.stop>
                <button
                  v-if="row.workspaces.length || projectJobs(row.id).length"
                  type="button"
                  class="overflow-summary-more"
                  @click="openManageWorkspaces(row, $event)"
                >
                  {{ projectCountLabel(row) }}
                </button>
                <span v-else class="overflow-summary-empty">—</span>
              </td>
              <td class="req-col-agents">
                <AgentLiveStatus
                  :session-ids="row.sessionIds"
                  :fallback="homeWorkerItems(row)"
                  :idle-label="row.activityLabel"
                  :max="AVATAR_VISIBLE"
                  :size="24"
                  :dialog-title="t('dashboard.col.workers')"
                  stage-only
                />
              </td>
              <td class="req-col-actions" @click.stop>
                <div class="req-actions">
                  <UiButton
                    class="icon-button"
                    size="icon"
                    variant="ghost"
                    :tip="t('dashboard.edit')"
                    @click="openEdit(row.id, row.name, row.note)"
                  >
                    <Pencil :size="14" />
                  </UiButton>
                  <UiButton
                    class="icon-button"
                    size="icon"
                    variant="ghost"
                    :tip="row.archived ? t('dashboard.unarchive') : t('dashboard.archive')"
                    @click="toggleArchive(row.id, row.archived)"
                  >
                    <ArchiveRestore v-if="row.archived" :size="14" />
                    <Archive v-else :size="14" />
                  </UiButton>
                  <UiButton
                    class="icon-button req-delete"
                    size="icon"
                    variant="danger"
                    :tip="remote.lockTip('projectDelete') || t('dashboard.delete')"
                    :disabled="remote.locked('projectDelete')"
                    @click="askRemoveProject(row.id, row.name)"
                  >
                    <Trash2 :size="14" />
                  </UiButton>
                  <UiButton
                    class="icon-button"
                    size="icon"
                    variant="ghost"
                    :tip="t('dashboard.addWorkspaceTitle')"
                    @click="openWorkspacePicker(row.id)"
                  >
                    <FolderPlus :size="14" />
                  </UiButton>
                  <UiButton
                    size="small"
                    :disabled="!canOpenProject(row.id, row.workspaces.length)"
                    :tip="store.isProjectPreparing(row.id) ? t('dashboard.preparingBlocked') : ''"
                    @click="openProject(row)"
                  >
                    {{ store.isProjectPreparing(row.id) ? t("dashboard.preparing") : t("common.open") }}
                    <ArrowRight v-if="!store.isProjectPreparing(row.id)" :size="13" />
                  </UiButton>
                </div>
              </td>
            </tr>
          </tbody>
        </table>
      </div>

      <div v-else class="ds-card ds-empty req-filter-empty">
        <span class="ds-empty-icon"><SearchX :size="18" /></span>
        <h3>{{ filter === "archived" && !query.trim() && !categoryFilter.length ? t("dashboard.archivedEmpty") : t("dashboard.noMatch") }}</h3>
        <p>{{ filter === "archived" && !query.trim() ? t("dashboard.archivedEmptyHint") : t("dashboard.noMatchHint") }}</p>
        <UiButton
          @click="
            setFilter('all');
            categoryFilter = [];
            query = '';
          "
          >{{ t("dashboard.viewAll") }}</UiButton
        >
      </div>
      </section>
    </template>

    <DeleteProjectDialog
      v-if="deleteTarget"
      :project-id="deleteTarget.id"
      :project-name="deleteTarget.name"
      :workspaces="deleteWorkspaces"
      @cancel="deleteTarget = null"
      @confirm="confirmRemoveProject"
      @open-workbench="openWorkbenchFromDelete"
    />

    <RequirementWorkspacesDialog
      v-if="manageWorkspacesTarget"
      :project-id="manageWorkspacesTarget.id"
      :project-name="manageWorkspacesTarget.name"
      :workspaces="manageWorkspaces"
      @close="manageWorkspacesTarget = null"
      @open-workbench="openWorkbenchFromManage"
    />

    <UiModal
      v-if="showCreate"
      @click.self="closeEditor"
    >
      <form class="modal requirement-create-modal" @submit.prevent="saveProject">
        <header class="modal-heading requirement-create-head">
          <div>
            <h2>{{ editingId ? t("dashboard.edit") : t("dashboard.create") }}</h2>
            <p>{{ editingId ? t("dashboard.editHint") : t("dashboard.createHint") }}</p>
          </div>
          <UiButton class="icon-button" size="icon" :tip="t('common.close')" @click="closeEditor">
            <X :size="15" />
          </UiButton>
        </header>

        <div class="modal-body requirement-create-body vs-scroll">
          <label class="requirement-create-name">
            <span>{{ t("dashboard.nameLabel") }}</span>
            <UiInput
              v-model="projectName"
              autofocus
              :placeholder="t('dashboard.namePlaceholder')"
            />
          </label>

          <section v-if="!editingId" class="requirement-create-section">
            <header class="requirement-create-section-head">
              <strong>{{ t("dashboard.workspacesLabel") }}</strong>
              <small>{{ t("dashboard.workspacesHint") }}</small>
            </header>
            <WorkspacePickerFields
              ref="workspacePicker"
              v-model="draftWorkspaces"
              :requirement-name="projectName"
              :branch-prefix="branchPrefix"
            />
          </section>

          <section class="requirement-create-section">
            <header class="requirement-create-section-head">
              <strong>{{ t("dashboard.tagsLabel") }}</strong>
              <small>{{ t("dashboard.tagsHint") }}</small>
            </header>
            <TagPicker
              v-model="draftTags"
              :tags="categories.categories"
              @create="onPickerCreate"
              @manage="showManage = true"
            />
          </section>

          <div v-if="error" class="error-card">{{ error }}</div>
        </div>

        <div class="modal-actions">
          <UiButton type="button" @click="closeEditor">{{ t("common.cancel") }}</UiButton>
          <UiButton
            type="submit"
            variant="primary"
            :class="{ 'is-loading': busy }"
            :disabled="busy || !projectName.trim()"
          >{{ saveLabel }}</UiButton>
        </div>
      </form>
    </UiModal>

    <StatusManageDialog
      v-if="showStatuses"
      :items="statusEditorItems"
      @close="showStatuses = false"
      @reorder="(ids) => persistStatuses(reorderRequirementStatuses(statuses, ids))"
      @rename="renameStatus"
      @remove="(id) => persistStatuses(removeRequirementStatus(statuses, id))"
      @create="createStatus"
    />

    <ContextMenu
      v-if="statusMenu"
      :x="statusMenu.x"
      :y="statusMenu.y"
      :items="statusMenuItems"
      fit
      @select="onStatusPick"
      @close="statusMenu = null"
    />

    <TagManageDialog
      v-if="showManage"
      :tags="categories.categories"
      @close="showManage = false"
      @create="createCategory"
      @rename="(id, name) => persistCategories(renameRequirementCategory(categories, id, name))"
      @recolor="(id, color) => persistCategories(recolorRequirementCategory(categories, id, color))"
      @remove="(id) => {
        persistCategories(removeRequirementCategory(categories, id));
        categoryFilter = categoryFilter.filter((item) => item !== id);
        draftTags = draftTags.filter((item) => item !== id);
      }"
    />

    <FolderCleanupDialog v-if="showCleanup" @close="showCleanup = false" />

    <AddWorkspaceModal
      v-if="showWorkspacePicker"
      :project-id="workspaceProjectId"
      @close="closeWorkspacePicker"
      @added="onWorkspacesAdded"
    />
  </div>
</template>
