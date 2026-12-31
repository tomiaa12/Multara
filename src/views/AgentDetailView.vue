<script setup lang="ts">
import SkillActions from "../components/SkillActions.vue";
import type { ActionChanges } from "../services/backend";
import { computed, onMounted, onUnmounted, reactive, ref, watch } from "vue";
import { vMotion } from "../ui/motion";
import { vDetailsMotion } from "../ui/motion";
import { Trash2, Wrench } from "@lucide/vue";
import SegmentedTabs from "../components/ui/SegmentedTabs.vue";
import EditorWithDiff from "../components/workbench/EditorWithDiff.vue";
import WorkspaceFileTree from "../components/workbench/WorkspaceFileTree.vue";
import MarkdownPreview from "../components/workbench/MarkdownPreview.vue";
import MarkdownSourceSwitch from "../components/workbench/MarkdownSourceSwitch.vue";
import { currentDocumentTheme, monacoThemeName, watchDocumentTheme } from "../editor/monaco-workspace";
import { useRoute, useRouter } from "vue-router";
import type { Agent, AgentActivityRecord, FileEntry, InboxItem, RunStatistics, UsageDay } from "../domain/types";
import { isMiku } from "../domain/types";
import AgentAvatar from "../components/AgentAvatar.vue";
import CliSourceIcon from "../components/CliSourceIcon.vue";
import AvatarPicker from "../components/AvatarPicker.vue";
import ProviderLogo from "../components/ProviderLogo.vue";
import RuntimeModelSelect from "../components/RuntimeModelSelect.vue";
import RuntimeSelect from "../components/RuntimeSelect.vue";
import { confirmDialog } from "../components/ui/confirm-dialog";
import { withoutDelegatedUnread } from "../domain/inbox";
import { locale, t } from "../i18n";
import { agentSystemContext, getRunStatistics, listAgentMemory, listAgentRuns, readAgentMemory, writeAgentMemory, type AgentMemoryFile, type AgentSystemContext } from "../services/backend";
import { useAppStore } from "../stores/app";
import InboxList from "./inbox/InboxList.vue";
import { sortedInboxItems } from "./inbox/inbox-row";
import { relativeTime, taskStatusLabel } from "./task-board";
import { emptyUsageDay, formatDuration, formatTokens, formatUsd, totalTokens } from "./usage-format";
import { syncDraft } from "./draft-sync";

type DetailSection = "overview" | "stats" | "capabilities" | "settings";
type CapabilityTab = "instructions" | "skills" | "mcp" | "memory";

const STAT_RANGES = computed(() => [
  { days: "7", label: t("agent.stats.days", { n: 7 }) },
  { days: "30", label: t("agent.stats.days", { n: 30 }) },
  { days: "90", label: t("agent.stats.days", { n: 90 }) },
]);

const route = useRoute();
const router = useRouter();
const store = useAppStore();
const section = ref<DetailSection>("overview");
const capabilityTab = ref<CapabilityTab>("instructions");
const productMode = ref<"preview" | "source">("source");
const notesMode = ref<"preview" | "source">("source");
const memoryMode = ref<"preview" | "source">("source");
const stickyScroll = computed(() => store.data?.settings.stickyScroll !== "false");
const wordWrap = computed(() => store.data?.settings.wordWrap === "true");
const editorTheme = ref(monacoThemeName(currentDocumentTheme()));
let stopThemeWatch: (() => void) | undefined;
let instructionSaveTimer = 0;
const busy = ref(false);
const error = ref("");
const removeError = ref("");
const runs = ref<AgentActivityRecord[]>([]);
const stats = ref<RunStatistics | null>(null);
const statsRange = ref("30");
const statsError = ref("");
const agent = computed(() => store.data?.agents.find((item) => item.id === String(route.params.agentId)) ?? null);
const isChief = computed(() => agent.value ? isMiku(agent.value) : false);
const runtime = computed(() => store.data?.runtimes.find((item) => item.id === agent.value?.runtimeId) ?? null);
const tasks = computed(() =>
  (store.data?.tasks ?? [])
    .filter((task) => task.agentId === agent.value?.id)
    .sort((a, b) => b.updatedAt.localeCompare(a.updatedAt)),
);

const sectionTabs = computed(() => [
  { id: "overview", label: t("agent.tab.overview") },
  { id: "stats", label: t("agent.tab.stats") },
  { id: "capabilities", label: t("agent.tab.capabilities") },
  { id: "settings", label: t("agent.tab.settings") },
]);

const skills = computed(() => store.data?.resources.filter((item) => item.kind === "skill") ?? []);
const mcps = computed(() => store.data?.resources.filter((item) => item.kind === "mcp") ?? []);
const selectedSkills = computed(() => skills.value.filter((item) => draft.skillIds.includes(item.id)));
const selectedMcps = computed(() => mcps.value.filter((item) => draft.mcpIds.includes(item.id)));
type ResourceFilter = "all" | "on" | "off";
const resourceFilter = ref<ResourceFilter>("all");
const resourceQuery = ref("");
const pickedSkillIds = ref(new Set<string>());
const selectAllSkillsEl = ref<HTMLInputElement | null>(null);
const systemContext = ref<AgentSystemContext | null>(null);
const memoryFiles = ref<AgentMemoryFile[]>([]);
const memoryName = ref("MEMORY.md");
const memoryText = ref("");
const memoryStatus = ref("");
const memoryError = ref("");
const memoryBusy = ref(false);
/** 平台附加的运行说明只给开发排查用，正式包不展示。 */
const showPlatformBrief = import.meta.env.DEV;
const enabledIds = computed(() => (capabilityTab.value === "skills" ? draft.skillIds : draft.mcpIds));
const tabResources = computed(() => (capabilityTab.value === "skills" ? skills.value : mcps.value));
/** 内置 skill 对所有智能体始终生效，计入「已开启」，不参与开关 */
const builtinSkills = computed(() => (capabilityTab.value === "skills" ? systemContext.value?.builtinSkills ?? [] : []));
const resourceCounts = computed(() => {
  const on = tabResources.value.filter((item) => enabledIds.value.includes(item.id)).length + builtinSkills.value.length;
  const total = tabResources.value.length + builtinSkills.value.length;
  return { all: total, on, off: total - on };
});

