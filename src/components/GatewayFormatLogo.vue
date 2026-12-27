<script setup lang="ts">
import { computed } from "vue";
import ProviderLogo from "./ProviderLogo.vue";

const props = withDefaults(defineProps<{
  format: string;
  size?: number;
}>(), {
  size: 16,
});

const px = computed(() => props.size);
const boxStyle = computed(() => ({ width: `${px.value}px`, height: `${px.value}px` }));
const provider = computed(() => {
  if (props.format === "anthropic") return "claude";
  if (props.format === "gemini") return "gemini";
  if (props.format === "responses" || props.format === "chat" || props.format === "completions") return "codex";
  return "";
});
</script>

<template>
  <span class="gateway-format-logo" :style="boxStyle" aria-hidden="true">
    <ProviderLogo v-if="provider" :provider="provider" :size="px" />

    <svg v-else-if="format === 'lmstudio'" :width="px" :height="px" viewBox="0 0 24 24" fill="none">
      <rect width="24" height="24" rx="6" fill="#5B4BFF" />
      <path d="M7 16.5V7.5h2.2l2.8 5.4 2.8-5.4H17v9h-1.8v-5.7L12.7 16h-1.4L8.8 10.8v5.7H7z" fill="#fff" />
    </svg>

    <svg v-else-if="format === 'ollama'" :width="px" :height="px" viewBox="0 0 24 24" fill="none">
      <rect width="24" height="24" rx="6" fill="#111" />
      <path d="M8.2 9.2c0-2 1.5-3.4 3.8-3.4s3.8 1.4 3.8 3.4v1.1c1.1.4 1.8 1.4 1.8 2.6 0 1.8-1.6 3.1-4.1 3.6v1.3h-3v-1.3C8 16 6.4 14.7 6.4 12.9c0-1.2.7-2.2 1.8-2.6V9.2z" fill="#fff" />
      <circle cx="10.2" cy="12.2" r="0.8" fill="#111" />
      <circle cx="13.8" cy="12.2" r="0.8" fill="#111" />
    </svg>

    <svg v-else-if="format === 'azure'" :width="px" :height="px" viewBox="0 0 24 24" fill="none">
      <path d="M10.2 3.5 3.8 18.8h4.1l1.5-3.7h6.3l-1.7-4.1H10l2.4-5.6 5.8 13.4H22L14.6 3.5h-4.4z" fill="#0078D4" />
    </svg>

    <svg v-else-if="format === 'bedrock'" :width="px" :height="px" viewBox="0 0 24 24" fill="none">
      <rect width="24" height="24" rx="6" fill="#232F3E" />
      <path d="M6.2 14.8c2.4 1.7 5.2 2.6 8.1 2.6 1.7 0 3.4-.3 4.9-1" stroke="#FF9900" stroke-width="1.6" stroke-linecap="round" />
      <path d="M16.8 15.2c.8.2 1.7.8 2.2 1.6" stroke="#FF9900" stroke-width="1.6" stroke-linecap="round" />
      <path d="M8 8.2h2.1l1.9 5.2 1.9-5.2H16L13.2 16H10.8L8 8.2z" fill="#fff" />
    </svg>

    <svg v-else-if="format === 'vertex'" :width="px" :height="px" viewBox="0 0 24 24" fill="none">
      <path d="M12 2.8 20.2 7.4v9.2L12 21.2 3.8 16.6V7.4L12 2.8z" fill="#4285F4" />
      <path d="M12 7.2 16.4 9.7v4.6L12 16.8 7.6 14.3V9.7L12 7.2z" fill="#fff" />
    </svg>

    <svg v-else-if="format === 'cohere'" :width="px" :height="px" viewBox="0 0 24 24" fill="none">
      <circle cx="12" cy="12" r="10" fill="#39594D" />
      <path d="M8.2 12c0-2.3 1.7-4 4-4 1.5 0 2.7.7 3.4 1.8l-1.7 1c-.4-.6-1-.9-1.7-.9-1.2 0-2.1.9-2.1 2.1s.9 2.1 2.1 2.1c.7 0 1.3-.3 1.7-.9l1.7 1c-.7 1.1-1.9 1.8-3.4 1.8-2.3 0-4-1.7-4-4z" fill="#fff" />
    </svg>

    <svg v-else-if="format === 'llamacpp'" :width="px" :height="px" viewBox="0 0 24 24" fill="none">
      <rect width="24" height="24" rx="6" fill="#1F2937" />
      <path d="M7.4 15.8V8.2h1.8l2.2 4.4 2.2-4.4h1.8v7.6h-1.6v-4.8l-1.8 3.5h-1.3L8.9 11v4.8H7.4z" fill="#F9FAFB" />
    </svg>

    <svg v-else-if="format === 'vllm'" :width="px" :height="px" viewBox="0 0 24 24" fill="none">
      <rect width="24" height="24" rx="6" fill="#F5C400" />
      <path d="M6.4 7.4h2.3l3.3 8.4 3.3-8.4h2.3L13.2 17H10.8L6.4 7.4z" fill="#111" />
    </svg>

    <svg v-else-if="format === 'localai'" :width="px" :height="px" viewBox="0 0 24 24" fill="none">
      <rect width="24" height="24" rx="6" fill="#0F766E" />
      <path d="M7 16.5 12 7.5l5 9h-2.1l-.8-1.6H9.9L9.1 16.5H7zm3.5-3.2h3L12 10.6l-1.5 2.7z" fill="#fff" />
    </svg>

    <svg v-else-if="format === 'tgi'" :width="px" :height="px" viewBox="0 0 24 24" fill="none">
      <rect width="24" height="24" rx="6" fill="#FFD21E" />
      <circle cx="9" cy="11" r="1.3" fill="#111" />
      <circle cx="15" cy="11" r="1.3" fill="#111" />
      <path d="M8.2 14.4c1 .9 2.3 1.4 3.8 1.4s2.8-.5 3.8-1.4" stroke="#111" stroke-width="1.4" stroke-linecap="round" />
    </svg>

    <svg v-else :width="px" :height="px" viewBox="0 0 24 24" fill="none">
      <rect width="24" height="24" rx="6" fill="currentColor" opacity="0.12" />
      <path d="M7 8h10v2H7V8zm0 3h10v2H7v-2zm0 3h7v2H7v-2z" fill="currentColor" />
    </svg>
  </span>
</template>

<style scoped>
.gateway-format-logo {
  display: inline-flex;
  flex: 0 0 auto;
  align-items: center;
  justify-content: center;
  line-height: 0;
}
</style>
