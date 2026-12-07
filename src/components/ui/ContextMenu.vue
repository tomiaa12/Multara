<script lang="ts">
import { installLongPressContextMenu } from "../../ui/long-press";

// 所有调用方都会 import 本组件：模块加载时装好全局长按委托，调用方不用改动也能长按弹出菜单
if (typeof document !== "undefined") installLongPressContextMenu();
</script>

<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { useI18n } from "../../i18n";
import { vMotion } from "../../ui/motion";
import { useViewport } from "../../ui/viewport";
import ContextMenuItems from "./ContextMenuItems.vue";
import { bindDismissableLayer } from "./dismissable-layer";
import { nextPopupZIndex } from "./popup-z-index";
import UiSheet from "./UiSheet.vue";

export type ContextMenuItem = {
  id?: string;
  label?: string;
  key?: string;
  disabled?: boolean;
  checked?: boolean;
  type?: "sep";
  icon?: string;
  children?: ContextMenuItem[];
};

const props = defineProps<{
  x: number;
  y: number;
  items: ContextMenuItem[];
  fit?: boolean;
}>();

const emit = defineEmits<{
  select: [id: string];
  close: [];
}>();

const { t } = useI18n();
// 触屏下以底部弹层呈现同一份 items；按本次打开时的输入方式定，打开期间不切换
const asSheet = useViewport().touch.value;

const menuEl = ref<HTMLElement | null>(null);
const left = ref(props.x);
const top = ref(props.y);
const zIndex = ref(nextPopupZIndex());
const style = computed(() => ({
  left: `${left.value}px`,
  top: `${top.value}px`,
  zIndex: String(zIndex.value),
}));
let unbindDismiss: (() => void) | undefined;

function place() {
  const el = menuEl.value;
  if (!el) return;
  left.value = Math.min(props.x, window.innerWidth - el.offsetWidth - 8);
  top.value = Math.min(props.y, window.innerHeight - el.offsetHeight - 8);
}

function onKey(event: KeyboardEvent) {
  if (event.key === "Escape") emit("close");
}

onMounted(() => {
  if (asSheet) return;
  nextTick(place);
  unbindDismiss = bindDismissableLayer({
    contains: (target) => Boolean(menuEl.value?.contains(target)),
    onDismiss: () => emit("close"),
    closeOnBack: true,
  });
  document.addEventListener("keydown", onKey);
});

onBeforeUnmount(() => {
  unbindDismiss?.();
  document.removeEventListener("keydown", onKey);
});

watch(() => [props.x, props.y], () => nextTick(place));
</script>

<template>
  <UiSheet v-if="asSheet" :title="t('responsive.sheet.actions')" @close="emit('close')">
    <div class="context-menu is-sheet" role="menu">
      <ContextMenuItems :items="items" inline @select="emit('select', $event)" />
    </div>
  </UiSheet>
  <!-- Teleport 到 body，避免被 UiPane overflow / 容器裁剪（如 SCM 分支 … 菜单） -->
  <Teleport v-else to="body">
    <div ref="menuEl" v-motion="'dropdown'" class="context-menu" :class="{ 'is-fit': fit }" :style="style" role="menu">
      <ContextMenuItems :items="items" @select="emit('select', $event)" />
    </div>
  </Teleport>
</template>

<style>
.context-menu[role="menu"] > button[role="menuitem"] {
  justify-content: flex-start;
  text-align: left;
}
.context-menu[role="menu"] > button[role="menuitem"] .context-menu-label {
  display: block;
  flex: 1 1 auto;
  text-align: left;
}
.context-menu.is-fit {
  min-width: 0;
  width: max-content;
}
.context-menu.is-fit > button[role="menuitem"] {
  width: auto;
}
.context-menu-check {
  flex: 0 0 auto;
  width: 14px;
  color: var(--text);
}
/* 底部弹层里的菜单：去掉浮层外观，行高放大到触屏点击目标 */
.context-menu.is-sheet[role="menu"] {
  position: static;
  min-width: 0;
  padding: 0;
  border: 0;
  background: transparent;
  box-shadow: none;
}
.context-menu.is-sheet[role="menu"] > button[role="menuitem"] {
  min-height: 44px;
}
</style>
