<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onDeactivated, ref } from "vue";
import { useViewport } from "../../ui/viewport";
import { vMotion } from "../../ui/motion";
import { bindDismissableLayer } from "./dismissable-layer";
import { nextPopupZIndex } from "./popup-z-index";
import {
  pickTooltipPlacement,
  type TooltipPlacement,
} from "./tooltip-placement";

/**
 * 悬停 / 聚焦弹出 tip。Teleport 到 body，打开时领取递增 z-index（高于 modal）。
 * 无悬停设备（触屏）不挂悬停监听，改为点击切换显示、点外部关闭；
 * 点在触发器内可用的按钮 / 链接上时留给它自己的操作，不弹提示。
 */
const props = withDefaults(defineProps<{
  content?: string;
  placement?: TooltipPlacement;
  maxWidth?: number;
  disabled?: boolean;
}>(), {
  content: "",
  placement: "top",
  maxWidth: 320,
  disabled: false,
});

const TOOLTIP_SHOW_DELAY_MS = 500;
const ACTIONABLE_SELECTOR = "button, a[href], input, select, textarea, [role='button'], [role='combobox']";

const { hover } = useViewport();
const open = ref(false);
const ready = ref(false);
const triggerEl = ref<HTMLElement | null>(null);
const tipEl = ref<HTMLElement | null>(null);
const tipStyle = ref<Record<string, string>>({});
const resolved = ref<TooltipPlacement>(props.placement);
let hideTimer = 0;
let showTimer = 0;
let positionFrame = 0;
let unbindDismiss: (() => void) | undefined;

function show() {
  if (props.disabled || !props.content.trim()) return;
  window.clearTimeout(hideTimer);
  window.clearTimeout(showTimer);
  showTimer = window.setTimeout(() => {
    void openTip();
  }, TOOLTIP_SHOW_DELAY_MS);
}

async function openTip() {
  if (props.disabled || !props.content.trim()) return;
  open.value = true;
  ready.value = false;
  tipStyle.value = {
    zIndex: String(nextPopupZIndex()),
    maxWidth: `${props.maxWidth}px`,
  };
  await nextTick();
  cancelAnimationFrame(positionFrame);
  positionFrame = requestAnimationFrame(() => {
    positionFrame = 0;
    updatePosition();
    ready.value = true;
  });
}

function hide() {
  window.clearTimeout(showTimer);
  window.clearTimeout(hideTimer);
  hideTimer = window.setTimeout(() => {
    open.value = false;
    ready.value = false;
  }, 60);
}

function closeNow() {
  unbindDismiss?.();
  unbindDismiss = undefined;
  window.clearTimeout(hideTimer);
  window.clearTimeout(showTimer);
  cancelAnimationFrame(positionFrame);
  positionFrame = 0;
  open.value = false;
  ready.value = false;
}

/** 无悬停设备：点击切换；点在可用的按钮上不弹（禁用的按钮 pointer-events 为 none，点击落在触发器上） */
function toggle(event: MouseEvent) {
  if (open.value) {
    closeNow();
    return;
  }
  if (props.disabled || !props.content.trim()) return;
  const actionable = (event.target as Element | null)?.closest?.(ACTIONABLE_SELECTOR);
  if (actionable && triggerEl.value?.contains(actionable) && !actionable.matches(":disabled, [aria-disabled='true']")) return;
  void openTip();
  unbindDismiss = bindDismissableLayer({
    contains: (target) => Boolean(triggerEl.value?.contains(target) || tipEl.value?.contains(target)),
    onDismiss: closeNow,
  });
}

// v-on 对象形式：无悬停时根本不挂 mouseenter / focusin 等监听
const triggerListeners = computed(() =>
  hover.value
    ? { mouseenter: show, mouseleave: hide, focusin: show, focusout: hide }
    : { click: toggle },
);

function updatePosition() {
  const trigger = triggerEl.value?.getBoundingClientRect();
  const tip = tipEl.value?.getBoundingClientRect();
  if (!trigger || !tip?.width || !tip.height) return;
  const next = pickTooltipPlacement(
    trigger,
    { width: tip.width, height: tip.height },
    props.placement,
  );
  resolved.value = next.placement;
  tipStyle.value = {
    ...tipStyle.value,
    top: `${next.top}px`,
    left: `${next.left}px`,
    maxWidth: `${props.maxWidth}px`,
  };
}

onBeforeUnmount(() => {
  unbindDismiss?.();
  window.clearTimeout(hideTimer);
  window.clearTimeout(showTimer);
  cancelAnimationFrame(positionFrame);
});
// 页面在 keep-alive 里切走时不会卸载。提示 Teleport 到 body，触发器被藏起来也收不到 mouseleave。
onDeactivated(closeNow);
</script>

<template>
  <span
    ref="triggerEl"
    class="ds-tooltip-trigger"
    v-on="triggerListeners"
  >
    <slot />
  </span>
  <Teleport to="body">
    <div
      v-if="open && content.trim()"
      ref="tipEl"
      v-motion="{ leave: 'fade' }"
      class="ds-tooltip"
      :class="{ 'is-ready': ready }"
      role="tooltip"
      :data-placement="resolved"
      :style="tipStyle"
    >{{ content }}</div>
  </Teleport>
</template>

<style>
/* 无悬停：禁用的控件收不到点击，让点击落到触发器上才能弹出「为什么不可用」的提示 */
:root:not([data-hover]) .ds-tooltip-trigger > :disabled {
  pointer-events: none;
}
</style>
