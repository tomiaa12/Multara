<script setup lang="ts">
import { computed } from "vue";
import type { Task } from "../domain/types";
import { t } from "../i18n";

const props = defineProps<{
  tasks: Task[];
  codes: Map<string, string>;
}>();

const emit = defineEmits<{
  open: [task: Task];
}>();

const DAY = 24 * 60 * 60 * 1000;

function day(iso: string) {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return Date.now();
  return Date.UTC(date.getFullYear(), date.getMonth(), date.getDate());
}

const range = computed(() => {
  const tasks = props.tasks;
  if (!tasks.length) return { start: 0, end: 0, span: DAY, startIso: "", endIso: "" };
  let start = Infinity;
  let end = -Infinity;
  let startIso = tasks[0]?.createdAt ?? "";
  let endIso = tasks[0]?.updatedAt ?? "";
  for (const task of tasks) {
    const created = day(task.createdAt);
    const updated = Math.max(day(task.updatedAt), created);
    if (created < start) {
      start = created;
      startIso = task.createdAt;
    }
    if (updated > end) {
      end = updated;
      endIso = task.updatedAt;
    }
  }
  return { start, end, span: Math.max(end - start, DAY), startIso, endIso };
});

function bar(task: Task) {
  const created = day(task.createdAt);
  const updated = Math.max(day(task.updatedAt), created);
  const { start, span } = range.value;
  const left = ((created - start) / span) * 100;
  const width = Math.max(((updated - created) / span) * 100, 2);
  return { left: `${left}%`, width: `${Math.min(width, 100 - left)}%` };
}

function label(iso: string) {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return "";
  return date.toLocaleDateString();
}
</script>

<template>
  <div class="task-gantt vs-scroll">
    <p v-if="!tasks.length" class="task-column-empty">{{ t("tasks.columnEmpty") }}</p>
    <template v-else>
      <div class="task-gantt-scale">
        <span>{{ label(range.startIso) }}</span>
        <span>{{ label(range.endIso) }}</span>
      </div>
      <button v-for="task in tasks" :key="task.id" type="button" class="task-gantt-row" @click="emit('open', task)">
        <span class="task-gantt-name">
          <span class="task-gantt-title">{{ task.title }}</span>
          <span class="task-code">{{ codes.get(task.id) }}</span>
          <span
            v-if="task.resultKind"
            class="ds-badge"
            :data-tone="task.resultKind === 'failed' ? 'error' : task.resultKind === 'success' ? 'success' : undefined"
          >{{ t(`tasks.result.${task.resultKind}`) }}</span>
        </span>
        <span class="task-gantt-track">
          <span class="task-gantt-bar" :style="bar(task)" />
        </span>
      </button>
    </template>
  </div>
</template>
