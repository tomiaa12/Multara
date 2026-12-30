<script setup lang="ts">
import { computed, nextTick, onMounted, onBeforeUnmount, reactive, ref, watch } from "vue";
import {
  Bot,
  ChevronRight,
  CircleDot,
  FolderKanban,
  FolderOpen,
  GitBranch,
  GitPullRequest,
  Hash,
  LayoutDashboard,
  MessageSquare,
  Network,
  Paperclip,
  Search,
  Sparkles,
  Workflow,
} from "@lucide/vue";
import AgentAvatar from "../AgentAvatar.vue";
import CliSourceIcon from "../CliSourceIcon.vue";
import FileTypeIcon from "../FileTypeIcon.vue";
import { bindDismissableLayer } from "../ui/dismissable-layer";
import { nextPopupZIndex } from "../ui/popup-z-index";
import type { ComposerSuggestCategoryId } from "./composer-entities";
import type { ChannelType } from "../../domain/types";
import ChannelMark from "../channels/ChannelMark.vue";
import {
  cascadeShowsAll,
  matchesCascadeQuery,
  navigateCascade,
  nextCascadeVisibleCount,
  scrollTopToReveal,
  type CascadePane,
} from "./composer-cascade";
import { useAppStore } from "../../stores/app";
import InboxList from "../../views/inbox/InboxList.vue";
import { inboxListTitle, sortedInboxItems } from "../../views/inbox/inbox-row";
import { plainInboxLine } from "../../domain/inbox";
import type { InboxItem } from "../../domain/types";
import { t } from "../../i18n";

export type ComposerSuggestItem = {
  id: string;
  kind: ComposerSuggestCategoryId;
  label: string;
  description?: string;
  /** 有头像时按智能体下拉选项渲染（AgentAvatar + ds-select-option） */
  avatar?: string | null;
  leading?: "bot" | "sparkles" | "hash" | "requirement" | "session" | "file" | "folder" | "picker" | "canvas" | "mcp" | "feishu" | "workflow" | "automation";
  owner?: string;
  isDirectory?: boolean;
};

export type ComposerSuggestGroup = {
  id: string;
  label: string;
  items: ComposerSuggestItem[];
  channelType?: ChannelType;
  /** 多个集成时先点这个 id，再展开它下面的私聊和群聊。 */
  drillId?: string;
  /** 集成列表上的名字。分组标题仍用 label。 */
  drillLabel?: string;
};

export type ComposerSuggestCategoryItem = {
  id: ComposerSuggestCategoryId;
  label: string;
  groups: ComposerSuggestGroup[];
  action?: "pick-files-or-folders";
  emptyText?: string;
  /** 多个集成时先点集成名，再进人；只有一个集成时直接列出人 */
  drill?: boolean;
};

const props = defineProps<{
  categories: ComposerSuggestCategoryItem[];
  defaultCategory: ComposerSuggestCategoryId;
  query: string;
  /** 光标或输入区的视口矩形，用于浮层定位（不占输入框文档流） */
  anchor: { left: number; top: number; bottom: number; width?: number } | null;
  ariaLabel?: string;
  excludeSessionId?: string;
}>();

const emit = defineEmits<{
  select: [item: ComposerSuggestItem];
  "category-action": [action: "pick-files-or-folders"];
  close: [];
}>();

/** 默认在光标下方；仅下方放不下菜单高度时才翻到上方 */
const POPOVER_GAP = 4;
const VIEWPORT_MARGIN = 12;
const MENU_MAX_WIDTH = 520;
const MENU_MAX_HEIGHT = 360;
const PAGE_SIZE = 5;
/** 下方至少要能放下这么高，否则改向上 */
const MIN_BELOW = 220;

const root = ref<HTMLElement | null>(null);
const listEl = ref<HTMLElement | { $el?: Node } | null>(null);
const categoryIndex = ref(0);
const activeIndex = ref(0);
const activePane = ref<CascadePane>("categories");
const searchQuery = ref(props.query);
const visibleCounts = reactive<Record<string, number>>({});
const placement = ref<"bottom" | "top">("bottom");
const layerZ = nextPopupZIndex();
const popoverStyle = ref<Record<string, string>>({ zIndex: String(layerZ) });

