<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { LoaderCircle } from "@lucide/vue";
import AgentLiveStatus from "../AgentLiveStatus.vue";
import { defaultChatTargetValue } from "../chat/chat-target-options";
import FileTypeIcon from "../FileTypeIcon.vue";
import Codicon from "../ui/Codicon.vue";
import UiButton from "../ui/UiButton.vue";
import UiCollapse from "../ui/UiCollapse.vue";
import { isWorkflowNodeSession } from "../../domain/workflow";
import type { ChatSession } from "../../domain/types";
import { t } from "../../i18n";
import { useAppStore } from "../../stores/app";
import { findOpenEmptyChatSession } from "../../stores/chat-open-tabs";
import {
  projectSwitchWorkers,
  recentIdleStatus,
  type HomeProject,
} from "../../views/dashboard/project-home";
import {
  RUN_MENU_TAB_PAGE,
  applyStoredOrder,
  mergeVisibleOrder,
  nextShownTabCount,
  readExpandedProjectIds,
  reorderIds,
  runMenuOrder,
  shownTabCount,
  writeExpandedProjectIds,
  writeRunMenuOrder,
} from "../../views/dashboard/requirement-run-menu";

const props = defineProps<{
  rows: HomeProject[];
  selectedId: string | null;
  activeSessionId: string;
}>();

const emit = defineEmits<{
  "select-project": [id: string];
  "select-session": [projectId: string, sessionId: string];
  context: [row: HomeProject, event: MouseEvent];
}>();

const store = useAppStore();
const expanded = ref(readExpandedProjectIds());
const shownTabs = ref<Record<string, number>>({});
const projectListEl = ref<HTMLElement | null>(null);
const dragging = ref<{ kind: "project" | "session"; id: string; projectId?: string } | null>(null);
let suppressClick = false;

function chatSessions(projectId: string) {
  const taskIds = new Set((store.data?.tasks ?? []).map((task) => task.sessionId));
  return (store.data?.sessions ?? []).filter((session) =>
    session.projectId === projectId
    && !taskIds.has(session.id)
    && !isWorkflowNodeSession(session.id),
  );
}

function tabsFor(projectId: string) {
  const sessions = chatSessions(projectId);
  const byId = new Map(sessions.map((item) => [item.id, item]));
  const opened = store.hasOpenSessionTabs(projectId)
    ? store.openedSessionIds(projectId)
    : sessions.map((item) => item.id);
  return opened
    .map((id) => byId.get(id))
    .filter((item): item is NonNullable<typeof item> => Boolean(item));
}

function ensureTabs(projectId: string) {
  store.seedOpenSessionTabs(projectId, chatSessions(projectId).map((item) => item.id));
}

function isExpanded(projectId: string) {
  return expanded.value.has(projectId);
}

function persistExpanded() {
  writeExpandedProjectIds(expanded.value);
}

function toggle(projectId: string) {
  const next = new Set(expanded.value);
  if (next.has(projectId)) next.delete(projectId);
  else next.add(projectId);
  expanded.value = next;
  persistExpanded();
}

function expand(projectId: string) {
  if (isExpanded(projectId)) return;
  toggle(projectId);
}

watch(
  () => [props.selectedId, props.activeSessionId] as const,
  ([projectId, sessionId]) => {
    if (!projectId || !sessionId) return;
    expand(projectId);
  },
);

const visibleIds = computed(() => props.rows.map((row) => row.id));
const allExpanded = computed(() =>
  visibleIds.value.length > 0 && visibleIds.value.every((id) => expanded.value.has(id)),
);
const allCollapsed = computed(() => visibleIds.value.every((id) => !expanded.value.has(id)));

function expandAll() {
  const next = new Set(expanded.value);
  for (const id of visibleIds.value) {
    ensureTabs(id);
    next.add(id);
  }
  expanded.value = next;
  persistExpanded();
}

function collapseAll() {
  const next = new Set(expanded.value);
  for (const id of visibleIds.value) next.delete(id);
  expanded.value = next;
  persistExpanded();
}

