<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { MoreHorizontal } from "@lucide/vue";
import type { Task, TaskStatus } from "../domain/types";
import AgentLiveStatus from "../components/AgentLiveStatus.vue";
import SegmentedTabs from "../components/ui/SegmentedTabs.vue";
import { t } from "../i18n";
import { relativeTime } from "./task-board";
import TaskParentChip from "./TaskParentChip.vue";

/** 紧凑级别任务页：按状态分组的单列列表，顶部状态标签切换；改状态走卡片菜单，不依赖拖拽 */
const props = defineProps<{
  groups: Array<{ id: TaskStatus; label: string; tasks: Task[] }>;
  codes: Map<string, string>;
  agentItem: (agentId: string) => { key: string; name: string; image: string };
}>();

const emit = defineEmits<{
  open: [task: Task];
  menu: [event: MouseEvent, task: Task];
  openParent: [taskId: string];
}>();

const ALL_STATUS = "all";

const activeStatus = ref(ALL_STATUS);
const tabs = computed(() => [
  {
    id: ALL_STATUS,
    label: t("tasks.scope.all"),
    count: props.groups.reduce((sum, group) => sum + group.tasks.length, 0),
    pinCount: true,
  },
  ...props.groups.map((group) => ({ id: group.id, label: group.label, count: group.tasks.length, pinCount: true })),
]);
const activeTasks = computed(() => {
  if (activeStatus.value === ALL_STATUS) return props.groups.flatMap((group) => group.tasks);
  return props.groups.find((group) => group.id === activeStatus.value)?.tasks ?? [];
});

watch(
  () => props.groups.map((group) => group.id).join(),
  () => {
    if (activeStatus.value === ALL_STATUS) return;
    if (props.groups.some((group) => group.id === activeStatus.value)) return;
    activeStatus.value = ALL_STATUS;
  },
);

function resultTone(task: Task) {
  if (task.resultKind === "failed") return "error";
  if (task.resultKind === "success") return "success";
  return undefined;
}
</script>

<template>
  <div class="task-status-list">
    <div class="task-status-tabs">
      <SegmentedTabs v-model="activeStatus" :label="t('responsive.tasks.statusTabs')" :items="tabs" />
    </div>
    <TransitionGroup tag="div" name="ds-reorder" class="task-status-rows vs-scroll">
      <article
        v-for="task in activeTasks"
        :key="task.id"
        class="task-status-row"
        @click="emit('open', task)"
        @contextmenu.prevent="emit('menu', $event, task)"
      >
        <div class="task-status-row-main">
          <div class="task-card-heading">
            <h3>{{ task.title }}</h3>
            <span class="task-code">{{ codes.get(task.id) }}</span>
            <TaskParentChip :task="task" :tasks="groups.flatMap((group) => group.tasks)" @open="emit('openParent', $event)" />
            <span v-if="task.resultKind" class="ds-badge" :data-tone="resultTone(task)">{{ t(`tasks.result.${task.resultKind}`) }}</span>
          </div>
          <p class="task-card-meta">
            <AgentLiveStatus :session-ids="[task.sessionId]" :fallback="[agentItem(task.agentId)]" show-name stage-only :size="16" />
            <small>{{ t("tasks.updatedAt", { time: relativeTime(task.updatedAt) }) }}</small>
          </p>
        </div>
        <UiButton
          variant="ghost"
          size="icon"
          class="task-status-row-more"
          :aria-label="t('responsive.sheet.actions')"
          @click.stop="emit('menu', $event, task)"
        >
          <MoreHorizontal :size="16" />
        </UiButton>
      </article>
      <p v-if="!activeTasks.length" key="__empty" class="task-column-empty">{{ t("tasks.columnEmpty") }}</p>
    </TransitionGroup>
  </div>
</template>
