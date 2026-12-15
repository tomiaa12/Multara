<script setup lang="ts" generic="T extends { id: string }">
/** 与 ChatThreadList 同插槽的非虚拟版：全部铺开，由外层容器原生滚动（任务详情整栏滚动用）。 */
defineProps<{ items: T[] }>();
defineSlots<{
  default(props: { item: T; index: number }): unknown;
  /** 与 ChatThreadList 插槽同形；原生滚动下不粘提问，不渲染 */
  sticky?(props: { item: T; index: number }): unknown;
}>();
</script>

<template>
  <div class="task-activity-log">
    <template v-for="(item, index) in items" :key="item.id">
      <slot :item="item" :index="index" />
    </template>
  </div>
</template>
