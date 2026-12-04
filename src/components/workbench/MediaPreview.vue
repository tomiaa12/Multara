<script setup lang="ts">
defineProps<{
  kind: "image" | "audio" | "video" | "pdf";
  src: string;
  name: string;
}>();
</script>

<template>
  <div class="media-preview" :class="{ 'is-pdf': kind === 'pdf' }">
    <img v-if="kind === 'image'" :src="src" :alt="name" />
    <audio v-else-if="kind === 'audio'" :src="src" :aria-label="name" controls />
    <iframe v-else-if="kind === 'pdf'" :src="src" :title="name" />
    <video v-else :src="src" :aria-label="name" controls />
  </div>
</template>