function matchesQuery(...texts: Array<string | undefined>) {
  const query = resourceQuery.value.trim().toLowerCase();
  return !query || texts.some((text) => text?.toLowerCase().includes(query));
}

/** needsAuth 表示配置要求 OAuth；是否已授权看 configStatus */
function mcpAuthLabel(resource: { needsAuth: boolean; configStatus: string }) {
  if (resource.configStatus === "needs_auth") return t("agent.mcp.needsAuth");
  if (resource.needsAuth) return t("agent.mcp.authorized");
  return t("agent.mcp.noAuth");
}

function agentDescription(item: Agent) {
  if (isMiku(item)) return t("miku.description");
  return item.description || t("agent.noDescription");
}

const memoryTreeKey = computed(() => memoryFiles.value.map((file) => file.name).join("\0"));

function listMemoryDirectory(path: string): Promise<FileEntry[]> {
  if (path) return Promise.resolve([]);
  return Promise.resolve(memoryFiles.value.map((file) => ({
    name: file.name,
    path: file.name,
    isDirectory: false,
    depth: 0,
    size: file.bytes,
    mtime: Date.parse(file.updatedAt) || undefined,
  })));
}

async function loadMemory(name = memoryName.value) {
  const id = agent.value?.id;
  if (!id) return;
  memoryError.value = "";
  try {
    const files = await listAgentMemory(id);
    if (agent.value?.id !== id) return;
    memoryFiles.value = files;
    const next = files.some((file) => file.name === name) ? name : (files[0]?.name ?? "MEMORY.md");
    memoryName.value = next;
    memoryText.value = await readAgentMemory(id, next);
  } catch (cause) {
    if (agent.value?.id !== id) return;
    memoryError.value = cause instanceof Error ? cause.message : String(cause);
  }
}

async function openMemoryFile(name: string) {
  memoryStatus.value = "";
  memoryName.value = name;
  const id = agent.value?.id;
  if (!id) return;
  try {
    memoryText.value = await readAgentMemory(id, name);
  } catch (cause) {
    memoryError.value = cause instanceof Error ? cause.message : String(cause);
  }
}

async function saveMemory() {
  const id = agent.value?.id;
  if (!id || memoryBusy.value) return;
  memoryBusy.value = true;
  memoryError.value = "";
  memoryStatus.value = "";
  const name = memoryName.value || "MEMORY.md";
  try {
    await writeAgentMemory(id, name, memoryText.value);
    if (agent.value?.id !== id) return;
    memoryStatus.value = t("agent.memory.saved");
    await loadMemory(name);
  } catch (cause) {
    if (agent.value?.id === id) memoryError.value = cause instanceof Error ? cause.message : String(cause);
  } finally {
    memoryBusy.value = false;
  }
}

const sectionHeading = computed(() => {
  if (section.value !== "capabilities") return t("agent.settings.general");
  if (capabilityTab.value === "instructions") return t("agent.cap.instructions");
  if (capabilityTab.value === "skills") return t("agent.cap.skills");
  if (capabilityTab.value === "memory") return t("agent.cap.memory");
  return t("agent.cap.mcp");
});

const visibleResources = computed(() =>
  tabResources.value.filter((item) => {
    const on = enabledIds.value.includes(item.id);
    if (resourceFilter.value === "on" && !on) return false;
    if (resourceFilter.value === "off" && on) return false;
    return matchesQuery(item.name, item.description, item.summary, item.sourceLabel);
  }),
);
const visibleBuiltinSkills = computed(() =>
  resourceFilter.value === "off"
    ? []
    : builtinSkills.value.filter((item) =>
      matchesQuery(item.title ?? item.name, item.name, item.description),
    ),
);
const visibleSkillRows = computed(() => (capabilityTab.value === "skills" ? visibleResources.value : []));
const allVisibleSkillsPicked = computed(() => {
  const rows = visibleSkillRows.value;
  return rows.length > 0 && rows.every((item) => pickedSkillIds.value.has(item.id));
});
const someVisibleSkillsPicked = computed(() => {
  const rows = visibleSkillRows.value;
  if (!rows.length) return false;
  const count = rows.filter((item) => pickedSkillIds.value.has(item.id)).length;
  return count > 0 && count < rows.length;
});
const pickedSkillCount = computed(() =>
  [...pickedSkillIds.value].filter((id) => skills.value.some((item) => item.id === id)).length,
);

watch([someVisibleSkillsPicked, selectAllSkillsEl], () => {
  const input = selectAllSkillsEl.value;
  if (input) input.indeterminate = someVisibleSkillsPicked.value;
}, { flush: "post" });

function setSkillPicked(id: string, checked: boolean) {
  const next = new Set(pickedSkillIds.value);
  if (checked) next.add(id);
  else next.delete(id);
  pickedSkillIds.value = next;
}

function onSelectAllSkills(event: Event) {
  const checked = (event.target as HTMLInputElement).checked;
  const next = new Set(pickedSkillIds.value);
  for (const item of visibleSkillRows.value) {
    if (checked) next.add(item.id);
    else next.delete(item.id);
  }
  pickedSkillIds.value = next;
}

