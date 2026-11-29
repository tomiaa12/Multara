<script setup lang="ts">
import { ChevronLeft, Menu } from "@lucide/vue";
import { t } from "../../i18n";
import type { Crumb } from "../../stores/breadcrumbs";
import ShellProjectSwitch from "./ShellProjectSwitch.vue";
import { SHELL_APPBAR_ACTIONS_ID } from "./shell";

defineProps<{
  title: string;
  backCrumb: Crumb | null;
  projectId: string | null;
  /** 矮屏紧凑级别没有底部标签，由应用栏按钮打开「更多」 */
  showMenu: boolean;
  menuBadge?: string;
}>();

const emit = defineEmits<{
  back: [];
  menu: [];
}>();
</script>

<template>
  <header class="shell-appbar">
    <button
      v-if="backCrumb"
      type="button"
      class="shell-appbar-icon"
      :aria-label="t('nav.backTo', { label: backCrumb.label })"
      @click="emit('back')"
    >
      <ChevronLeft :size="20" />
    </button>
    <ShellProjectSwitch v-if="projectId" class="shell-appbar-switch" :project-id="projectId" />
    <h1 v-else class="shell-appbar-title">{{ title }}</h1>
    <div :id="SHELL_APPBAR_ACTIONS_ID" class="shell-appbar-actions" />
    <button
      v-if="showMenu"
      type="button"
      class="shell-appbar-icon"
      :aria-label="t('shell.more')"
      @click="emit('menu')"
    >
      <Menu :size="20" />
      <UiCountBadge v-if="menuBadge" class="shell-tab-badge" tone="primary" :label="menuBadge" />
    </button>
  </header>
</template>
