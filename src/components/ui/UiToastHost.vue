<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from "vue";
import { Info, TriangleAlert, CircleAlert, CircleCheck } from "@lucide/vue";
import { t } from "../../i18n";
import { vMotion } from "../../ui/motion";
import { dismissToast, getToasts, onToastsChange, type ToastItem, type ToastTone } from "./toast";

const toasts = ref<ToastItem[]>(getToasts());
let stop: (() => void) | null = null;

onMounted(() => {
  stop = onToastsChange(() => {
    toasts.value = getToasts();
  });
});
onBeforeUnmount(() => stop?.());

function icon(tone: ToastTone) {
  if (tone === "success") return CircleCheck;
  if (tone === "error") return CircleAlert;
  if (tone === "warning") return TriangleAlert;
  return Info;
}
</script>

<template>
  <div class="toast-host" aria-live="polite">
    <div
      v-for="item in toasts"
      :key="item.id"
      v-motion="'slide-up'"
      class="ds-toast toast-item"
      :data-tone="item.tone === 'info' ? undefined : item.tone"
      role="status"
    >
      <component :is="icon(item.tone)" :size="16" />
      <div><strong>{{ item.message }}</strong></div>
      <button type="button" class="toast-close" :aria-label="t('common.close')" @click="dismissToast(item.id)">×</button>
    </div>
  </div>
</template>

<style scoped>
.toast-host {
  position: fixed;
  right: 16px;
  bottom: 48px;
  z-index: var(--z-toast);
  display: grid;
  gap: var(--spacing-2);
  pointer-events: none;
}
/* 紧凑：移到应用栏下方，铺满宽度，不挡底部标签栏和输入框；应用栏高度由外壳定义 */
:root[data-size="compact"] .toast-host {
  top: calc(var(--shell-appbar-height, 48px) + env(safe-area-inset-top, 0px) + var(--spacing-2));
  right: max(var(--spacing-3), env(safe-area-inset-right, 0px));
  bottom: auto;
  left: max(var(--spacing-3), env(safe-area-inset-left, 0px));
}
.toast-item {
  position: relative;
  pointer-events: auto;
  padding-right: 28px;
}
.toast-item[data-tone="warning"] > svg { color: var(--color-warning); }
.toast-item[data-tone="info"] > svg,
.toast-item:not([data-tone]) > svg { color: var(--color-info); }
.toast-close {
  position: absolute;
  top: 8px;
  right: 8px;
  border: 0;
  background: transparent;
  color: var(--color-text-tertiary);
  cursor: pointer;
  font-size: 16px;
  line-height: 1;
}
.toast-close:hover { color: var(--color-text); }
</style>
