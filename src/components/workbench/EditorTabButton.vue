<script setup lang="ts">
import { X } from "@lucide/vue";
import { vMotion } from "../../ui/motion";
import { t } from "../../i18n";
import UiTooltip from "../ui/UiTooltip.vue";
import GitStatusBadge from "./GitStatusBadge.vue";

withDefaults(defineProps<{
  tip: string;
  name: string;
  active?: boolean;
  preview?: boolean;
  dirty?: boolean;
  /** Git 状态字母，对齐 VS Code 标签装饰 */
  diffBadge?: string;
  /** 比较、本地历史等没有状态字母时的图标 */
  diffIcon?: string;
  closeTip?: string;
}>(), {
  active: false,
  preview: false,
  dirty: false,
  diffBadge: "",
  diffIcon: "",
  closeTip: "",
});

const emit = defineEmits<{
  select: [];
  pin: [];
  close: [event: MouseEvent];
  contextmenu: [event: MouseEvent];
}>();

function onClose(event: MouseEvent) {
  event.preventDefault();
  event.stopPropagation();
  emit("close", event);
}

function onMiddle(event: MouseEvent) {
  event.preventDefault();
  emit("close", event);
}
</script>

<template>
  <UiTooltip :content="tip">
    <button v-motion="{ enter: 'fade' }"
      type="button"
      class="editor-tab"
      :class="{
        active,
        'is-preview': preview,
        'is-dirty': dirty,
      }"
      @click="emit('select')"
      @dblclick="emit('pin')"
      @click.middle.prevent="onMiddle"
      @mousedown.middle.prevent
      @mousedown="$event.button === 2 && $event.preventDefault()"
      @contextmenu="emit('contextmenu', $event)"
    >
      <slot />
      <span class="editor-tab-name">{{ name }}</span>
      <GitStatusBadge v-if="diffBadge" :letter="diffBadge" />
      <Codicon v-else-if="diffIcon" class="editor-tab-diff-icon" :name="diffIcon" :size="14" />
      <UiTooltip :content="closeTip || t('common.close')">
        <span class="tab-close" :class="{ 'is-dirty': dirty }" @click="onClose">
          <X :size="12" />
        </span>
      </UiTooltip>
    </button>
  </UiTooltip>
</template>
