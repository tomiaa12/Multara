<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from "vue";
import { useI18n } from "../../i18n";
import { vMotion } from "../../ui/motion";
import { bindDismissableLayer } from "./dismissable-layer";
import { nextPopupZIndex } from "./popup-z-index";
import { useSheetDrag } from "./sheet-drag";

/**
 * 底部弹层（触屏 / 紧凑级别的菜单、下拉、短对话框）。调用方用 v-if 控制显示，
 * 和 UiModal 一样 Teleport 到 body。关闭途径：拖动手柄下拉、点遮罩、Esc、系统返回，
 * 都只 emit close，由调用方卸载；dismissable=false 时这些途径全部关闭。
 * 打开时领取递增 z-index，后开的盖在先开的（含 UiModal）之上。
 */
const props = withDefaults(defineProps<{
  title?: string;
  dismissable?: boolean;
}>(), {
  title: "",
  dismissable: true,
});

const emit = defineEmits<{
  close: [];
}>();

const { t } = useI18n();
const root = ref<HTMLElement | null>(null);
const panel = ref<HTMLElement | null>(null);
const zIndex = nextPopupZIndex();
const EDITABLE_SELECTOR = "input, textarea, select, [contenteditable]";

const drag = useSheetDrag(panel, close);
let previousFocus: Element | null = null;
let unbindDismiss: (() => void) | undefined;

function close() {
  if (props.dismissable) emit("close");
}

function isTopSheet() {
  const stack = document.querySelectorAll(".ui-sheet-backdrop:not(.ds-motion-ghost)");
  return stack[stack.length - 1] === root.value;
}

function onKeydown(event: KeyboardEvent) {
  if (event.key !== "Escape" || event.defaultPrevented || event.isComposing || !isTopSheet()) return;
  event.preventDefault();
  close();
}

function onHandleClick() {
  if (!drag.wasDragged()) close();
}

onMounted(() => {
  previousFocus = document.activeElement;
  unbindDismiss = props.dismissable
    ? bindDismissableLayer({
        contains: (target) => Boolean(panel.value?.contains(target)),
        onDismiss: close,
        outsidePointer: false,
        loseFocus: false,
        closeOnBack: true,
      })
    : undefined;
  document.addEventListener("keydown", onKeydown);
  // 内容里已有自动聚焦的（如搜索框）就不抢
  if (!panel.value?.contains(document.activeElement)) panel.value?.focus({ preventScroll: true });
});

onBeforeUnmount(() => {
  unbindDismiss?.();
  document.removeEventListener("keydown", onKeydown);
  // 回到触发元素；输入框不恢复，免得关闭后又弹出软键盘
  if (previousFocus instanceof HTMLElement && !previousFocus.matches(EDITABLE_SELECTOR)) {
    previousFocus.focus({ preventScroll: true });
  }
});
</script>

<template>
  <Teleport to="body">
    <!-- 用 pointerdown 而非 click 关闭：长按菜单松手时补发的 click 会落在遮罩上，不能算「点遮罩」 -->
    <div
      ref="root"
      v-motion="{ enter: 'fade', leave: 'fade' }"
      class="ui-sheet-backdrop"
      :style="{ zIndex }"
      @pointerdown.self="close"
    >
      <div
        ref="panel"
        v-motion="{ enter: 'slide-up' }"
        class="ui-sheet"
        role="dialog"
        aria-modal="true"
        tabindex="-1"
        :aria-label="title || undefined"
      >
        <div
          v-if="dismissable"
          class="ui-sheet-handle"
          role="button"
          :aria-label="t('responsive.sheet.dismiss')"
          @pointerdown="drag.onPointerDown"
          @pointermove="drag.onPointerMove"
          @pointerup="drag.onPointerUp"
          @pointercancel="drag.onPointerCancel"
          @click="onHandleClick"
        >
          <span />
        </div>
        <header v-if="title || $slots.header" class="ui-sheet-header">
          <slot name="header">{{ title }}</slot>
        </header>
        <div class="ui-sheet-body">
          <slot />
        </div>
      </div>
    </div>
  </Teleport>
</template>

<style scoped>
.ui-sheet-backdrop {
  position: fixed;
  inset: 0 0 auto;
  display: flex;
  flex-direction: column;
  justify-content: flex-end;
  /* 软键盘弹出时跟随可见区域，面板才不会被键盘盖住 */
  height: var(--app-height, 100dvh);
  background: var(--color-overlay);
}
.ui-sheet {
  display: flex;
  flex-direction: column;
  width: 100%;
  max-height: min(90dvh, 100%);
  padding: 0 env(safe-area-inset-right) env(safe-area-inset-bottom) env(safe-area-inset-left);
  border: 1px solid var(--color-border);
  border-bottom: 0;
  border-radius: var(--radius-xl) var(--radius-xl) 0 0;
  background: var(--color-surface-raised);
  box-shadow: var(--shadow-lg);
  outline: none;
}
.ui-sheet-handle {
  flex: none;
  display: grid;
  place-items: center;
  height: 28px;
  cursor: grab;
  touch-action: none;
}
.ui-sheet-handle > span {
  width: 36px;
  height: 4px;
  border-radius: 2px;
  background: var(--color-text-tertiary);
  opacity: 0.5;
}
.ui-sheet-header {
  flex: none;
  padding: 0 var(--spacing-4) var(--spacing-2);
  color: var(--color-text-strong);
  font-size: var(--font-size-md);
  font-weight: var(--font-weight-semibold);
}
.ui-sheet-body {
  flex: 1 1 auto;
  min-height: 0;
  padding: 0 var(--spacing-2) var(--spacing-2);
  overflow-y: auto;
  overscroll-behavior: contain;
}
/* 遮罩淡出的同时面板下沉；动效预设 slide-up 的退场 */
.ui-sheet-backdrop.ds-motion-out-fade > .ui-sheet {
  animation: ds-motion-slide-up-out var(--motion-duration-exit) var(--motion-ease-in) forwards;
}
</style>