const store = useAppStore();
const drilledGroupId = ref("");
const activeCategory = computed(() => props.categories[categoryIndex.value] ?? props.categories[0]);
const integrationGroups = computed(() => activeCategory.value?.groups ?? []);
function drillKey(group: ComposerSuggestGroup) {
  return group.drillId || group.id;
}
const integrationEntries = computed(() => {
  const seen = new Set<string>();
  const rows: ComposerSuggestGroup[] = [];
  for (const group of integrationGroups.value) {
    const key = drillKey(group);
    if (seen.has(key)) continue;
    seen.add(key);
    rows.push(group);
  }
  return rows;
});
const showIntegrationList = computed(() =>
  Boolean(activeCategory.value?.drill) && integrationEntries.value.length > 1 && !drilledGroupId.value,
);
const sessionRows = computed(() => {
  if (activeCategory.value?.id !== "session") return [];
  const query = searchQuery.value.trim().toLowerCase();
  return sortedInboxItems(store.data?.inbox ?? []).filter((item) => {
    if (props.excludeSessionId && item.sessionId === props.excludeSessionId) return false;
    if (!query) return true;
    const title = inboxListTitle(item, []).toLowerCase();
    return title.includes(query) || plainInboxLine(item.preview).toLowerCase().includes(query);
  });
});
const filteredGroups = computed(() => {
  const groups = activeCategory.value?.groups ?? [];
  const source = drilledGroupId.value
    ? groups.filter((group) => drillKey(group) === drilledGroupId.value)
    : groups;
  return source.map((group) => ({
    ...group,
    items: group.items.filter((item) =>
      matchesCascadeQuery(item.label, item.description, searchQuery.value),
    ),
  }));
});
function visibleLimit(groupId: string, total: number) {
  if (cascadeShowsAll(activeCategory.value?.id, groupId)) return total;
  return visibleCounts[`${activeCategory.value?.id}:${groupId}`] ?? PAGE_SIZE;
}
const visibleGroups = computed(() =>
  filteredGroups.value.map((group) => ({
    ...group,
    items: group.items.slice(0, visibleLimit(group.id, group.items.length)),
  })),
);
const navigationEntries = computed((): Array<{ item?: ComposerSuggestItem; more?: ComposerSuggestGroup; drill?: string }> => {
  if (showIntegrationList.value) {
    return integrationEntries.value.map((group) => ({ drill: drillKey(group) }));
  }
  if (activeCategory.value?.id === "session") {
    return sessionRows.value.map((item) => ({
      item: {
        id: item.sessionId,
        kind: "session" as const,
        label: inboxListTitle(item, []),
        leading: "session" as const,
      },
    }));
  }
  return visibleGroups.value.flatMap((group) => {
    const entries: Array<{ item?: ComposerSuggestItem; more?: ComposerSuggestGroup }> =
      group.items.map((item) => ({ item }));
    const total = filteredGroups.value.find((item) => item.id === group.id)?.items.length ?? 0;
    if (group.items.length < total) entries.push({ more: group });
    return entries;
  });
});

function selectCategory(index: number) {
  categoryIndex.value = index;
  drilledGroupId.value = "";
  activeIndex.value = 0;
}

function activateCategory(index: number) {
  selectCategory(index);
  const action = props.categories[index]?.action;
  if (action) {
    emit("category-action", action);
    return;
  }
  activePane.value = "results";
}

function resetCategory() {
  const index = props.categories.findIndex((item) => item.id === props.defaultCategory);
  const next = Math.max(index, 0);
  selectCategory(next);
  // + 默认打开「文件/文件夹」时直接进二级列表；有 action 的仍停在左侧
  const category = props.categories[next];
  activePane.value = category && !category.action ? "results" : "categories";
}

function clamp(value: number, min: number, max: number) {
  if (value < min) return min;
  if (value > max) return max;
  return value;
}

function updatePosition() {
  const anchor = props.anchor;
  if (!anchor) return;
  const spaceBelow = window.innerHeight - anchor.bottom - POPOVER_GAP - VIEWPORT_MARGIN;
  const spaceAbove = anchor.top - POPOVER_GAP - VIEWPORT_MARGIN;
  const menuHeight = Math.min(root.value?.offsetHeight || MENU_MAX_HEIGHT, MENU_MAX_HEIGHT);
  // 优先下方：下方够用，或比上方更宽裕时向下
  const placeBelow = spaceBelow >= Math.min(menuHeight, MIN_BELOW) || spaceBelow >= spaceAbove;
  placement.value = placeBelow ? "bottom" : "top";
  const available = Math.max(0, placeBelow ? spaceBelow : spaceAbove);
  const maxHeight = Math.min(MENU_MAX_HEIGHT, available);
  const width = Math.min(MENU_MAX_WIDTH, window.innerWidth - VIEWPORT_MARGIN * 2);
  const left = clamp(anchor.left, VIEWPORT_MARGIN, window.innerWidth - width - VIEWPORT_MARGIN);
  popoverStyle.value = {
    zIndex: String(layerZ),
    left: `${left}px`,
    width: `${width}px`,
    height: `${maxHeight}px`,
    maxHeight: `${maxHeight}px`,
    ...(placement.value === "top"
      ? { bottom: `${window.innerHeight - anchor.top + POPOVER_GAP}px`, top: "auto" }
      : { top: `${anchor.bottom + POPOVER_GAP}px`, bottom: "auto" }),
  };
}

