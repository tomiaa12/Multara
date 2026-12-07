<script setup lang="ts">
import { ChevronRight } from "@lucide/vue";
import type { ContextMenuItem } from "./ContextMenu.vue";

defineProps<{
  items: ContextMenuItem[];
  /** 触屏底部弹层里展开子菜单，不靠悬停。 */
  inline?: boolean;
}>();

const emit = defineEmits<{
  select: [id: string];
}>();
</script>

<template>
  <template v-for="(item, index) in items" :key="index">
    <hr v-if="item.type === 'sep'" />
    <div v-else-if="item.children?.length" class="context-menu-sub" :class="{ 'is-inline': inline }">
      <button type="button" role="menuitem" aria-haspopup="menu" @click.prevent>
        <span v-if="item.checked != null" class="context-menu-check" aria-hidden="true">{{ item.checked ? "✓" : "" }}</span>
        <Codicon v-if="item.icon" :name="item.icon" :size="16" />
        <span class="context-menu-label">{{ item.label }}</span>
        <ChevronRight class="context-menu-chevron" :size="14" />
      </button>
      <div v-if="inline" class="context-menu-nested" role="group">
        <ContextMenuItems :items="item.children" inline @select="emit('select', $event)" />
      </div>
      <div v-else class="context-menu-flyout">
        <div class="context-menu-flyout-panel" role="menu">
          <ContextMenuItems :items="item.children" @select="emit('select', $event)" />
        </div>
      </div>
    </div>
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
