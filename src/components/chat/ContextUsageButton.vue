<script setup lang="ts">
import { computed, inject, nextTick, onBeforeUnmount, ref, watch } from "vue";
import { vMotion } from "../../ui/motion";
import { ChartNoAxesColumn, X } from "@lucide/vue";
import AgentAvatar from "../AgentAvatar.vue";
import { bindDismissableLayer } from "../ui/dismissable-layer";
import { nextPopupZIndex } from "../ui/popup-z-index";
import { t } from "../../i18n";
import { useAppStore } from "../../stores/app";
import {
  chatMessagesKey,
  estimateContextUsage,
  formatTokenCount,
  listContextAgentIds,
} from "./context-usage";

const props = withDefaults(defineProps<{
  placement?: "up" | "down";
}>(), {
  placement: "up",
});

const store = useAppStore();
const messages = inject(chatMessagesKey, null);
const open = ref(false);
const root = ref<HTMLElement | null>(null);
const buttonEl = ref<HTMLElement | null>(null);
const popoverEl = ref<HTMLElement | null>(null);
const agentFilter = ref<string | null>(null);
const layerZ = nextPopupZIndex();
const popoverStyle = ref<Record<string, string>>({ zIndex: String(layerZ) });

const POPOVER_GAP = 8;
const VIEWPORT_MARGIN = 12;
const POPOVER_WIDTH = 320;

const agentIds = computed(() => listContextAgentIds(messages?.value ?? []));
const agents = computed(() => {
  const list = store.data?.agents ?? [];
  return agentIds.value.map((id) => {
    const agent = list.find((item) => item.id === id);
    return {
      id,
      name: agent?.name || id,
      avatar: agent?.avatar || "",
    };
  });
});

watch(agentIds, (ids) => {
  if (agentFilter.value && !ids.includes(agentFilter.value)) agentFilter.value = null;
});

const usage = computed(() => estimateContextUsage(messages?.value ?? [], agentFilter.value));
const barTotal = computed(() => usage.value.slices.reduce((sum, slice) => sum + slice.tokens, 0) || 1);

function updatePopoverPosition() {
  const trigger = buttonEl.value;
  if (!trigger) return;
  const rect = trigger.getBoundingClientRect();
  const width = Math.min(POPOVER_WIDTH, window.innerWidth - VIEWPORT_MARGIN * 2);
  const left = Math.max(VIEWPORT_MARGIN, Math.min(rect.right - width, window.innerWidth - width - VIEWPORT_MARGIN));
  const style: Record<string, string> = {
    position: "fixed",
    zIndex: String(layerZ),
    width: `${width}px`,
    left: `${left}px`,
    right: "auto",
  };
  if (props.placement === "down") {
    style.top = `${rect.bottom + POPOVER_GAP}px`;
    style.bottom = "auto";
  } else {
    style.bottom = `${window.innerHeight - rect.top + POPOVER_GAP}px`;
    style.top = "auto";
  }
  popoverStyle.value = style;
}

function onViewportChange() {
  if (!open.value) return;
  updatePopoverPosition();
}

let unbindDismiss: (() => void) | undefined;

watch(open, (value) => {
  unbindDismiss?.();
  unbindDismiss = undefined;
  if (!value) {
    window.removeEventListener("resize", onViewportChange);
    window.removeEventListener("scroll", onViewportChange, true);
    return;
  }
  void nextTick(() => {
    updatePopoverPosition();
  });
  window.addEventListener("resize", onViewportChange);
  window.addEventListener("scroll", onViewportChange, true);
  unbindDismiss = bindDismissableLayer({
    contains: (target) => Boolean(
      root.value?.contains(target)
      || popoverEl.value?.contains(target),
    ),
    onDismiss: () => {
      open.value = false;
    },
  });
});

onBeforeUnmount(() => {
  unbindDismiss?.();
  window.removeEventListener("resize", onViewportChange);
  window.removeEventListener("scroll", onViewportChange, true);
});
</script>

<template>
  <div ref="root" class="context-usage">
    <UiTooltip :content="t('chat.usage.open')">
      <button
        ref="buttonEl"
        type="button"
        class="context-usage-button"
        :aria-expanded="open"
        :aria-label="t('chat.usage.open')"
        @click.stop="open = !open"
      >
        <ChartNoAxesColumn :size="16" aria-hidden="true" />
      </button>
    </UiTooltip>
    <Teleport to="body">
    <div v-motion="props.placement === 'down' ? 'dropdown' : 'dropup'"
      v-if="open"
      ref="popoverEl"
      class="context-usage-popover is-floating"
      :class="props.placement === 'down' ? 'is-down' : 'is-up'"
      role="dialog"
      :aria-label="t('chat.usage.title')"
      :style="popoverStyle"
    >
      <header>
        <strong>{{ t("chat.usage.title") }}</strong>
        <button
          type="button"
          class="context-usage-close"
          :aria-label="t('common.close')"
          @click.stop="open = false"
        >
          <X :size="14" />
        </button>
      </header>

      <div
        v-if="agents.length"
        class="context-usage-agents"
        role="tablist"
        :aria-label="t('chat.usage.agents')"
      >
        <button
          type="button"
          role="tab"
          class="context-usage-agent"
          :class="{ active: !agentFilter }"
          :aria-selected="!agentFilter"
          @click.stop="agentFilter = null"
        >
          {{ t("chat.usage.all") }}
        </button>
        <button
          v-for="agent in agents"
          :key="agent.id"
          type="button"
          role="tab"
          class="context-usage-agent"
          :class="{ active: agentFilter === agent.id }"
          :aria-selected="agentFilter === agent.id"
          :title="agent.name"
          @click.stop="agentFilter = agent.id"
        >
          <AgentAvatar :value="agent.avatar" :name="agent.name" :size="18" />
          <span>{{ agent.name }}</span>
        </button>
      </div>

      <div class="context-usage-bar" aria-hidden="true">
        <span
          v-for="slice in usage.slices"
          :key="slice.id"
          :style="{
            width: `${(slice.tokens / barTotal) * 100}%`,
            background: slice.color,
          }"
        />
      </div>
      <ul>
        <li v-for="slice in usage.slices" :key="slice.id">
          <i :style="{ background: slice.color }" />
          <span>{{ slice.label }}</span>
          <b>{{ formatTokenCount(slice.tokens) }}</b>
        </li>
      </ul>
    </div>
    </Teleport>
  </div>
</template>
