<script setup lang="ts">
import { computed } from "vue";
import { t } from "../../i18n";
import UiButton from "../ui/UiButton.vue";
import type { GitHookFailure } from "../workbench/git-hook-error";

const props = defineProps<{
  failure: GitHookFailure;
  busy?: boolean;
}>();
const emit = defineEmits<{
  repair: [];
  skip: [];
}>();

const lines = computed(() =>
  props.failure.message
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean),
);
const title = computed(() => lines.value[0] ?? "");
const details = computed(() => lines.value.slice(1));
</script>

<template>
  <div class="scm-hook">
    <div class="scm-hook-copy">
      <p class="scm-hook-title">{{ title }}</p>
      <p v-for="(line, index) in details" :key="index" class="scm-hook-line">{{ line }}</p>
    </div>
    <div v-if="failure.repairable || failure.skippable" class="scm-hook-options">
      <UiButton v-if="failure.repairable" size="small" variant="primary" type="button" :disabled="busy" @click="emit('repair')">{{ t("scm.repairRuntime") }}</UiButton>
      <UiButton v-if="failure.skippable" size="small" type="button" :disabled="busy" @click="emit('skip')">{{ t("scm.skipHooks") }}</UiButton>
    </div>
  </div>
</template>