function visibleTabs(projectId: string) {
  const tabs = tabsFor(projectId);
  const activeIndex = tabs.findIndex((item) => item.id === props.activeSessionId && projectId === props.selectedId);
  const shown = shownTabCount(tabs.length, shownTabs.value[projectId] ?? RUN_MENU_TAB_PAGE, activeIndex);
  return {
    items: tabs.slice(0, shown),
    more: tabs.length > shown,
    total: tabs.length,
  };
}

function showMore(projectId: string) {
  const total = tabsFor(projectId).length;
  shownTabs.value = {
    ...shownTabs.value,
    [projectId]: nextShownTabCount(shownTabs.value[projectId] ?? RUN_MENU_TAB_PAGE, total),
  };
}

function isActiveTab(projectId: string, sessionId: string) {
  return projectId === props.selectedId && sessionId === props.activeSessionId;
}

function projectSelected(projectId: string) {
  return projectId === props.selectedId && !props.activeSessionId;
}

function sessionIdle(session: ChatSession) {
  const agent = store.data?.agents.find((item) => item.id === session.lastRunAgentId);
  return recentIdleStatus(
    session.lastRunAt,
    agent ? { key: agent.id, name: agent.name, image: agent.avatar } : null,
  );
}

function closableSessionIds(projectId: string) {
  return tabsFor(projectId)
    .map((item) => item.id)
    .filter((id) => !store.sessionProcessing(id));
}

function closeSessions(projectId: string, sessionIds: string[]) {
  const closing = new Set(sessionIds.filter((id) => !store.sessionProcessing(id)));
  if (!closing.size) return;
  const remaining = tabsFor(projectId).map((item) => item.id).filter((id) => !closing.has(id));
  store.closeOpenSessionTabs(projectId, [...closing]);
  const active = store.activeSessionId;
  if (active && closing.has(active)) {
    const next = remaining.at(-1);
    if (next) {
      emit("select-session", projectId, next);
      return;
    }
  }
  if (props.activeSessionId && closing.has(props.activeSessionId)) {
    emit("select-project", projectId);
  }
}

async function createChat(projectId: string) {
  if (suppressClick || dragging.value) return;
  ensureTabs(projectId);
  expand(projectId);
  const sessions = chatSessions(projectId);
  const byId = new Map(sessions.map((item) => [item.id, item]));
  const reusable = findOpenEmptyChatSession(
    store.openedSessionIds(projectId),
    (id) => byId.get(id),
    (id) => store.messages[id],
  );
  if (reusable) {
    emit("select-session", projectId, reusable);
    return;
  }
  const target = defaultChatTargetValue(store.data?.agents ?? [], store.data?.squads ?? []);
  if (!target) return;
  const created = await store.createChatSession(projectId, target);
  if (!created) return;
  emit("select-session", projectId, created.id);
}

function onProjectClick(row: HomeProject) {
  if (suppressClick || dragging.value) return;
  ensureTabs(row.id);
  toggle(row.id);
  emit("select-project", row.id);
}

function onSessionClick(projectId: string, sessionId: string) {
  if (suppressClick || dragging.value) return;
  ensureTabs(projectId);
  emit("select-session", projectId, sessionId);
}

function layoutTop(el: HTMLElement) {
  const rect = el.getBoundingClientRect();
  const transform = getComputedStyle(el).transform;
  if (!transform || transform === "none") return rect.top;
  return rect.top - new DOMMatrix(transform).m42;
}

