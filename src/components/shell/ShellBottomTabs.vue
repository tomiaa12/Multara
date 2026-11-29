<script setup lang="ts">
import { RouterLink } from "vue-router";
import { Ellipsis } from "@lucide/vue";
import { t } from "../../i18n";
import type { SideNavItem } from "../SideNav.vue";

defineProps<{
  items: SideNavItem[];
  moreActive: boolean;
  moreBadge?: string;
}>();

const emit = defineEmits<{
  select: [item: SideNavItem];
  more: [];
}>();
</script>

<template>
  <nav class="shell-tabs" :aria-label="t('app.mainNav')">
    <RouterLink
      v-for="item in items"
      :key="item.id"
      :to="item.to ?? '/'"
      class="shell-tab"
      :class="{ 'is-active': item.active }"
      :aria-current="item.active ? 'page' : undefined"
      @click="emit('select', item)"
    >
      <span class="shell-tab-icon">
        <component :is="item.icon" v-if="item.icon" :size="20" />
        <UiCountBadge v-if="item.badge" class="shell-tab-badge" tone="primary" :label="item.badge" />
      </span>
      <span class="shell-tab-label">{{ item.label }}</span>
    </RouterLink>
    <button
      type="button"
      class="shell-tab"
      :class="{ 'is-active': moreActive }"
      :aria-expanded="moreActive"
      @click="emit('more')"
    >
      <span class="shell-tab-icon">
        <Ellipsis :size="20" />
        <UiCountBadge v-if="moreBadge" class="shell-tab-badge" tone="primary" :label="moreBadge" />
      </span>
      <span class="shell-tab-label">{{ t("shell.more") }}</span>
    </button>
  </nav>
</template>
