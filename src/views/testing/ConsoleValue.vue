<script setup lang="ts">
defineProps<{ value: unknown }>();
</script>
<template>
  <details v-if="value !== null && typeof value === 'object'">
    <summary>{{ Array.isArray(value) ? 'Array(' + value.length + ')' : '{ ' + Object.keys(value).slice(0, 4).join(', ') + (Object.keys(value).length > 4 ? ', …' : '') + ' }' }}</summary>
    <div v-for="(child, key) in value" :key="key"><strong>{{ key }}</strong>{{ ' : ' }}<ConsoleValue :value="child" /></div>
  </details>
  <span v-else :class="{ scalar: typeof value !== 'string' }">{{ String(value) }}</span>
</template>
<style scoped>
details { display:inline-block; vertical-align:top; max-width:100%; }
summary { cursor:pointer; }
details div { padding-left:14px; }
strong,.scalar { color:var(--color-accent); }
</style>