function startDrag(
  kind: "project" | "session",
  id: string,
  event: PointerEvent,
  projectId?: string,
) {
  if (event.button !== 0) return;
  const startX = event.clientX;
  const startY = event.clientY;
  let started = false;

  const move = (ev: PointerEvent) => {
    if (!started) {
      if (Math.hypot(ev.clientX - startX, ev.clientY - startY) < 5) return;
      started = true;
      suppressClick = true;
      dragging.value = { kind, id, projectId };
    }
    const current = dragging.value;
    if (!current) return;
    if (current.kind === "project") {
      const list = projectListEl.value;
      if (!list) return;
      const rows = [...list.querySelectorAll<HTMLElement>(":scope > li[data-id]")];
      applyDrop(rows, current.id, ev.clientY, (fromId, toId, after) => {
        const visible = props.rows.map((row) => row.id);
        const nextVisible = reorderIds(visible, fromId, toId, after);
        if (nextVisible.join("|") === visible.join("|")) return;
        const stored = runMenuOrder.value;
        const full = stored.length
          ? mergeVisibleOrder(
            [...stored, ...visible.filter((item) => !stored.includes(item))],
            visible,
            nextVisible,
          )
          : nextVisible;
        writeRunMenuOrder(full);
      }, ".req-run-menu-item");
      return;
    }
    const ownerId = current.projectId;
    if (!ownerId) return;
    const list = projectListEl.value?.querySelector<HTMLElement>(`[data-tabs="${ownerId}"]`);
    if (!list) return;
    const rows = [...list.querySelectorAll<HTMLElement>(":scope > li[data-id]")];
    applyDrop(rows, current.id, ev.clientY, (fromId, toId, after) => {
      ensureTabs(ownerId);
      const currentIds = tabsFor(ownerId).map((item) => item.id);
      const next = reorderIds(currentIds, fromId, toId, after);
      if (next.join("|") === currentIds.join("|")) return;
      store.reorderOpenSessionTabs(ownerId, next);
    });
  };

  const end = () => {
    dragging.value = null;
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", end);
    window.removeEventListener("pointercancel", end);
    window.setTimeout(() => {
      suppressClick = false;
    }, 0);
  };

  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", end);
  window.addEventListener("pointercancel", end);
}

function applyDrop(
  rows: HTMLElement[],
  activeId: string,
  clientY: number,
  commit: (fromId: string, toId: string, after: boolean) => void,
  hitSelector?: string,
) {
  let target: HTMLElement | null = null;
  let after = false;
  for (const row of rows) {
    const rowId = row.dataset.id;
    if (!rowId || rowId === activeId) continue;
    const hit = hitSelector ? row.querySelector<HTMLElement>(hitSelector) ?? row : row;
    const top = layoutTop(hit);
    const height = hit.getBoundingClientRect().height;
    if (clientY < top + height / 2) {
      target = row;
      after = false;
      break;
    }
    target = row;
    after = true;
  }
  if (!target?.dataset.id) return;
  commit(activeId, target.dataset.id, after);
}

const orderedRows = computed(() => applyStoredOrder(props.rows, runMenuOrder.value));
</script>

