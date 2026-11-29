<script setup lang="ts">
import type { ContextMenuItem } from "./ContextMenu.vue";

/** ContextMenu 的菜单项；多根节点，按钮直接落在菜单容器下，浮层与底部弹层两种呈现共用。 */
defineProps<{ items: ContextMenuItem[] }>();

const emit = defineEmits<{
  select: [id: string];
}>();
</script>

<template>
  <template v-for="(item, index) in items" :key="index">
    <hr v-if="item.type === 'sep'" />
    <button
      v-else
      type="button"
      role="menuitem"
      :disabled="item.disabled"
      @click="item.id && emit('select', item.id)"
    >
      <span v-if="item.checked != null" class="context-menu-check" aria-hidden="true">{{ item.checked ? "✓" : "" }}</span>
      <Codicon v-if="item.icon" :name="item.icon" :size="16" />
      <span class="context-menu-label">{{ item.label }}</span>
      <kbd v-if="item.key">{{ item.key }}</kbd>
    </button>
  </template>
</template>