let resourceSave: Promise<void> = Promise.resolve();

/** Skill / MCP 开关即时保存；只提交授权列表，其余字段沿用已保存的值，不带上其它分区未保存的草稿 */
function queueResourceSave(actionChanges?: ActionChanges) {
  const agentId = agent.value?.id;
  const skillIds = [...draft.skillIds];
  const mcpIds = [...draft.mcpIds];
  // 串行保存，避免连续点击时后一次被前一次的结果覆盖
  resourceSave = resourceSave.then(async () => {
    const current = agent.value;
    if (!current || current.id !== agentId) return;
    error.value = "";
    try {
      await store.saveAgent({
        id: current.id,
        name: current.name,
        avatar: current.avatar,
        description: current.description,
        instructions: current.instructions,
        runtimeId: current.runtimeId,
        model: current.model,
        maxConcurrentTasks: current.maxConcurrentTasks,
        skillIds,
        mcpIds,
      }, actionChanges);
    } catch (cause) {
      error.value = cause instanceof Error ? cause.message : String(cause);
      draft.skillIds = [...(agent.value?.skillIds ?? [])];
      draft.mcpIds = [...(agent.value?.mcpIds ?? [])];
    }
  });
  return resourceSave;
}

function toggleResource(id: string, on: boolean) {
  const key = capabilityTab.value === "skills" ? "skillIds" : "mcpIds";
  draft[key] = on ? [...new Set([...draft[key], id])] : draft[key].filter((item) => item !== id);
  queueResourceSave();
}

function commitSkillIds(nextIds: Iterable<string>) {
  const known = new Set(skills.value.map((item) => item.id));
  const next = [...new Set([...nextIds].filter((id) => known.has(id)))];
  const same = next.length === draft.skillIds.length && next.every((id) => draft.skillIds.includes(id));
  if (same) return;
  draft.skillIds = next;
  queueResourceSave();
}

function setPickedSkillsEnabled(on: boolean) {
  const picked = pickedSkillIds.value;
  if (!picked.size) return;
  if (on) commitSkillIds([...draft.skillIds, ...picked]);
  else commitSkillIds(draft.skillIds.filter((id) => !picked.has(id)));
}

function setAllSkillsEnabled(on: boolean) {
  commitSkillIds(on ? skills.value.map((item) => item.id) : []);
}

function loadSystemContext(id: string) {
  systemContext.value = null;
  void agentSystemContext(id).then((context) => {
    if (agent.value?.id === id) systemContext.value = context;
  }).catch(() => undefined);
}

watch(() => agent.value?.id, (id) => {
  if (!id) {
    systemContext.value = null;
    return;
  }
  loadSystemContext(id);
}, { immediate: true });

watch(locale, () => {
  const id = agent.value?.id;
  if (id) loadSystemContext(id);
  void store.refreshAgentsAndSquads();
});

const activeRuns = computed(() => runs.value.filter((item) => item.status === "running" || item.status === "queued"));
const agentInboxItems = computed(() => {
  const id = agent.value?.id;
  if (!id) return [];
  const sessions = store.data?.sessions ?? [];
  const allTasks = store.data?.tasks ?? [];
  const sessionById = new Map(sessions.map((item) => [item.id, item]));
  const taskById = new Map(allTasks.map((item) => [item.id, item]));
  const taskBySession = new Map(allTasks.map((item) => [item.sessionId, item]));
  const belongs = (item: InboxItem) => {
    const session = sessionById.get(item.sessionId);
    if (session?.targetType === "agent" && session.targetId === id) return true;
    const task = (item.taskId ? taskById.get(item.taskId) : undefined) ?? taskBySession.get(item.sessionId);
    return task?.agentId === id;
  };
  const inbox = sortedInboxItems(withoutDelegatedUnread(store.data?.inbox ?? [], allTasks)).filter(belongs);
  const covered = new Set(inbox.flatMap((item) => [item.taskId ?? "", item.sessionId]));
  const missingTasks: InboxItem[] = allTasks
    .filter((task) => task.agentId === id && !task.parentTaskId && !covered.has(task.id) && !covered.has(task.sessionId))
    .map((task) => ({
      id: `task:${task.id}`,
      sessionId: task.sessionId,
      projectId: null,
      taskId: task.id,
      title: task.title,
      preview: taskStatusLabel(task.status),
      status: task.status,
      read: true,
      readMessageId: null,
      unreadCount: 0,
      createdAt: task.updatedAt,
    }));
  return [...inbox, ...missingTasks].sort((a, b) => b.createdAt.localeCompare(a.createdAt));
});

const draft = reactive<Omit<Agent, "id">>({
  name: "",
  avatar: "🤖",
  description: "",
  instructions: "",
  runtimeId: "",
  model: "auto",
  maxConcurrentTasks: 1,
  skillIds: [],
  mcpIds: [],
});

const draftBaseline: Omit<Agent, "id"> = { ...draft, skillIds: [], mcpIds: [] };

// 保存或后台刷新换出新对象时只同步用户没改过的字段；切换到另一个智能体才整份重置
watch(agent, (value, previous) => {
  if (!value) return;
  syncDraft(draft, draftBaseline, {
    name: value.name,
    avatar: value.avatar,
    description: value.description,
    instructions: value.instructions,
    runtimeId: value.runtimeId,
    model: value.model,
    maxConcurrentTasks: value.maxConcurrentTasks,
    skillIds: value.skillIds,
    mcpIds: value.mcpIds,
  }, value.id !== previous?.id);
}, { immediate: true });