function clippedView(scroller: HTMLElement) {
  const own = scroller.getBoundingClientRect();
  let top = own.top;
  let bottom = own.bottom;
  let node = scroller.parentElement;
  while (node && node !== document.body) {
    const style = getComputedStyle(node);
    if (style.overflowY !== "visible") {
      const rect = node.getBoundingClientRect();
      top = Math.max(top, rect.top);
      bottom = Math.min(bottom, rect.bottom);
    }
    node = node.parentElement;
  }
  return { top, bottom };
}

async function scrollActiveIntoView() {
  await nextTick();
  const current = listEl.value as HTMLElement | { $el?: Node } | null;
  const results = current instanceof HTMLElement
    ? current
    : current?.$el instanceof HTMLElement
      ? current.$el
      : null;
  const scroller = activePane.value === "categories"
    ? root.value?.querySelector<HTMLElement>(".composer-suggest-categories")
    : results;
  const target = activePane.value === "categories"
    ? scroller?.querySelectorAll<HTMLElement>("button")[categoryIndex.value]
    : results?.querySelector<HTMLElement>(`[data-nav-index="${activeIndex.value}"]`);
  if (!scroller || !target) return;
  const view = clippedView(scroller);
  const item = target.getBoundingClientRect();
  scroller.scrollTop = scrollTopToReveal(scroller.scrollTop, view.top, view.bottom, item.top, item.bottom);
}

async function layout() {
  await nextTick();
  updatePosition();
  await scrollActiveIntoView();
}

watch(() => [props.anchor, navigationEntries.value.length] as const, () => {
  void layout();
});
watch([activePane, categoryIndex, activeIndex], () => {
  void scrollActiveIntoView();
});
watch(() => props.defaultCategory, resetCategory, { immediate: true });
watch(() => props.query, (query) => {
  searchQuery.value = query;
  activeIndex.value = 0;
});
watch(searchQuery, () => {
  activeIndex.value = 0;
});

function loadMore(group: ComposerSuggestGroup) {
  const key = `${activeCategory.value?.id}:${group.id}`;
  const total = filteredGroups.value.find((item) => item.id === group.id)?.items.length ?? 0;
  visibleCounts[key] = nextCascadeVisibleCount(visibleCounts[key], total, PAGE_SIZE);
  const entries = navigationEntries.value;
  const moreIndex = entries.findIndex((entry) => entry.more?.id === group.id);
  activeIndex.value = moreIndex >= 0 ? moreIndex : Math.max(entries.length - 1, 0);
}

function handleKeydown(event: KeyboardEvent) {
  if (event.isComposing || event.keyCode === 229 || event.altKey || event.metaKey || event.ctrlKey || event.shiftKey) return false;
  if (event.target instanceof HTMLInputElement && ["ArrowLeft", "ArrowRight"].includes(event.key)) return false;
  if (activeCategory.value?.drill && event.key === "Escape" && drilledGroupId.value) {
    event.preventDefault();
    event.stopPropagation();
    drilledGroupId.value = "";
    activeIndex.value = 0;
    activePane.value = "results";
    return true;
  }
  const result = navigateCascade(
    {
      pane: activePane.value,
      categoryIndex: categoryIndex.value,
      resultIndex: activeIndex.value,
    },
    event.key,
    props.categories.length,
    navigationEntries.value.length,
  );
  if (result.intent === "close") emit("close");
  if (!result.handled) return false;
  event.preventDefault();
  event.stopPropagation();
  activePane.value = result.state.pane;
  categoryIndex.value = result.state.categoryIndex;
  activeIndex.value = result.state.resultIndex;
  if (result.intent === "enter-results" && activeCategory.value?.action) {
    emit("category-action", activeCategory.value.action);
    return true;
  }
  if (result.intent === "activate-result") {
    const entry = navigationEntries.value[activeIndex.value];
    if (entry?.drill) {
      drilledGroupId.value = entry.drill;
      activeIndex.value = 0;
      return true;
    }
    if (entry?.item) emit("select", entry.item);
    if (entry?.more) loadMore(entry.more);
  }
  return true;
}

