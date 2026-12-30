<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { FolderKanban, GitBranch, ListTodo, MessageSquare, MessagesSquare } from "@lucide/vue";
import AgentAvatar from "../../components/AgentAvatar.vue";
import ChannelMark from "../../components/channels/ChannelMark.vue";
import ContextMenu, { type ContextMenuItem } from "../../components/ui/ContextMenu.vue";
import UiCountBadge from "../../components/ui/UiCountBadge.vue";
import { plainInboxLine } from "../../domain/inbox";
import type { FeishuContact, InboxItem } from "../../domain/types";
import { t } from "../../i18n";
import * as backend from "../../services/backend";
import { useAppStore } from "../../stores/app";
import { copyText } from "../../utils/clipboard";
import { relativeTime } from "../task-board";
import { channelMarkType, inboxAgent, inboxListTitle, inboxRowTitle, inboxSource, inboxSourceLabel, inboxSourceTone } from "./inbox-row";

const props = withDefaults(defineProps<{
  items: InboxItem[];
  selectedId?: string | null;
  showSourceTag?: boolean;
  contacts?: FeishuContact[];
  /** 收件箱列表用最新提问做标题。别的入口保持原标题。 */
  promptTitle?: boolean;
  /** @ 菜单键盘高亮。-1 表示不用。 */
  activeIndex?: number;
}>(), {
  selectedId: null,
  showSourceTag: true,
  contacts: undefined,
  promptTitle: false,
  activeIndex: -1,
});

const emit = defineEmits<{
  select: [item: InboxItem];
  hover: [index: number];
}>();

const store = useAppStore();
const ownContacts = ref<FeishuContact[]>([]);
const contactsLoaded = ref(false);
const contacts = computed(() => props.contacts ?? ownContacts.value);
const menu = ref<{ x: number; y: number; item: InboxItem } | null>(null);

const menuItems = computed<ContextMenuItem[]>(() => {
  if (!menu.value?.item) return [];
  return [{ id: "copy-id", label: t("chat.copySessionId") }];
});

watch(
  () => !props.promptTitle && props.contacts === undefined && props.items.some((item) => inboxSource(item) === "channel"),
  (needed) => {
    if (!needed || contactsLoaded.value) return;
    contactsLoaded.value = true;
    void backend.listFeishuContacts().then((page) => {
      ownContacts.value = page.contacts;
    }).catch(() => {
      contactsLoaded.value = false;
    });
  },
  { immediate: true },
);

function rowTitle(item: InboxItem) {
  return props.promptTitle ? inboxRowTitle(item) : inboxListTitle(item, contacts.value);
}

function agentFor(item: InboxItem) {
  return inboxAgent(
    item,
    store.data?.sessions ?? [],
    store.data?.agents ?? [],
    store.data?.squads ?? [],
  );
}

function openMenu(item: InboxItem, event: MouseEvent) {
  event.preventDefault();
  event.stopPropagation();
  menu.value = { x: event.clientX, y: event.clientY, item };
}

function onMenuSelect(id: string) {
  const item = menu.value?.item;
  menu.value = null;
  if (!item) return;
  if (id === "copy-id") void copyText(item.sessionId);
}
</script>

<template>
  <ul class="inbox-list vs-scroll">
    <li v-for="(item, index) in items" :key="item.id">
      <button
        type="button"
        :class="{ selected: item.id === selectedId, unread: item.unreadCount > 0 }"
        :data-nav-index="activeIndex >= 0 ? index : undefined"
        :data-active="activeIndex === index ? '' : undefined"
        @mousemove="emit('hover', index)"
        @click="emit('select', item)"
        @contextmenu="openMenu(item, $event)"
      >
        <AgentAvatar :value="agentFor(item).avatar" :name="agentFor(item).name" :size="28" />
        <span>
          <strong>
            <i v-if="item.unreadCount" class="inbox-unread-dot" />
            <span v-if="showSourceTag" class="ds-badge" :data-tone="inboxSourceTone(item)">
              <GitBranch v-if="inboxSource(item) === 'workflow'" :size="12" />
              <ListTodo v-else-if="inboxSource(item) === 'task'" :size="12" />
              <FolderKanban v-else-if="inboxSource(item) === 'project'" :size="12" />
              <MessagesSquare v-else-if="inboxSource(item) === 'channel'" :size="12" />
              <MessageSquare v-else :size="12" />
              {{ inboxSourceLabel(item) }}
            </span>
            <span v-if="channelMarkType(item)" class="inbox-channel-mark">
              <ChannelMark :type="channelMarkType(item)!" />
            </span>
            <span class="inbox-item-title">{{ rowTitle(item) }}</span>
          </strong>
          <small>{{ plainInboxLine(item.preview) }}</small>
        </span>
        <span class="inbox-meta">
          <UiCountBadge
            v-if="item.unreadCount"
            class="nav-badge"
            tone="primary"
            :count="item.unreadCount"
          />
          <em v-else>{{ relativeTime(item.createdAt) }}</em>
        </span>
      </button>
    </li>
  </ul>
  <Teleport to="body">
    <ContextMenu
      v-if="menu"
      :x="menu.x"
      :y="menu.y"
      :items="menuItems"
      @select="onMenuSelect"
      @close="menu = null"
    />
  </Teleport>
</template>
