<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { Eye, EyeOff } from "@lucide/vue";
import { t } from "../i18n";
import { maskAccountIdentifier } from "./runtime-account-mask";

const props = defineProps<{ value: string }>();

const revealing = ref(false);
const masked = computed(() => maskAccountIdentifier(props.value));
const actionLabel = computed(() =>
  t(revealing.value ? "runtimeAccount.hideIdentifier" : "runtimeAccount.revealIdentifier"),
);

watch(
  () => props.value,
  () => {
    revealing.value = false;
  },
);

function toggleReveal() {
  revealing.value = !revealing.value;
}
</script>

<template>
  <span class="runtime-account-masked">
    <span class="runtime-account-masked-text">{{ revealing ? value : masked }}</span>
    <UiButton
      class="runtime-account-masked-eye icon-button"
      variant="ghost"
      size="icon"
      type="button"
      :tip="actionLabel"
      :aria-label="actionLabel"
      :aria-pressed="revealing"
      @click.stop="toggleReveal"
    >
      <EyeOff v-if="revealing" :size="12" />
      <Eye v-else :size="12" />
    </UiButton>
  </span>
</template>

<style scoped>
.runtime-account-masked {
  display: inline-flex;
  align-items: center;
  gap: 2px;
  max-width: 100%;
  min-width: 0;
  vertical-align: bottom;
}
.runtime-account-masked-text {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  min-width: 0;
}
.runtime-account-masked-eye {
  flex-shrink: 0;
  width: var(--control-height-sm);
  height: var(--control-height-sm);
  min-width: var(--control-height-sm);
  padding: 0;
}
</style>