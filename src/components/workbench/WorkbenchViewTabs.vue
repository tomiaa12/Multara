<script setup lang="ts">
import { computed } from "vue";
import { t } from "../../i18n";
import SegmentedTabs from "../ui/SegmentedTabs.vue";
import { WORKBENCH_VIEW, WORKBENCH_VIEWS, type WorkbenchView } from "./workbench-view";

const props = defineProps<{
  modelValue: WorkbenchView;
  /** 当前设备有终端权限才显示终端标签 */
  terminal: boolean;
}>();

const emit = defineEmits<{
  "update:modelValue": [value: WorkbenchView];
}>();

const items = computed(() =>
  WORKBENCH_VIEWS.filter((view) => props.terminal || view !== WORKBENCH_VIEW.terminal).map((view) => ({
    id: view,
    label: t(`responsive.workbench.view.${view}`),
  })),
);
</script>

<template>
  <div class="workbench-view-tabs">
    <SegmentedTabs
      :model-value="modelValue"
      :items="items"
      :label="t('responsive.workbench.views')"
      @update:model-value="emit('update:modelValue', $event as WorkbenchView)"
    />
  </div>
</template>
