<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, useAttrs } from "vue";
import { escapeClosesDialog } from "./dialog-escape";
import { pushBackEntry } from "./dismissable-layer";
import { vMotion } from "../../ui/motion";

/**
 * 全屏遮罩弹层：Teleport 到 body，避免落在 .vs-scroll（transform）内时
 * position:fixed 相对滚动容器定位，滚动后弹窗跑到页面顶部。
 * 默认 Esc 关闭（emit close，并触发已有的 click.self / mousedown.self）。
 *
 * 紧凑级别按 size 换形态：sm → 底部弹层，lg → 全屏，auto（默认）→ 内容里有表单控件用全屏、
 * 否则底部弹层。只靠 data-compact-form + CSS 改外观，插槽内容不重建，尺寸切换时输入不丢。
 * 触屏 / 紧凑下打开时推一条返回记录，系统返回等同 Esc。
 */
defineOptions({ inheritAttrs: false });

const props = withDefaults(
  defineProps<{
    closeOnBackdrop?: boolean;
    closeOnEsc?: boolean;
    size?: "auto" | "sm" | "lg";
  }>(),
  {
    closeOnBackdrop: false,
    closeOnEsc: true,
    size: "auto",
  },
);

const emit = defineEmits<{
  close: [];
}>();

const FORM_CONTROL_SELECTOR = "form, input:not([type='hidden']), textarea, select, .ds-select";
const COMPACT_FORM = { sheet: "sheet", full: "full" } as const;

const attrs = useAttrs();
const root = ref<HTMLElement | null>(null);
const detectedForm = ref<(typeof COMPACT_FORM)[keyof typeof COMPACT_FORM]>(COMPACT_FORM.sheet);
let releaseBack: (() => void) | undefined;

const compactForm = computed(() => {
  if (props.size === "sm") return COMPACT_FORM.sheet;
  return props.size === "lg" ? COMPACT_FORM.full : detectedForm.value;
});

const backdropAttrs = computed(() =>
  props.closeOnBackdrop
    ? attrs
    : Object.fromEntries(
        Object.entries(attrs).filter(
          ([key]) => key !== "onClick" && key !== "onMousedown",
        ),
      ),
);

function isTopModal() {
  const el = root.value;
  if (!el) return false;
  const stack = document.querySelectorAll(".modal-backdrop:not(.ds-motion-ghost)");
  return stack[stack.length - 1] === el;
}

function invokeSelfHandler(type: "onClick" | "onMousedown") {
  const handler = attrs[type];
  const el = root.value;
  if (typeof handler !== "function" || !el) return;
  const event = new MouseEvent(type === "onClick" ? "click" : "mousedown", {
    bubbles: false,
    cancelable: true,
    view: window,
  });
  Object.defineProperty(event, "target", { value: el });
  Object.defineProperty(event, "currentTarget", { value: el });
  handler(event);
}

function dismiss() {
  // 已有 click.self / mousedown.self 时走原回调（可带 busy/blocked 判断）；否则 emit close
  const hasSelf =
    typeof attrs.onClick === "function" || typeof attrs.onMousedown === "function";
  if (hasSelf) {
    invokeSelfHandler("onClick");
    invokeSelfHandler("onMousedown");
    return;
  }
  emit("close");
}

function onKeydown(event: KeyboardEvent) {
  if (!props.closeOnEsc || !escapeClosesDialog(event) || !isTopModal()) return;
  event.preventDefault();
  dismiss();
}

function pushBack() {
  releaseBack = pushBackEntry(onBack);
}

function onBack() {
  dismiss();
  // 原回调可能拒绝关闭（提交中等）：对话框还在就补推一条，保持返回键只关它
  void nextTick(() => {
    if (root.value?.isConnected) pushBack();
  });
}

onMounted(() => {
  document.addEventListener("keydown", onKeydown);
  if (props.closeOnEsc) pushBack();
  if (props.size === "auto" && root.value?.querySelector(FORM_CONTROL_SELECTOR)) {
    detectedForm.value = COMPACT_FORM.full;
  }
});
onBeforeUnmount(() => {
  document.removeEventListener("keydown", onKeydown);
  releaseBack?.();
});
</script>

<template>
  <Teleport to="body">
    <!-- 入场动画在 CSS（ds-fade-in / ds-pop-in）；调用方 v-if 卸载时由 v-motion 留残影播退场 -->
    <div
      ref="root"
      v-motion="{ leave: 'fade' }"
      class="modal-backdrop"
      :data-compact-form="compactForm"
      v-bind="backdropAttrs"
    >
      <slot />
    </div>
  </Teleport>
</template>

<style>
/* 紧凑级别：对话框变底部弹层或全屏（手机横屏矮屏一律全屏）。选择器带 data-compact-form，
 * 只命中本组件的遮罩；桌面级别不匹配，外观不变。 */
:root[data-size="compact"] .modal-backdrop[data-compact-form],
:root[data-short][data-touch] .modal-backdrop[data-compact-form] {
  inset: 0 0 auto;
  height: var(--app-height, 100dvh);
  padding: 0;
  place-items: stretch;
}
:root[data-size="compact"] .modal-backdrop[data-compact-form] > *,
:root[data-short][data-touch] .modal-backdrop[data-compact-form] > * {
  width: 100%;
  max-width: none;
  animation: ds-motion-slide-up-in var(--motion-duration-normal) var(--motion-ease-out);
}
:root[data-size="compact"] .modal-backdrop[data-compact-form].ds-motion-out-fade > *,
:root[data-short][data-touch] .modal-backdrop[data-compact-form].ds-motion-out-fade > * {
  animation: ds-motion-slide-up-out var(--motion-duration-exit) var(--motion-ease-in) forwards;
}

/* 底部弹层：贴底、最高 90dvh、底部留出安全区 */
:root[data-size="compact"]:not([data-short][data-touch]) .modal-backdrop[data-compact-form="sheet"] {
  align-items: end;
}
:root[data-size="compact"]:not([data-short][data-touch]) .modal-backdrop[data-compact-form="sheet"] > * {
  max-height: 90dvh;
  padding-bottom: max(var(--spacing-5), env(safe-area-inset-bottom));
  border-width: 1px 0 0;
  border-radius: var(--radius-xl) var(--radius-xl) 0 0;
}

/* 全屏：铺满，四周让出安全区 */
:root[data-size="compact"] .modal-backdrop[data-compact-form="full"] > *,
:root[data-short][data-touch] .modal-backdrop[data-compact-form] > * {
  height: 100%;
  max-height: none;
  padding:
    max(var(--spacing-4), env(safe-area-inset-top))
    max(var(--spacing-4), env(safe-area-inset-right))
    max(var(--spacing-4), env(safe-area-inset-bottom))
    max(var(--spacing-4), env(safe-area-inset-left));
  border: 0;
  border-radius: 0;
}
</style>
