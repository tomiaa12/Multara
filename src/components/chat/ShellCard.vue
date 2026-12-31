<script setup lang="ts">
import { computed } from "vue";
import { SquareTerminal, Terminal } from "@lucide/vue";
import type { PairedTool } from "./timeline-display";
import { t } from "../../i18n";
import {
  shellFailed,
  shellResultText,
  shellTranscript,
  toolCommand,
  toolDescription,
} from "./timeline-display";
import ClipScroll from "./ClipScroll.vue";
import { rowUiFlag } from "./row-ui-state";

const props = defineProps<{ item: PairedTool; running?: boolean; runId?: string | null }>();
const open = rowUiFlag(() => `shell:${props.runId ?? props.item.use.createdAt}:${props.item.use.callId ?? props.item.use.seq}`);
const command = computed(() => toolCommand(props.item.use).trim());
const output = computed(() => shellResultText(
  props.item.result?.output || props.item.result?.content || props.item.use.output || "",
));
const transcript = computed(() => shellTranscript(command.value, output.value));
const title = computed(() => {
  const description = toolDescription(props.item.use);
  if (description) return description;
  const first = command.value.split("\n")[0] ?? "";
  return first.length > 72 ? `${first.slice(0, 69)}…` : first || props.item.use.tool || "Command";
});
const settled = computed(() => props.running === true ? false : Boolean(props.item.result) || props.running === false);
const failed = computed(() => settled.value && shellFailed(props.item));
</script>

<template>
  <article class="shell-card" :class="{ 'is-open': open, 'is-failed': failed }">
    <button type="button" class="shell-summary" :aria-expanded="open" :title="command || title" @click="open = !open">
      <component :is="open ? SquareTerminal : Terminal" class="shell-terminal-icon" :size="14" aria-hidden="true" />
      <UiShimmerText class="shell-title" :text="title" :active="!settled" />
      <span v-if="failed" class="shell-status">{{ t("chat.failPill") }}</span>
    </button>
    <ClipScroll v-if="open" class="shell-body">
      <pre class="shell-output">{{ transcript }}</pre>
    </ClipScroll>
  </article>
</template>
