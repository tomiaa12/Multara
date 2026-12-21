<script setup lang="ts">
import { computed, ref } from "vue";
import { ChevronRight, LoaderCircle, MessageSquare } from "@lucide/vue";
import RequirementProjectRow from "./RequirementProjectRow.vue";
import UiCollapse from "../ui/UiCollapse.vue";
import { isWorkflowNodeSession } from "../../domain/workflow";
import { t } from "../../i18n";
import { useAppStore } from "../../stores/app";
import { projectSwitchWorkers, type HomeProject } from "../../views/dashboard/project-home";
import {
  RUN_MENU_TAB_PAGE,
  applyStoredOrder,
  mergeVisibleOrder,
  nextShownTabCount,
  readCollapsedProjectIds,
  reorderIds,
  runMenuOrder,
  shownTabCount,
  writeCollapsedProjectIds,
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
const collapsed = ref(readCollapsedProjectIds());
const shownTabs = ref<Record<string, number>>({});
const projectListEl = ref<HTMLElement | null>(null);
const dragging = ref<{ kind: "project" | "session"; id: string; projectId?: string } | null>(null);
let suppressClick = false;

const unreadBySession = computed(() => {
  const counts = new Map<string, number>();
  for (const item of store.data?.inbox ?? []) {
    if (item.archivedAt || item.unreadCount <= 0) continue;
    counts.set(item.sessionId, (counts.get(item.sessionId) ?? 0) + item.unreadCount);
  }
  return counts;
});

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
  return !collapsed.value.has(projectId);
}

function persistCollapsed() {
  writeCollapsedProjectIds(collapsed.value);
}

function toggle(projectId: string) {
  const next = new Set(collapsed.value);
  if (next.has(projectId)) next.delete(projectId);
  else next.add(projectId);
  collapsed.value = next;
  persistCollapsed();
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

function onProjectClick(row: HomeProject) {
  if (suppressClick || dragging.value) return;
  ensureTabs(row.id);
  emit("select-project", row.id);
}

function onSessionClick(projectId: string, sessionId: string) {
  if (suppressClick || dragging.value) return;
  ensureTabs(projectId);
  emit("select-session", projectId, sessionId);
}

function onToggle(projectId: string) {
  if (suppressClick || dragging.value) return;
  toggle(projectId);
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
  <ul
    ref="projectListEl"
    class="req-run-menu vs-scroll"
    :aria-label="t('dashboard.run.menuLabel')"
  >
    <li
      v-for="row in orderedRows"
      :key="row.id"
      :data-id="row.id"
      class="req-run-menu-group"
      :class="{ 'is-dragging': dragging?.kind === 'project' && dragging.id === row.id }"
    >
      <div
        class="req-run-menu-item"
        :class="{ selected: row.id === selectedId, unread: row.unreadCount > 0, expanded: isExpanded(row.id) }"
        @pointerdown="startDrag('project', row.id, $event)"
        @contextmenu="emit('context', row, $event)"
      >
        <button
          type="button"
          class="req-run-menu-toggle"
          :aria-expanded="isExpanded(row.id)"
          :aria-label="isExpanded(row.id) ? t('dashboard.tagsCollapse') : t('dashboard.tagsExpand')"
          @click.stop="onToggle(row.id)"
        >
          <ChevronRight :size="14" />
        </button>
        <button
          type="button"
          class="req-run-menu-project"
          @click="onProjectClick(row)"
        >
          <RequirementProjectRow
            :name="row.name"
            :session-ids="row.sessionIds"
            :workers="projectSwitchWorkers(row).workers"
            :idle-label="projectSwitchWorkers(row).idleLabel"
            :unread-count="row.unreadCount"
          />
        </button>
      </div>
      <UiCollapse>
        <ul
          v-if="isExpanded(row.id)"
          class="req-run-menu-tabs"
          :data-tabs="row.id"
        >
          <li
            v-for="tab in visibleTabs(row.id).items"
            :key="tab.id"
            :data-id="tab.id"
            :class="{
              selected: row.id === selectedId && tab.id === activeSessionId,
              'is-dragging': dragging?.kind === 'session' && dragging.id === tab.id,
            }"
            @pointerdown="startDrag('session', tab.id, $event, row.id)"
          >
            <button
              type="button"
              class="req-run-menu-tab"
              :class="{ selected: row.id === selectedId && tab.id === activeSessionId }"
              @click="onSessionClick(row.id, tab.id)"
            >
              <span
                v-if="store.sessionProcessing(tab.id)"
                class="req-run-menu-tab-icon process-spinner"
                aria-hidden="true"
              >
                <LoaderCircle :size="14" />
              </span>
              <MessageSquare v-else class="req-run-menu-tab-icon" :size="14" />
              <span class="req-run-menu-tab-title">{{ tab.title || t("chat.newChat") }}</span>
              <UiCountBadge
                v-if="unreadBySession.get(tab.id)"
                tone="primary"
                :count="unreadBySession.get(tab.id)"
              />
            </button>
          </li>
          <li v-if="!visibleTabs(row.id).total" class="req-run-menu-empty">
            {{ t("dashboard.run.noTabs") }}
          </li>
          <li v-else-if="visibleTabs(row.id).more">
            <button type="button" class="req-run-menu-more" @click="showMore(row.id)">
              {{ t("dashboard.run.showMore") }}
            </button>
          </li>
        </ul>
      </UiCollapse>
    </li>
  </ul>
</template>
