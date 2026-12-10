<script setup lang="ts">
import { computed, ref, watch } from "vue";
import type { Task, TaskStatus } from "../domain/types";
import AgentLiveStatus from "../components/AgentLiveStatus.vue";
import { t } from "../i18n";
import { TASK_COLUMNS, relativeTime } from "./task-board";
import TaskParentChip from "./TaskParentChip.vue";

const props = defineProps<{
  tasks: Task[];
  codes: Map<string, string>;
  statuses: Array<{ id: TaskStatus; label: string }>;
  agentItem: (agentId: string) => { key: string; name: string; image: string };
  statusBusy?: boolean;
}>();

const emit = defineEmits<{
  open: [task: Task];
  menu: [event: MouseEvent, task: Task];
  setStatus: [ids: string[], status: TaskStatus];
  openParent: [taskId: string];
}>();

const selected = ref<string[]>([]);
const allChecked = computed(() => props.tasks.length > 0 && selected.value.length === props.tasks.length);

watch(() => props.tasks.map((task) => task.id).join(), () => {
  const alive = new Set(props.tasks.map((task) => task.id));
  selected.value = selected.value.filter((id) => alive.has(id));
});

function toggleAll() {
  selected.value = allChecked.value ? [] : props.tasks.map((task) => task.id);
}

function toggle(id: string) {
  selected.value = selected.value.includes(id)
    ? selected.value.filter((item) => item !== id)
    : [...selected.value, id];
}

function onStatusChange(id: string, event: Event) {
  const value = (event.target as HTMLSelectElement).value as TaskStatus;
  emit("setStatus", [id], value);
}

</script>

<template>
  <div class="task-table">
    <div v-if="selected.length" class="task-table-batch">
      <span>{{ t("tasks.table.selected", { n: selected.length }) }}</span>
      <button
        v-for="status in statuses"
        :key="status.id"
        type="button"
        :disabled="statusBusy"
        @click="emit('setStatus', selected, status.id)"
      >{{ status.label }}</button>
    </div>
    <div class="task-table-scroll vs-scroll">
      <table>
        <thead>
          <tr>
            <th class="task-table-check"><input type="checkbox" :checked="allChecked" :aria-label="t('tasks.table.selectAll')" @change="toggleAll" /></th>
            <th>{{ t("tasks.table.title") }}</th>
            <th>{{ t("tasks.table.status") }}</th>
            <th>{{ t("tasks.table.agent") }}</th>
            <th>{{ t("tasks.table.updated") }}</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="task in tasks" :key="task.id" @click="emit('open', task)" @contextmenu.prevent="emit('menu', $event, task)">
            <td class="task-table-check" @click.stop>
              <input type="checkbox" :checked="selected.includes(task.id)" :aria-label="task.title" @change="toggle(task.id)" />
            </td>
            <td>
              <span class="task-card-heading">
                <span class="task-card-heading-title">{{ task.title }}</span>
                <span class="task-code">{{ codes.get(task.id) }}</span>
                <TaskParentChip :task="task" :tasks="tasks" @open="emit('openParent', $event)" />
                <span
                  v-if="task.resultKind"
                  class="ds-badge"
                  :data-tone="task.resultKind === 'failed' ? 'error' : task.resultKind === 'success' ? 'success' : undefined"
                >{{ t(`tasks.result.${task.resultKind}`) }}</span>
              </span>
            </td>
            <td @click.stop>
              <select :value="task.status" :aria-label="t('tasks.table.status')" @change="onStatusChange(task.id, $event)">
                <option v-for="status in TASK_COLUMNS" :key="status.id" :value="status.id">{{ status.label }}</option>
              </select>
            </td>
            <td>
              <AgentLiveStatus :session-ids="[task.sessionId]" :fallback="[agentItem(task.agentId)]" show-name stage-only :size="16" />
            </td>
            <td>{{ relativeTime(task.updatedAt) }}</td>
          </tr>
        </tbody>
      </table>
      <p v-if="!tasks.length" class="task-column-empty">{{ t("tasks.columnEmpty") }}</p>
    </div>
  </div>
</template>