watch(() => agent.value?.id, () => {
  pickedSkillIds.value = new Set();
  memoryName.value = "MEMORY.md";
  memoryText.value = "";
  memoryFiles.value = [];
  memoryStatus.value = "";
  memoryError.value = "";
});

watch([() => agent.value?.id, capabilityTab], ([id, tab]) => {
  if (tab !== "memory" || !id) return;
  void loadMemory(memoryName.value);
});

watch(() => agent.value?.id, (id) => {
  runs.value = [];
  if (!id) return;
  void listAgentRuns(id).then((items) => {
    if (agent.value?.id === id) runs.value = items;
  }).catch(() => {
    if (agent.value?.id === id) runs.value = [];
  });
}, { immediate: true });

watch([() => agent.value?.id, statsRange], ([id]) => {
  stats.value = null;
  statsError.value = "";
  if (!id) return;
  void getRunStatistics(Number(statsRange.value) || 30, "", id).then((value) => {
    if (agent.value?.id === id) stats.value = value;
  }).catch((cause) => {
    if (agent.value?.id === id) {
      statsError.value = cause instanceof Error ? cause.message : String(cause);
    }
  });
}, { immediate: true });

function isoDate(date: Date): string {
  const month = String(date.getMonth() + 1).padStart(2, "0");
  const day = String(date.getDate()).padStart(2, "0");
  return `${date.getFullYear()}-${month}-${day}`;
}

const statsDays = computed(() => {
  const map = new Map((stats.value?.daily ?? []).map((item) => [item.date.slice(0, 10), item]));
  const today = new Date();
  const span = Number(statsRange.value) || 30;
  const out: UsageDay[] = [];
  for (let offset = span - 1; offset >= 0; offset -= 1) {
    const date = new Date(today.getFullYear(), today.getMonth(), today.getDate() - offset);
    const key = isoDate(date);
    out.push(map.get(key) ?? emptyUsageDay(key));
  }
  return out;
});

const statsChartMax = computed(() => Math.max(1, ...statsDays.value.map((item) => totalTokens(item) || item.total)));

function statsBarHeight(item: UsageDay): string {
  const value = totalTokens(item) || item.total;
  if (value <= 0) return "0%";
  return `${Math.max(4, (value / statsChartMax.value) * 100)}%`;
}

async function saveDraft() {
  if (!agent.value || !draft.name.trim() || busy.value) return;
  if (!isChief.value && !draft.description.trim()) {
    error.value = t("agent.descRequired");
    return;
  }
  busy.value = true;
  error.value = "";
  try {
    await store.saveAgent({
      id: agent.value.id,
      ...draft,
      skillIds: [...draft.skillIds],
      mcpIds: [...draft.mcpIds],
    });
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  } finally {
    busy.value = false;
  }
}

function onRuntimePick() {
  draft.model = "auto";
  void saveDraft();
}

function onInstructionsChange(content: string, fromUser: boolean) {
  if (!fromUser || isChief.value) return;
  draft.instructions = content;
  window.clearTimeout(instructionSaveTimer);
  instructionSaveTimer = window.setTimeout(() => void saveDraft(), 400);
}

function onMemoryChange(content: string, fromUser: boolean) {
  if (!fromUser) return;
  memoryText.value = content;
}

type ChainEditor = {
  getEditor: () => {
    getScrollTop: () => number;
    getScrollHeight: () => number;
    getLayoutInfo: () => { height: number };
  } | null;
};

const productEditor = ref<ChainEditor | null>(null);
const notesEditor = ref<ChainEditor | null>(null);

function wheelDeltaY(event: WheelEvent) {
  if (event.deltaMode === WheelEvent.DOM_DELTA_LINE) return event.deltaY * 16;
  if (event.deltaMode === WheelEvent.DOM_DELTA_PAGE) return event.deltaY * window.innerHeight;
  return event.deltaY;
}

function elementCanScroll(el: HTMLElement, deltaY: number) {
  if (deltaY > 0) return el.scrollTop + el.clientHeight < el.scrollHeight - 1;
  return el.scrollTop > 1;
}

function editorCanScroll(editor: NonNullable<ReturnType<ChainEditor["getEditor"]>>, deltaY: number) {
  const top = editor.getScrollTop();
  const max = Math.max(0, editor.getScrollHeight() - editor.getLayoutInfo().height);
  if (deltaY > 0) return top < max - 1;
  return top > 1;
}

/** 编辑器滚到头之后，把滚轮交给页面，避免停在框里。 */
function chainEditorWheel(event: WheelEvent, editor: ChainEditor | null) {
  if (event.ctrlKey || event.metaKey) return;
  const deltaY = wheelDeltaY(event);
  if (!deltaY) return;
  const host = event.currentTarget;
  if (!(host instanceof HTMLElement)) return;
  const page = host.closest(".settings-body");
  if (!(page instanceof HTMLElement)) return;
  const preview = host.querySelector(".md-preview");
  const monaco = editor?.getEditor() ?? null;
  const inner = preview instanceof HTMLElement
    ? elementCanScroll(preview, deltaY)
    : monaco
      ? editorCanScroll(monaco, deltaY)
      : false;
  if (inner) return;
  const next = page.scrollTop + deltaY;
  if (next === page.scrollTop) return;
  page.scrollTop = next;
  event.preventDefault();
  event.stopPropagation();
}

function openSkill(id: string) {
  void router.push(`/skills/${encodeURIComponent(id)}`);
}

onMounted(() => {
  stopThemeWatch = watchDocumentTheme((theme) => {
    editorTheme.value = monacoThemeName(theme);
  });
});

onUnmounted(() => {
  stopThemeWatch?.();
  window.clearTimeout(instructionSaveTimer);
});

