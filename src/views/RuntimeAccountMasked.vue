<script setup lang="ts">
import { computed, ref } from "vue";
import { Eye } from "@lucide/vue";
import { t } from "../i18n";
import { maskAccountIdentifier } from "./runtime-account-mask";

const props = defineProps<{ value: string }>();

const revealing = ref(false);
const masked = computed(() => maskAccountIdentifier(props.value));
</script>

<template>
  <span class="runtime-account-masked">
    <span class="runtime-account-masked-text">{{ revealing ? value : masked }}</span>
    <UiButton
      class="runtime-account-masked-eye icon-button"
      variant="ghost"
      size="icon"
      type="button"
      :tip="t('runtimeAccount.revealIdentifier')"
      :aria-label="t('runtimeAccount.revealIdentifier')"
      @mouseenter="revealing = true"
      @mouseleave="revealing = false"
    >
      <Eye :size="12" />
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