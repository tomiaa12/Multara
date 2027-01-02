<script setup lang="ts">
import { computed } from "vue";
import { vDetailsMotion } from "../../ui/motion";
import { ChevronDown } from "@lucide/vue";
import type { ExploreEntry, FileRevealTarget, PairedTool } from "./timeline-display";
import { exploreDetail, exploreLine, exploreTitle, fileRevealTarget, itemKind } from "./timeline-display";
import ShellCard from "./ShellCard.vue";
import ThinkingLine from "./ThinkingLine.vue";
import ClipScroll from "./ClipScroll.vue";
import { useAppStore } from "../../stores/app";

const props = defineProps<{ items: ExploreEntry[]; inline?: boolean; runId?: string | null; running?: boolean; runningTail?: boolean }>();
const store = useAppStore();
const language = computed(() => store.data?.settings.language);
const title = computed(() => exploreTitle(props.items, language.value));

function openTarget(target: FileRevealTarget | null) {
  if (!target) return;
  store.revealWorkspaceFile(target.path, target.startLine, target.endLine);
}

function onRead(item: PairedTool) {
  openTarget(fileRevealTarget(item.use));
}

function canReveal(item: PairedTool) {
  return itemKind(item.use) === "read" && Boolean(fileRevealTarget(item.use)) && Boolean(item.result);
}

function entryKey(entry: ExploreEntry) {
  if (entry.kind === "thinking") return `think-${entry.item.seq}`;
  return entry.item.use.callId || String(entry.item.use.seq);
}
</script>

<template>
  <component :is="inline ? 'div' : 'details'" v-details-motion class="explore-group">
    <summary v-if="!inline">
      <span>{{ title }}</span>
      <ChevronDown :size="12" />
    </summary>
    <ClipScroll class="explore-reads">
      <template v-for="(entry, index) in items" :key="entryKey(entry)">
        <ThinkingLine
          v-if="entry.kind === 'thinking'"
          :item="entry.item"
          :running="runningTail && index === items.length - 1"
        />
        <ShellCard
          v-else-if="itemKind(entry.item.use) === 'shell'"
          :item="entry.item"
          :running="running && !entry.item.result"
          :run-id="runId"
        />
        <UiTooltip
          v-else
          :content="fileRevealTarget(entry.item.use)?.path || exploreDetail(entry.item.use)"
        >
          <component
            :is="canReveal(entry.item) ? 'button' : 'div'"
            class="read-row-line"
            :class="{
              'is-running': running && !entry.item.result,
              'is-clickable': canReveal(entry.item),
            }"
            :type="canReveal(entry.item) ? 'button' : undefined"
            @click="canReveal(entry.item) ? onRead(entry.item) : undefined"
          >
            <UiShimmerText
              class="read-row-text"
              :text="exploreLine(entry.item.use, language)"
              :active="Boolean(running && !entry.item.result)"
            />
          </component>
        </UiTooltip>
      </template>
    </ClipScroll>
  </component>
</template>
