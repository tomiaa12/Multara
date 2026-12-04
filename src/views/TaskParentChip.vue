<script setup lang="ts">
import { computed } from "vue";
import type { Task } from "../domain/types";
import UiTooltip from "../components/ui/UiTooltip.vue";
import { t } from "../i18n";
import { taskCode } from "./task-board";

const props = defineProps<{
  task: Task;
  tasks: Task[];
}>();

const emit = defineEmits<{
  open: [taskId: string];
}>();

const parent = computed(() =>
  props.tasks.find((item) => item.id === props.task.parentTaskId) ?? null,
);
const tip = computed(() => {
  const item = parent.value;
  if (!item) return props.task.parentTaskId || "";
  return `${taskCode(item, props.tasks)} ${item.title}`;
});

function openParent() {
  const id = props.task.parentTaskId;
  if (id) emit("open", id);
}
</script>

<template>
  <UiTooltip v-if="task.parentTaskId" :content="tip">
    <button type="button" class="task-subtask-chip" @click.stop="openParent">
      {{ t("tasks.subtaskChip") }}
    </button>
  </UiTooltip>
</template>