async function remove() {
  if (!agent.value || !(await confirmDialog(t("agent.deleteConfirm", { name: agent.value.name }), { danger: true }))) {
    return;
  }
  removeError.value = "";
  try {
    await store.deleteAgent(agent.value.id);
    await router.push("/agents");
  } catch (cause) {
    removeError.value = cause instanceof Error ? cause.message : String(cause);
  }
}

function runStatusLabel(status: string) {
  if (status === "running") return t("agent.run.running");
  if (status === "queued") return t("agent.run.queued");
  if (status === "completed") return t("agent.run.completed");
  if (status === "failed") return t("agent.run.failed");
  if (status === "stopped") return t("agent.run.stopped");
  return status;
}

function runTitle(run: AgentActivityRecord) {
  const line = run.assignment.split("\n").map((item) => item.trim()).find(Boolean);
  return line || run.sessionTitle || t("agent.run.untitled");
}

function openRun(run: AgentActivityRecord) {
  if (run.taskId) void router.push(`/tasks/${run.taskId}`);
  else if (run.projectId) void router.push(`/projects/${run.projectId}`);
}

function openAgentInboxItem(item: InboxItem) {
  const listed = (store.data?.inbox ?? []).some((entry) => entry.sessionId === item.sessionId);
  if (listed) {
    void router.push({ path: "/inbox", query: { session: item.sessionId } });
    return;
  }
  if (item.taskId) void router.push(`/tasks/${item.taskId}`);
  else if (item.projectId) void router.push(`/projects/${item.projectId}`);
}
</script>

