<script setup lang="ts">
import { computed } from "vue";
import { useRouter } from "vue-router";
import { t } from "../../i18n";
import { markMenuNavigation } from "../../stores/breadcrumbs";
import { useAppStore } from "../../stores/app";
import {
  buildHomeIndex,
  buildHomeProject,
  projectSwitchWorkers,
  type HomeProject,
} from "../../views/dashboard/project-home";
import RequirementProjectRow from "../dashboard/RequirementProjectRow.vue";

const props = defineProps<{ projectId: string }>();

const store = useAppStore();
const router = useRouter();

/** 与需求首页同一套「谁在工作」数据，供面包屑切换下拉复用。 */
const projectSwitchRows = computed(() => {
  const data = store.data;
  if (!data) return [] as HomeProject[];
  const active = data.projects.filter((item) => !item.archivedAt);
  const current = data.projects.find((item) => item.id === props.projectId);
  const list = current?.archivedAt && !active.some((item) => item.id === current.id)
    ? [...active, current]
    : active;
  const index = buildHomeIndex(data, store.runStates);
  const now = Date.now();
  return [...list]
    .sort((a, b) => (b.openedAt || b.createdAt).localeCompare(a.openedAt || a.createdAt))
    .map((item) => buildHomeProject(item, data, store.runStates, now, index));
});

const projectSwitchById = computed(() => new Map(projectSwitchRows.value.map((row) => [row.id, row])));

const projectSwitchOptions = computed(() =>
  projectSwitchRows.value.map((row) => ({
    value: row.id,
    label: row.name || t("workbench.projectFallback"),
    // 占位以启用双行样式；实际内容由 option 插槽里的 RequirementProjectRow 渲染
    description: row.activityLabel || row.workingMeta || row.workerSentence || "\u00a0",
    keywords: row.workers.map((worker) => worker.name),
  })),
);

function projectSwitchOptionRows(projectId: string | number | boolean | null | undefined) {
  if (projectId == null || projectId === false) return [] as HomeProject[];
  const row = projectSwitchById.value.get(String(projectId));
  return row ? [row] : [];
}

function switchWorkbenchProject(projectId: string) {
  if (!projectId || projectId === props.projectId) return;
  const target = `/projects/${projectId}`;
  markMenuNavigation(router, target);
  void router.push(target);
}
</script>

<template>
  <UiSelect
    class="titlebar-project-switch"
    variant="ghost"
    size="sm"
    :model-value="projectId"
    :options="projectSwitchOptions"
    :menu-min-width="280"
    :aria-label="t('workbench.switchProject')"
    selection="background"
    searchable
    @update:model-value="switchWorkbenchProject"
  >
    <template #option="{ option }">
      <RequirementProjectRow
        v-for="row in projectSwitchOptionRows(option.value)"
        :key="row.id"
        :name="row.name"
        :session-ids="row.sessionIds"
        :workers="projectSwitchWorkers(row).workers"
        :idle-label="projectSwitchWorkers(row).idleLabel"
        :unread-count="row.unreadCount"
        live-spinner
        :badge="row.archived ? t('dashboard.archivedBadge') : ''"
      />
    </template>
  </UiSelect>
</template>
