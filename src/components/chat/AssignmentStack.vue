<script setup lang="ts">
import { LoaderCircle } from "@lucide/vue";
import AgentAvatar from "../AgentAvatar.vue";

defineProps<{
  working: { name: string; avatar: string; label: string; elapsed: string } | null;
}>();
</script>

<template>
  <div class="assignment-stack">
    <slot />
    <div v-if="working" class="assignment-card-working">
      <AgentAvatar class="assistant-avatar" :value="working.avatar" :name="working.name" :size="16" />
      <span class="assistant-working-lines">
        <span class="assistant-working-line">
          <LoaderCircle :size="12" />
          <UiShimmerText :text="working.label" rotate />
          <span>· {{ working.elapsed }}</span>
        </span>
      </span>
    </div>
  </div>
</template>
