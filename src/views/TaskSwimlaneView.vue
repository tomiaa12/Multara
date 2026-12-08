<script setup lang="ts">
import type { Task, TaskStatus } from "../domain/types";
import { t } from "../i18n";

defineProps<{
  lanes: Array<{
    id: string;
    label: string;
    columns: Array<{ id: TaskStatus; label: string; tasks: Task[] }>;
  }>;
  codes: Map<string, string>;
}>();

const emit = defineEmits<{
  open: [task: Task];
  menu: [event: MouseEvent, task: Task];
}>();
</script>

<template>
  <div class="task-swimlane vs-scroll">
    <p v-if="!lanes.length" class="task-column-empty">{{ t("tasks.columnEmpty") }}</p>
    <section v-for="lane in lanes" :key="lane.id" class="task-swimlane-lane">
      <h2>{{ lane.label }}</h2>
      <div class="task-swimlane-cols">
        <div v-for="column in lane.columns" :key="column.id" class="task-swimlane-col">
          <header>
            <strong>{{ column.label }}</strong>
            <span>{{ column.tasks.length }}</span>
          </header>
          <button
            v-for="task in column.tasks"
            :key="task.id"
            type="button"
            class="task-swimlane-card"
            @click="emit('open', task)"
            @contextmenu.prevent="emit('menu', $event, task)"
          >
            <span class="task-card-heading">
              <span class="task-card-heading-title">{{ task.title }}</span>
              <span class="task-code">{{ codes.get(task.id) }}</span>
              <span
                v-if="task.resultKind"
                class="ds-badge"
                :data-tone="task.resultKind === 'failed' ? 'error' : task.resultKind === 'success' ? 'success' : undefined"
              >{{ t(`tasks.result.${task.resultKind}`) }}</span>
            </span>
          </button>
        </div>
      </div>
    </section>
  </div>
</template>
