<script setup lang="ts">
import { computed } from "vue";
import { RouterLink } from "vue-router";
import { ChevronLeft, ChevronRight, Copy, Minus, Moon, Square, Sun, X } from "@lucide/vue";
import { t } from "../../i18n";
import type { Crumb } from "../../stores/breadcrumbs";
import BrandLogo from "../BrandLogo.vue";
import ShellProjectSwitch from "./ShellProjectSwitch.vue";

const props = defineProps<{
  crumbs: Crumb[];
  backCrumb: Crumb | null;
  projectId: string | null;
  theme: "light" | "dark";
  /** 只在 Tauri Windows 窗口渲染自绘窗口按钮 */
  windowControls: boolean;
  maximized: boolean;
}>();

/** 工作台页用需求下拉表示当前页，不再单独显示「工作台」 */
const visibleCrumbs = computed(() => {
  if (!props.projectId) return props.crumbs;
  const workbench = `/projects/${props.projectId}`;
  return props.crumbs.filter((crumb) => crumb.path !== workbench);
});

const emit = defineEmits<{
  back: [];
  toggleTheme: [];
  minimize: [];
  toggleMaximize: [];
  close: [];
}>();
</script>

<template>
  <header class="titlebar" data-tauri-drag-region>
    <div class="titlebar-drag" data-tauri-drag-region @dblclick="emit('toggleMaximize')" />
    <div v-if="windowControls" class="titlebar-brand brand" data-tauri-drag-region aria-hidden="true">
      <span class="brand-mark">
        <BrandLogo :size="12" />
      </span>
      <span class="titlebar-brand-name">Multara</span>
    </div>
    <div class="titlebar-left" data-tauri-drag-region>
      <nav class="titlebar-crumbs" data-tauri-drag-region :aria-label="t('nav.breadcrumb')">
        <UiTooltip :content="backCrumb ? t('nav.backTo', { label: backCrumb.label }) : undefined"><button
          type="button"
          class="titlebar-action titlebar-back"
          :disabled="!backCrumb"
          :aria-label="t('nav.back')"
          @click="emit('back')"
        >
          <ChevronLeft :size="16" />
        </button></UiTooltip>
        <template v-for="(crumb, index) in visibleCrumbs" :key="crumb.path">
          <ChevronRight v-if="index > 0" class="titlebar-crumb-sep" :size="13" aria-hidden="true" />
          <span v-if="!projectId && index === visibleCrumbs.length - 1" class="titlebar-crumb is-current" aria-current="page">{{ crumb.label }}</span>
          <RouterLink v-else :to="crumb.fullPath" class="titlebar-crumb">{{ crumb.label }}</RouterLink>
        </template>
      </nav>
      <template v-if="projectId">
        <ChevronRight v-if="visibleCrumbs.length" class="titlebar-crumb-sep" :size="13" aria-hidden="true" />
        <ShellProjectSwitch :project-id="projectId" />
      </template>
    </div>
    <!-- 三列网格占位，保持右侧按钮居右 -->
    <span class="titlebar-title" data-tauri-drag-region />
    <div class="titlebar-right">
      <UiTooltip :content="theme === 'light' ? t('nav.themeDark') : t('nav.themeLight')"><button
        type="button"
        class="titlebar-action"
        @click="emit('toggleTheme')"
      >
        <Moon v-if="theme === 'light'" :size="15" />
        <Sun v-else :size="15" />
      </button></UiTooltip>
      <div v-if="windowControls" class="window-controls">
        <UiTooltip :content="t('app.minimize')"><button type="button" class="window-control" @pointerdown.stop.prevent="emit('minimize')">
          <Minus :size="12" />
        </button></UiTooltip>
        <UiTooltip :content="maximized ? t('app.restore') : t('app.maximize')"><button type="button" class="window-control" @pointerdown.stop.prevent="emit('toggleMaximize')">
          <Copy v-if="maximized" :size="11" />
          <Square v-else :size="11" />
        </button></UiTooltip>
        <UiTooltip :content="t('app.close')"><button type="button" class="window-control is-close" @pointerdown.stop.prevent="emit('close')">
          <X :size="13" />
        </button></UiTooltip>
      </div>
    </div>
  </header>
</template>