function pickSession(item: InboxItem) {
  emit("select", {
    id: item.sessionId,
    kind: "session",
    label: inboxListTitle(item, []),
    leading: "session",
  });
}

defineExpose({ handleKeydown });

function onViewportChange() {
  updatePosition();
}

let unbindDismiss: (() => void) | undefined;

onMounted(() => {
  void layout();
  window.addEventListener("resize", onViewportChange);
  window.addEventListener("scroll", onViewportChange, true);
  unbindDismiss = bindDismissableLayer({
    // 点在输入区继续改 @ 查询时不关；发送旁 + 由 openAttachMenu 自己切换
    contains: (target) =>
      Boolean(
        root.value?.contains(target)
        || (target instanceof Element && (
          target.closest(".composer-field")
          || target.closest("[data-composer-attach]")
        )),
      ),
    onDismiss: () => emit("close"),
  });
});
onBeforeUnmount(() => {
  unbindDismiss?.();
  window.removeEventListener("resize", onViewportChange);
  window.removeEventListener("scroll", onViewportChange, true);
});
</script>

<template>
  <!-- 与 UiSelect 相同：Teleport + fixed 浮层，不占输入框布局 -->
  <Teleport to="body">
    <div
      v-if="anchor"
      ref="root"
      class="ds-select-popover is-floating composer-suggest-menu"
      :data-placement="placement"
      role="listbox"
      :aria-label="ariaLabel"
      :style="popoverStyle"
    >
      <nav class="composer-suggest-categories vs-scroll" aria-label="引用类型">
        <button
          v-for="(category, index) in categories"
          :key="category.id"
          type="button"
          :data-active="index === categoryIndex ? '' : undefined"
          :data-focused="index === categoryIndex && activePane === 'categories' ? '' : undefined"
          @mousedown.prevent
          @mousemove="activePane = 'categories'; selectCategory(index)"
          @click="activateCategory(index)"
        >
          <Paperclip v-if="category.id === 'file'" :size="14" />
          <MessageSquare v-else-if="category.id === 'session'" :size="14" />
          <CircleDot v-else-if="category.id === 'issue'" :size="14" />
          <GitPullRequest v-else-if="category.id === 'pullRequest'" :size="14" />
          <Bot v-else-if="category.id === 'agent'" :size="14" />
          <MessageSquare v-else-if="category.id === 'feishu' || category.id === 'integration'" :size="14" />
          <Sparkles v-else-if="category.id === 'skill'" :size="14" />
          <Network v-else-if="category.id === 'mcp'" :size="14" />
          <Hash v-else-if="category.id === 'task'" :size="14" />
          <FolderKanban v-else-if="category.id === 'requirement'" :size="14" />
          <GitBranch v-else-if="category.id === 'workflow'" :size="14" />
          <Workflow v-else-if="category.id === 'automation'" :size="14" />
          <LayoutDashboard v-else-if="category.id === 'canvas'" :size="14" />
          <Paperclip v-else :size="14" />
          <span>{{ category.label }}</span>
          <ChevronRight v-if="!category.action" :size="13" />
        </button>
      </nav>
      <section class="composer-suggest-results" :class="{ 'is-integrations': showIntegrationList || Boolean(drilledGroupId) }">
        <label v-if="!activeCategory?.action" class="ds-select-search">
          <Search :size="14" />
          <input
            v-model="searchQuery"
            :placeholder="t('select.searchPlaceholder')"
            @focus="activePane = 'results'"
            @keydown="handleKeydown"
          />
        </label>
        <InboxList
          v-if="activeCategory?.id === 'session' && sessionRows.length"
          ref="listEl"
          :items="sessionRows"
          :active-index="activePane === 'results' ? activeIndex : -1"
          @hover="(index: number) => { activePane = 'results'; activeIndex = index; }"
          @select="pickSession"
        />
        <div v-else-if="activeCategory?.id === 'session'" class="ds-select-empty">
          {{ activeCategory?.emptyText || t("select.empty") }}
        </div>
        <div v-else-if="showIntegrationList" ref="listEl" class="ds-select-list composer-suggest-integrations vs-scroll" @mousedown.prevent>
          <button
            v-for="(group, index) in integrationEntries"
            :key="drillKey(group)"
            type="button"
            class="ds-select-option composer-suggest-integration"
            :data-nav-index="index"
            :data-active="activePane === 'results' && activeIndex === index ? '' : undefined"
            @mousemove="activePane = 'results'; activeIndex = index"
            @click="drilledGroupId = drillKey(group); activeIndex = 0"
          >
            <ChannelMark class="composer-suggest-channel-mark" :type="group.channelType ?? 'feishu'" />
            <span class="ds-select-option-body">
              <span class="ds-select-option-label">{{ group.drillLabel || group.label }}</span>
            </span>
            <ChevronRight :size="13" />
          </button>
        </div>
        <div v-else ref="listEl" class="ds-select-list vs-scroll" @mousedown.prevent>
          <button
            v-if="drilledGroupId"
            type="button"
            class="composer-suggest-back"
            @click="drilledGroupId = ''; activeIndex = 0"
          >{{ t("common.back") }}</button>
          <template v-for="group in visibleGroups" :key="group.id">
            <div v-if="group.items.length" class="ds-select-group">
              <div v-if="group.label" class="ds-select-group-label">
                <span>{{ group.label }}</span>
                <span>{{ group.items.length }}/{{ filteredGroups.find((item) => item.id === group.id)?.items.length }}</span>
              </div>
              <div
                v-for="item in group.items"
                :key="`${item.kind}:${item.id}`"
                class="ds-select-option"
                :class="{ 'has-description': Boolean(item.description) }"
                role="option"
                :data-nav-index="navigationEntries.findIndex((entry) => entry.item === item)"
                :data-active="activePane === 'results' && navigationEntries.findIndex((entry) => entry.item === item) === activeIndex ? '' : undefined"
                aria-selected="false"
                @mousemove="activePane = 'results'; activeIndex = navigationEntries.findIndex((entry) => entry.item === item)"
                @click="emit('select', item)"
              >
                <AgentAvatar
                  v-if="item.avatar"
                  class="ds-avatar"
                  :value="item.avatar"
                  :name="item.label"
                  :size="null"
                />
                <span v-else class="composer-suggest-leading">
                  <CliSourceIcon v-if="item.owner" :owner="item.owner" :size="14" />
                  <FileTypeIcon
                    v-else-if="item.leading === 'file' || item.leading === 'folder' || item.isDirectory"
                    :name="item.label"
                    :directory="Boolean(item.isDirectory || item.leading === 'folder')"
                    :size="14"
                  />
                  <Network v-else-if="item.leading === 'mcp'" :size="14" />
                  <Sparkles v-else-if="item.leading === 'sparkles'" :size="14" />
                  <Hash v-else-if="item.leading === 'hash'" :size="14" />
                  <FolderKanban v-else-if="item.leading === 'requirement'" :size="14" />
                  <GitBranch v-else-if="item.leading === 'workflow'" :size="14" />
                  <Workflow v-else-if="item.leading === 'automation'" :size="14" />
                  <MessageSquare v-else-if="item.leading === 'session' || item.leading === 'feishu'" :size="14" />
                  <FolderOpen v-else-if="item.leading === 'picker'" :size="14" />
                  <LayoutDashboard v-else-if="item.leading === 'canvas'" :size="14" />
                  <Bot v-else :size="14" />
                </span>
                <span class="ds-select-option-body">
                  <span class="ds-select-option-label">{{ item.label }}</span>
                  <span v-if="item.description" class="ds-select-option-desc">{{ item.description }}</span>
                </span>
              </div>
              <button
                v-if="group.items.length < (filteredGroups.find((item) => item.id === group.id)?.items.length ?? 0)"
                type="button"
                class="composer-suggest-more"
                :data-nav-index="navigationEntries.findIndex((entry) => entry.more?.id === group.id)"
                :data-active="activePane === 'results' && navigationEntries.findIndex((entry) => entry.more?.id === group.id) === activeIndex ? '' : undefined"
                @mousemove="activePane = 'results'; activeIndex = navigationEntries.findIndex((entry) => entry.more?.id === group.id)"
                @click="loadMore(group)"
              >
                {{ t("select.loadMore", { n: Math.min(PAGE_SIZE, (filteredGroups.find((item) => item.id === group.id)?.items.length ?? 0) - group.items.length) }) }}
              </button>
            </div>
          </template>
          <div v-if="!navigationEntries.length" class="ds-select-empty">
            {{ activeCategory?.emptyText || t("select.empty") }}
          </div>
        </div>
      </section>
    </div>
  </Teleport>
</template>