<template>
  <div v-if="agent" class="agent-detail-page">
    <header class="agent-detail-header">
      <AgentAvatar :value="agent.avatar" :name="agent.name" :size="40" />
      <div class="grow">
        <div class="agent-title-line">
          <h1>{{ agent.name }}</h1>
          <span v-if="isChief" class="ds-badge" data-tone="purple">{{ t("miku.steward") }}</span>
          <span v-if="!store.runtimesReady" class="ds-badge"><i class="ds-dot" />{{ t("runtime.detecting") }}</span>
          <span v-else class="ds-badge" :data-tone="runtime?.status === 'online' ? 'success' : 'warning'"><i class="ds-dot" />{{ runtime?.status === "online" ? t("agent.runtimeOnline") : t("agent.runtimeOffline") }}</span>
        </div>
        <p>{{ agentDescription(agent) }}</p>
      </div>
      <UiButton v-if="!isChief" variant="ghost" size="icon" class="agent-delete" :tip="t('agent.delete')" @click="remove"><Trash2 :size="15" /></UiButton>
    </header>
    <p v-if="removeError" class="form-error agent-detail-error">{{ removeError }}</p>
    <SegmentedTabs v-model="section" class="agent-detail-tabs" :label="t('agent.tabsAria')" :items="sectionTabs" />

    <div class="settings-body agent-detail-main">
        <div v-if="section === 'overview'" v-motion="{ enter: 'page' }" class="agent-detail-body vs-scroll">
      <div class="agent-overview">
        <div class="agent-run-column">
          <section>
            <header>
              <h2>{{ t("agent.runningNow") }}</h2>
              <p v-if="!activeRuns.length">{{ t("agent.noActiveRuns") }}</p>
            </header>
            <div v-if="activeRuns.length" class="agent-run-list">
              <button v-for="run in activeRuns" :key="run.id" type="button" class="agent-run-row" @click="openRun(run)">
                <span class="agent-run-mark" :data-status="run.status" />
                <span>
                  <strong>{{ runTitle(run) }}</strong>
                  <small>{{ runStatusLabel(run.status) }} · {{ relativeTime(run.createdAt) }}</small>
                </span>
              </button>
            </div>
          </section>
          <section>
            <header>
              <h2>{{ t("agent.recentRuns") }}</h2>
              <p v-if="!agentInboxItems.length">{{ t("agent.noRecentRuns") }}</p>
            </header>
            <InboxList
              v-if="agentInboxItems.length"
              class="agent-recent-runs"
              :items="agentInboxItems"
              prompt-title
              @select="openAgentInboxItem"
            />
          </section>
        </div>

        <aside class="agent-side-card">
          <h2>{{ t("agent.sideTitle") }}</h2>
          <dl>
            <div>
              <dt>{{ t("agent.field.runtime") }}</dt>
              <dd>
                <span class="agent-status-dot" :data-online="runtime?.status === 'online'" />
                <ProviderLogo :provider="runtime?.provider ?? ''" :size="14" />
                <span class="agent-side-value">{{ runtime?.name ?? t("collection.unbound") }}</span>
              </dd>
            </div>
            <div><dt>{{ t("agent.field.model") }}</dt><dd><span class="agent-side-value">{{ agent.model || "auto" }}</span></dd></div>
            <div><dt>{{ t("agent.field.tasks") }}</dt><dd><span class="agent-side-value">{{ tasks.length }}</span></dd></div>
          </dl>
          <section>
            <header><h3>{{ t("agent.cap.skills") }}</h3><span>{{ selectedSkills.length }}</span></header>
            <div v-if="selectedSkills.length" class="agent-chip-row">
              <span v-for="skill in selectedSkills" :key="skill.id" :title="skill.name">{{ skill.name }}</span>
            </div>
            <p v-else>{{ t("agent.noSkills") }}</p>
          </section>
          <section>
            <header><h3>{{ t("agent.cap.mcp") }}</h3><span>{{ selectedMcps.length }}</span></header>
            <div v-if="selectedMcps.length" class="agent-chip-row">
              <span v-for="item in selectedMcps" :key="item.id" :title="item.name">{{ item.name }}</span>
            </div>
            <p v-else>{{ t("agent.noMcp") }}</p>
          </section>
        </aside>
      </div>
        </div>

        <div v-else-if="section === 'stats'" v-motion="{ enter: 'page' }" class="agent-detail-body vs-scroll">
      <div class="agent-stats">
        <div class="usage-toolbar">
          <label>
            {{ t("agent.stats.range") }}
            <UiSelect v-model="statsRange" :aria-label="t('agent.stats.range')" :options="STAT_RANGES.map((item) => ({ value: item.days, label: item.label }))" />
          </label>
        </div>
        <p v-if="statsError" class="form-error">{{ statsError }}</p>
        <div v-else-if="!stats" class="usage-loading">
          <div class="ds-stat-grid">
            <span v-for="index in 4" :key="index" class="ds-skeleton usage-skeleton-kpi" />
          </div>
        </div>
        <div v-else-if="stats.total === 0" class="ds-card ds-empty usage-empty">
          <span class="ds-empty-icon"><BarChart3 :size="18" /></span>
          <h3>{{ t("agent.stats.emptyTitle") }}</h3>
          <p>{{ t("agent.stats.emptyHint") }}</p>
        </div>
        <template v-else>
          <div class="usage-kpis">
            <article>
              <span>{{ t("agent.stats.cost", { n: statsRange }) }}</span>
              <strong>{{ formatUsd(stats.costUsd) }}</strong>
              <small>{{ t("agent.stats.costHint") }}</small>
            </article>
            <article>
              <span>{{ t("agent.stats.tokens", { n: statsRange }) }}</span>
              <strong>{{ formatTokens(totalTokens(stats)) }}</strong>
              <small>{{ t("agent.stats.tokensHint", { input: formatTokens(stats.inputTokens), output: formatTokens(stats.outputTokens) }) }}</small>
            </article>
            <article>
              <span>{{ t("agent.stats.duration", { n: statsRange }) }}</span>
              <strong>{{ formatDuration(stats.totalSeconds) }}</strong>
              <small>{{ t("agent.stats.successRate", { rate: stats.successRate.toFixed(1) }) }}</small>
            </article>
            <article>
              <span>{{ t("agent.stats.runs", { n: statsRange }) }}</span>
              <strong>{{ stats.total }}</strong>
              <small>{{ t("agent.stats.runsHint", { failed: stats.failed, stopped: stats.stopped }) }}</small>
            </article>
          </div>
          <section class="usage-card">
            <header>
              <h2>{{ t("agent.stats.dailyTokens") }}</h2>
            </header>
            <p v-if="statsDays.every((item) => totalTokens(item) === 0 && item.total === 0)" class="muted">{{ t("agent.stats.noRangeData") }}</p>
            <div v-else class="usage-chart" role="img" :aria-label="t('agent.stats.dailyTokens')">
              <template v-for="item in statsDays" :key="item.date">
                <UiTooltip :content="`${item.date} ${formatTokens(totalTokens(item))} · ${formatUsd(item.costUsd)}`">
                  <div class="usage-bar">
                    <span class="usage-bar-fill" :style="{ height: statsBarHeight(item) }" />
                  </div>
                </UiTooltip>
              </template>
            </div>
          </section>
        </template>
      </div>
        </div>

        <div v-else-if="section === 'capabilities'" v-motion="{ enter: 'page' }" class="settings-panel agent-detail-panel">
          <header class="settings-heading">
            <div>
              <h2>{{ sectionHeading }}</h2>
              <p v-if="capabilityTab === 'instructions' && isChief">{{ t("agent.cap.instructionsReadonly") }}</p>
              <p v-else-if="capabilityTab === 'instructions'">{{ t("agent.cap.instructionsHint") }}</p>
              <p v-else-if="capabilityTab === 'memory'">{{ t("agent.cap.memoryHint") }}</p>
              <p v-else>{{ t("agent.cap.resourceHint", { kind: capabilityTab === 'skills' ? t('agent.cap.skills') : t('agent.cap.mcp') }) }}</p>
            </div>
          </header>
          <nav class="ds-nav-list agent-detail-cap-nav" role="tablist" :aria-label="t('agent.tab.capabilities')">
            <button type="button" role="tab" :aria-selected="capabilityTab === 'instructions'" :class="{ active: capabilityTab === 'instructions' }" @click="capabilityTab = 'instructions'">{{ t("agent.cap.instructions") }}</button>
            <button type="button" role="tab" :aria-selected="capabilityTab === 'skills'" :class="{ active: capabilityTab === 'skills' }" @click="capabilityTab = 'skills'">{{ t("agent.cap.skills") }}</button>
            <button type="button" role="tab" :aria-selected="capabilityTab === 'mcp'" :class="{ active: capabilityTab === 'mcp' }" @click="capabilityTab = 'mcp'">{{ t("agent.cap.mcp") }}</button>
            <button type="button" role="tab" :aria-selected="capabilityTab === 'memory'" :class="{ active: capabilityTab === 'memory' }" @click="capabilityTab = 'memory'">{{ t("agent.cap.memory") }}</button>
          </nav>
          <section v-if="capabilityTab === 'instructions'" class="settings-card agent-detail-instructions">
            <div v-if="isChief" class="settings-row settings-row-stack">
              <div>
                <strong>{{ t("agent.productIdentity") }}</strong>
                <p>{{ t("agent.productIdentityHint") }}</p>
              </div>
              <div class="agent-md-editor" @wheel.capture="chainEditorWheel($event, productEditor)">
                <MarkdownSourceSwitch v-model="productMode" />
                <MarkdownPreview
                  v-if="productMode === 'preview'"
                  :content="agent.systemInstructions ?? ''"
                  path="instructions.md"
                />
                <EditorWithDiff
                  ref="productEditor"
                  v-show="productMode !== 'preview'"
                  file-path="product-instructions.md"
                  :workspace-id="agent.id"
                  :content="agent.systemInstructions ?? ''"
                  language="markdown"
                  read-only
                  :git="false"
                  :theme="editorTheme"
                  :sticky-scroll="stickyScroll"
                  :word-wrap="wordWrap"
                />
              </div>
            </div>
            <div class="settings-row settings-row-stack settings-row-start">
              <div>
                <strong>{{ isChief ? t("agent.workspaceNotes") : t("agent.systemInstructions") }}</strong>
                <p v-if="!isChief">{{ t("agent.cap.instructionsHint") }}</p>
              </div>
              <div class="agent-md-editor" @wheel.capture="chainEditorWheel($event, notesEditor)">
                <MarkdownSourceSwitch v-model="notesMode" />
                <MarkdownPreview
                  v-if="notesMode === 'preview'"
                  :content="draft.instructions"
                  path="instructions.md"
                />
                <EditorWithDiff
                  ref="notesEditor"
                  v-show="notesMode !== 'preview'"
                  file-path="instructions.md"
                  :workspace-id="agent.id"
                  :content="draft.instructions"
                  language="markdown"
                  :read-only="isChief"
                  :git="false"
                  :theme="editorTheme"
                  :sticky-scroll="stickyScroll"
                  :word-wrap="wordWrap"
                  @change="onInstructionsChange"
                />
              </div>
            </div>
            <details v-details-motion v-if="showPlatformBrief && systemContext" class="agent-system-brief settings-row-stack">
              <summary>{{ t("agent.platformBrief") }} <small>{{ t("agent.platformBriefHint") }}</small></summary>
              <UiTextarea :model-value="systemContext.runtimeBrief" rows="16" readonly />
            </details>
          </section>
          <section v-else-if="capabilityTab === 'memory'" class="settings-card agent-detail-memory">
            <WorkspaceFileTree
              :key="memoryTreeKey"
              class="agent-memory-files"
              :state-key="`agent-memory.${agent.id}`"
              :selected-path="memoryName"
              :list-directory="listMemoryDirectory"
              @open="openMemoryFile"
            />
            <div class="agent-memory-editor">
              <div class="agent-md-editor">
                <MarkdownSourceSwitch v-model="memoryMode" />
                <MarkdownPreview
                  v-if="memoryMode === 'preview'"
                  :content="memoryText"
                  :path="memoryName || 'MEMORY.md'"
                />
                <EditorWithDiff
                  v-show="memoryMode !== 'preview'"
                  :key="memoryName"
                  :file-path="memoryName || 'MEMORY.md'"
                  :workspace-id="agent.id"
                  :content="memoryText"
                  language="markdown"
                  :git="false"
                  :theme="editorTheme"
                  :sticky-scroll="stickyScroll"
                  :word-wrap="wordWrap"
                  @change="onMemoryChange"
                />
              </div>
              <div class="agent-memory-actions">
                <UiButton type="button" :disabled="memoryBusy" @click="saveMemory">{{ t("agent.memory.save") }}</UiButton>
                <span v-if="memoryStatus">{{ memoryStatus }}</span>
                <span v-if="memoryError">{{ memoryError }}</span>
              </div>
            </div>
          </section>
          <section v-else class="settings-card agent-detail-resources">
            <div class="resource-toolbar">
              <nav class="ds-segmented" :aria-label="t('common.filter')">
                <button type="button" :class="{ active: resourceFilter === 'all' }" @click="resourceFilter = 'all'">{{ t("agent.filter.all", { n: resourceCounts.all }) }}</button>
                <button type="button" :class="{ active: resourceFilter === 'on' }" @click="resourceFilter = 'on'">{{ t("agent.filter.on", { n: resourceCounts.on }) }}</button>
                <button type="button" :class="{ active: resourceFilter === 'off' }" @click="resourceFilter = 'off'">{{ t("agent.filter.off", { n: resourceCounts.off }) }}</button>
              </nav>
              <UiInput v-model="resourceQuery" type="search" :placeholder="t('agent.searchResource', { kind: capabilityTab === 'skills' ? t('agent.cap.skills') : t('agent.cap.mcp') })" />
            </div>
            <SkillActions v-if="capabilityTab === 'skills' && agent" :agent-id="agent.id" :skill-ids="draft.skillIds" :save="queueResourceSave" />
            <div v-if="capabilityTab === 'skills'" class="resource-batch">
              <label class="check-row">
                <input
                  ref="selectAllSkillsEl"
                  type="checkbox"
                  class="ui-checkbox"
                  :checked="allVisibleSkillsPicked"
                  :disabled="!visibleSkillRows.length"
                  :aria-label="t('agent.cap.selectAllSkills')"
                  @change="onSelectAllSkills"
                />
                <span>{{ t("select.selectAll") }}</span>
              </label>
              <div class="header-actions">
                <UiButton size="small" :disabled="!pickedSkillCount" @click="setPickedSkillsEnabled(true)">{{ t("agent.cap.enableSelected") }}</UiButton>
                <UiButton size="small" :disabled="!pickedSkillCount" @click="setPickedSkillsEnabled(false)">{{ t("agent.cap.disableSelected") }}</UiButton>
                <UiButton size="small" :disabled="!skills.length" @click="setAllSkillsEnabled(true)">{{ t("agent.cap.enableAll") }}</UiButton>
                <UiButton size="small" :disabled="!skills.length" @click="setAllSkillsEnabled(false)">{{ t("agent.cap.disableAll") }}</UiButton>
              </div>
            </div>
            <div class="resource-check-list" :class="{ 'is-pickable': capabilityTab === 'skills' }">
              <div
                v-for="resource in visibleResources"
                :key="resource.id"
                class="resource-row"
                :class="{ 'is-link': capabilityTab === 'skills' }"
                @click="capabilityTab === 'skills' ? openSkill(resource.id) : undefined"
              >
                <span v-if="capabilityTab === 'skills'" class="agent-directory-check" @click.stop>
                  <input
                    type="checkbox"
                    class="ui-checkbox"
                    :checked="pickedSkillIds.has(resource.id)"
                    :aria-label="t('agent.cap.selectSkill', { name: resource.name })"
                    @change="setSkillPicked(resource.id, ($event.target as HTMLInputElement).checked)"
                  />
                </span>
                <span class="resource-main">
                  <strong>{{ resource.name }}</strong>
                  <small>{{ capabilityTab === "mcp" ? (resource.summary || resource.description) : (resource.description || resource.sourcePath) }}</small>
                </span>
                <span v-if="capabilityTab === 'mcp'" class="ds-badge" :data-tone="resource.configStatus === 'needs_auth' ? 'warning' : undefined">{{ mcpAuthLabel(resource) }}</span>
                <span class="skill-source">
                  <CliSourceIcon :owner="resource.owner || 'multara'" :size="16" />
                  <span class="ds-badge">{{ resource.sourceLabel || resource.owner }}</span>
                </span>
                <input
                  class="ds-switch"
                  type="checkbox"
                  :checked="enabledIds.includes(resource.id)"
                  :aria-label="resource.name"
                  @click.stop
                  @change="toggleResource(resource.id, ($event.target as HTMLInputElement).checked)"
                />
              </div>
              <template v-if="visibleBuiltinSkills.length">
                <p class="resource-group-label">{{ t("agent.builtinGroup") }}</p>
                <div v-for="item in visibleBuiltinSkills" :key="`builtin:${item.name}`" class="resource-row is-locked">
                  <span class="agent-directory-check" />
                  <span class="resource-main">
                    <strong>{{ item.title || item.name }}</strong>
                    <small>{{ item.description }}</small>
                  </span>
                  <span class="skill-source">
                    <CliSourceIcon owner="multara" :size="16" />
                    <span class="ds-badge" data-tone="purple">{{ t("agent.builtinBadge") }}</span>
                  </span>
                  <input class="ds-switch" type="checkbox" checked disabled :aria-label="item.name" />
                </div>
              </template>
              <p v-if="!tabResources.length && !builtinSkills.length" class="empty-copy">
                {{ t("agent.noAuthItems", { kind: capabilityTab === 'skills' ? t('agent.cap.skills') : t('agent.cap.mcp') }) }}
              </p>
              <p v-else-if="!visibleResources.length && !visibleBuiltinSkills.length" class="empty-copy">{{ t("agent.noMatchItems") }}</p>
            </div>
          </section>
          <p v-if="error" class="form-error">{{ error }}</p>
        </div>

        <div v-else-if="section === 'settings'" v-motion="{ enter: 'page' }" class="settings-panel agent-detail-panel">
          <header class="settings-heading">
            <div>
              <h2>{{ t("agent.settings.general") }}</h2>
              <p>{{ t("agent.settings.hint") }}</p>
            </div>
          </header>
          <section class="settings-card">
            <div class="settings-row settings-row-start">
              <div>
                <strong>{{ t("agent.profile") }}</strong>
                <p>{{ t("agent.profileHint") }}</p>
              </div>
              <AvatarPicker
                v-model="draft.avatar"
                :name="draft.name"
                :locked="isChief"
                @error="error = $event"
                @update:model-value="saveDraft()"
              />
            </div>
            <div class="settings-row">
              <div><strong>{{ t("agent.field.name") }}</strong></div>
              <UiInput v-model="draft.name" required @blur="saveDraft()" />
            </div>
            <div v-if="isChief" class="settings-row settings-row-start agent-desc-row">
              <div><strong>{{ t("agent.field.description") }}</strong></div>
              <UiTextarea :model-value="t('miku.description')" rows="4" readonly />
            </div>
            <div v-else class="settings-row settings-row-start agent-desc-row">
              <div><strong>{{ t("agent.field.description") }}</strong></div>
              <UiTextarea v-model="draft.description" rows="4" required :placeholder="t('agent.descPlaceholder')" @blur="saveDraft()" />
            </div>
          </section>
          <section class="settings-card">
            <header class="agent-settings-section-title">
              <strong>{{ t("agent.execConfig") }}</strong>
              <p>{{ t("agent.execConfigHint") }}</p>
            </header>
            <div class="settings-row">
              <div><strong>{{ t("agent.field.runtime") }}</strong></div>
              <RuntimeSelect
                v-model="draft.runtimeId"
                required
                :placeholder="t('agent.pickRuntime')"
                @update:model-value="onRuntimePick"
              />
            </div>
            <div class="settings-row">
              <div><strong>{{ t("agent.field.model") }}</strong></div>
              <RuntimeModelSelect v-model="draft.model" :runtime-id="draft.runtimeId" @update:model-value="saveDraft()" />
            </div>
          </section>
          <p v-if="error" class="form-error">{{ error }}</p>
        </div>
      </div>
  </div>

  <section v-else class="page panel placeholder">
    <span class="ds-empty-icon"><Wrench :size="18" /></span>
    <h2>未找到智能体</h2>
    <p>该智能体可能已被删除。</p>
    <UiButton @click="router.push('/agents')">返回智能体列表</UiButton>
  </section>
</template>