<template>
  <div class="req-run-menu-panel">
    <div class="req-run-menu-toolbar">
      <UiButton
        variant="ghost"
        size="icon"
        :tip="t('dashboard.run.expandAll')"
        :disabled="allExpanded"
        @click="expandAll"
      >
        <Codicon name="expand-all" :size="16" />
      </UiButton>
      <UiButton
        variant="ghost"
        size="icon"
        :tip="t('dashboard.run.collapseAll')"
        :disabled="allCollapsed"
        @click="collapseAll"
      >
        <Codicon name="collapse-all" :size="16" />
      </UiButton>
    </div>
    <ul
      ref="projectListEl"
      class="req-run-menu vs-scroll"
      role="tree"
      :aria-label="t('dashboard.run.menuLabel')"
    >
    <li
      v-for="row in orderedRows"
      :key="row.id"
      :data-id="row.id"
      class="req-run-menu-group"
      role="none"
      :class="{ 'is-dragging': dragging?.kind === 'project' && dragging.id === row.id }"
    >
      <div
        class="req-run-menu-item"
        role="treeitem"
        :aria-label="row.name"
        :aria-expanded="isExpanded(row.id)"
        :aria-selected="row.id === selectedId"
        :class="{
          selected: projectSelected(row.id),
          unread: row.unreadCount > 0,
          expanded: isExpanded(row.id),
        }"
        @click="onProjectClick(row)"
        @pointerdown="startDrag('project', row.id, $event)"
        @contextmenu="emit('context', row, $event)"
      >
        <span class="req-run-menu-twist">
          <FileTypeIcon :name="row.name" directory :open="isExpanded(row.id)" :size="16" />
          <Codicon
            name="chevron-down"
            class="tree-chevron"
            :class="{ 'is-open': isExpanded(row.id) }"
            :size="16"
          />
        </span>
        <span class="req-run-menu-title">
          <span class="req-run-menu-name">{{ row.name }}</span>
          <i v-if="row.unreadCount" class="inbox-unread-dot" />
        </span>
        <span class="req-run-menu-aside" @click.stop @pointerdown.stop>
          <span v-if="!isExpanded(row.id)" class="req-run-menu-live">
            <AgentLiveStatus
              :session-ids="row.sessionIds"
              :fallback="projectSwitchWorkers(row).workers"
              :idle-label="projectSwitchWorkers(row).idleLabel"
              :size="16"
              :max="3"
              stage-only
              :dialog-title="t('dashboard.col.workers')"
            />
          </span>
          <span class="req-run-menu-actions">
            <button
              type="button"
              class="req-run-menu-action"
              :aria-label="t('chat.newChat')"
              @click="createChat(row.id)"
            >
              <Codicon name="add" :size="16" />
            </button>
            <button
              type="button"
              class="req-run-menu-action"
              :aria-label="t('chat.closeAll')"
              :disabled="!closableSessionIds(row.id).length"
              @click="closeSessions(row.id, closableSessionIds(row.id))"
            >
              <Codicon name="check" :size="16" />
            </button>
          </span>
        </span>
      </div>
      <UiCollapse>
        <ul
          v-if="isExpanded(row.id)"
          class="req-run-menu-tabs"
          role="group"
          :data-tabs="row.id"
        >
          <li
            v-for="(tab, index) in visibleTabs(row.id).items"
            :key="tab.id"
            :data-id="tab.id"
            role="none"
            :class="{
              selected: isActiveTab(row.id, tab.id),
              'is-dragging': dragging?.kind === 'session' && dragging.id === tab.id,
              'is-guide-end': index === visibleTabs(row.id).items.length - 1 && !visibleTabs(row.id).more,
            }"
            @pointerdown="startDrag('session', tab.id, $event, row.id)"
          >
            <div
              class="req-run-menu-tab"
              role="treeitem"
              :aria-label="tab.title || t('chat.newChat')"
              :aria-selected="isActiveTab(row.id, tab.id)"
              :class="{ selected: isActiveTab(row.id, tab.id) }"
              @click="onSessionClick(row.id, tab.id)"
            >
              <span class="req-run-menu-mark" aria-hidden="true">
                <span
                  v-if="store.sessionProcessing(tab.id)"
                  class="process-spinner"
                >
                  <LoaderCircle :size="14" />
                </span>
                <i v-else class="req-run-menu-dot" />
              </span>
              <span class="req-run-menu-tab-title">{{ tab.title || t("chat.newChat") }}</span>
              <span class="req-run-menu-aside" @click.stop @pointerdown.stop>
                <span class="req-run-menu-live">
                  <AgentLiveStatus
                    :session-ids="[tab.id]"
                    :fallback="sessionIdle(tab).workers"
                    :idle-label="sessionIdle(tab).idleLabel"
                    :size="16"
                    :max="3"
                    stage-only
                    separate
                    :dialog-title="t('dashboard.col.workers')"
                  />
                </span>
                <span
                  v-if="!store.sessionProcessing(tab.id)"
                  class="req-run-menu-actions"
                >
                  <button
                    type="button"
                    class="req-run-menu-action"
                    :aria-label="t('chat.close')"
                    @click="closeSessions(row.id, [tab.id])"
                  >
                    <Codicon name="check" :size="16" />
                  </button>
                </span>
              </span>
            </div>
          </li>
          <li
            v-if="!visibleTabs(row.id).total"
            class="req-run-menu-empty is-guide-end"
          >
            {{ t("dashboard.run.noTabs") }}
          </li>
          <li v-else-if="visibleTabs(row.id).more" class="is-guide-end">
            <button type="button" class="req-run-menu-more" @click="showMore(row.id)">
              {{ t("dashboard.run.showMore") }}
            </button>
          </li>
        </ul>
      </UiCollapse>
    </li>
    </ul>
  </div>
</template>
