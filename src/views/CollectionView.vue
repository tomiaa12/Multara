<script setup lang="ts">
import SkillActions from "../components/SkillActions.vue";
import type { ActionChanges } from "../services/backend";
import { computed, onMounted, reactive, ref, watch } from "vue";
import { Boxes, LayoutGrid, Pencil, Plus, RefreshCw, Rows3, Search, Trash2, Users, X } from "@lucide/vue";
import { useRoute } from "vue-router";
import type { Agent, Runtime, Squad } from "../domain/types";
import { isMiku } from "../domain/types";
import AgentAvatar from "../components/AgentAvatar.vue";
import AvatarPicker from "../components/AvatarPicker.vue";
import ProviderLogo from "../components/ProviderLogo.vue";
import RuntimeModelSelect from "../components/RuntimeModelSelect.vue";
import RuntimeSelect from "../components/RuntimeSelect.vue";
import AvatarStack from "../components/ui/AvatarStack.vue";
import SegmentedTabs from "../components/ui/SegmentedTabs.vue";
import { confirmDialog } from "../components/ui/confirm-dialog";
import { t } from "../i18n";
import { gatewayHost } from "./runtime-catalog";
import {
  filterRuntimes,
  isCustomRuntime,
  visibleRuntimes as baseVisibleRuntimes,
  type RuntimeKindFilter,
} from "./runtime-list";
import { useAppStore } from "../stores/app";
import { readStorage, writeStorage } from "../utils/safe-storage";
import RemoteImportButton from "./portable/RemoteImportButton.vue";
import CreateRuntimeDialog from "./CreateRuntimeDialog.vue";
import RuntimeAccountsDialog from "./RuntimeAccountsDialog.vue";
import RuntimeLoginTerminal from "./RuntimeLoginTerminal.vue";
import RuntimeUsageBars from "./RuntimeUsageBars.vue";
import { hasAccounts, useRuntimeAccountSummaries } from "./runtime-account-summaries";
import RuntimeAccountMasked from "./RuntimeAccountMasked.vue";
import { supportsRuntimeUsage, useRuntimeUsages } from "./runtime-usages";
import type { RuntimeAccountStatus } from "../services/backend";

const RUNTIME_VIEW_KEY = "multara.runtimes.view";
const RUNTIME_FILTER_KEY = "multara.runtimes.filter";
const SQUAD_AVATAR_VISIBLE = 3;
const AGENT_LIST_SELECT_MENU_MIN_WIDTH = 140;

function agentListDescription(agent: Agent) {
  if (isMiku(agent)) return t("miku.description");
  return agent.description || t("common.noDescription");
}

const props = defineProps<{
  picker?: boolean;
  catalogAgents?: Agent[];
  catalogSquads?: Squad[];
}>();
const selected = defineModel<string[]>("selected", { default: () => [] });

const route = useRoute();
const store = useAppStore();
const kind = computed(() => String(route.meta.kind ?? ""));
const runtimeView = ref<"list" | "card">(
  readStorage(RUNTIME_VIEW_KEY) === "card" ? "card" : "list",
);
const savedRuntimeFilter = readStorage(RUNTIME_FILTER_KEY);
const runtimeKindFilter = ref<RuntimeKindFilter>(
  savedRuntimeFilter === "builtin" || savedRuntimeFilter === "custom"
    ? savedRuntimeFilter
    : "all",
);

function setRuntimeView(mode: "list" | "card") {
  runtimeView.value = mode;
  writeStorage(RUNTIME_VIEW_KEY, mode);
}

function setRuntimeFilter(filter: string) {
  runtimeKindFilter.value = filter === "builtin" || filter === "custom" ? filter : "all";
  writeStorage(RUNTIME_FILTER_KEY, runtimeKindFilter.value);
}

const agentPool = computed(() => (props.picker ? props.catalogAgents ?? [] : store.data?.agents ?? []));
const squadPool = computed(() => (props.picker ? props.catalogSquads ?? [] : store.data?.squads ?? []));

function syncAgentsAndSquads() {
  if (props.picker) return;
  if (kind.value !== "agents" && kind.value !== "squads") return;
  void store.refreshAgentsAndSquads();
}

onMounted(syncAgentsAndSquads);
watch(kind, syncAgentsAndSquads);
const title = computed(() => {
  if (kind.value === "runtimes") return t("runtime.title");
  if (kind.value === "squads") return t("nav.squads");
  return t("nav.agents");
});
const subtitle = computed(() => {
  if (kind.value === "runtimes") return t("runtime.subtitle");
  if (kind.value === "squads") return t("collection.squadsHint");
  return t("collection.agentsHint");
});
const busy = ref(false);
const error = ref("");
const editor = ref<"" | "agent" | "squad">("");
const runtimeModal = ref<null | Runtime | "new">(null);
const accountRuntime = ref<Runtime | null>(null);
const loginRuntime = ref<Runtime | null>(null);
const runtimeList = computed(() => (kind.value === "runtimes" ? store.data?.runtimes ?? [] : []));
const { summaries: accountSummaries, setStatus: setAccountStatus } = useRuntimeAccountSummaries(runtimeList);
const { usages: runtimeUsages, loading: usageLoading, refresh: refreshUsages } = useRuntimeUsages(runtimeList);

function onLoginDone(status: RuntimeAccountStatus) {
  setAccountStatus(status);
  loginRuntime.value = null;
}
const allVisibleRuntimes = computed(() => baseVisibleRuntimes(store.data?.runtimes ?? []));
const visibleRuntimes = computed(() =>
  filterRuntimes(store.data?.runtimes ?? [], runtimeKindFilter.value),
);
const runtimeFilterItems = computed(() => [
  { id: "all", label: t("runtime.filter.all"), count: allVisibleRuntimes.value.length },
  {
    id: "builtin",
    label: t("runtime.filter.builtin"),
    count: allVisibleRuntimes.value.filter((runtime) => !isCustomRuntime(runtime)).length,
  },
  {
    id: "custom",
    label: t("runtime.filter.custom"),
    count: allVisibleRuntimes.value.filter(isCustomRuntime).length,
  },
]);
const agentQuery = ref("");
const selectedAgentIds = ref(new Set<string>());
const selectAllVisibleEl = ref<HTMLInputElement | null>(null);
const batchRuntimeOpen = ref(false);
const batchRuntimeId = ref("");
const selectedAgentCount = computed(() => selectedAgentIds.value.size);
const visibleAgents = computed(() => {
  const query = agentQuery.value.trim().toLowerCase();
  return agentPool.value
    .filter((agent) => {
      if (!query) return true;
      return agent.name.toLowerCase().includes(query) || agent.description.toLowerCase().includes(query);
    })
    .slice()
    .sort((left, right) => Number(isMiku(right)) - Number(isMiku(left)));
});

const allVisibleAgentsSelected = computed(() => {
  const agents = visibleAgents.value;
  if (!agents.length) return false;
  return agents.every((agent) => selectedAgentIds.value.has(agent.id));
});

const someVisibleAgentsSelected = computed(() => {
  const agents = visibleAgents.value;
  if (!agents.length) return false;
  const selected = agents.filter((agent) => selectedAgentIds.value.has(agent.id)).length;
  return selected > 0 && selected < agents.length;
});

watch(someVisibleAgentsSelected, (indeterminate) => {
  const input = selectAllVisibleEl.value;
  if (input) input.indeterminate = indeterminate;
});

function agentRowSelected(agentId: string) {
  return selectedAgentIds.value.has(agentId);
}

function setAgentRowSelected(agentId: string, checked: boolean) {
  const next = new Set(selectedAgentIds.value);
  if (checked) next.add(agentId);
  else next.delete(agentId);
  selectedAgentIds.value = next;
  if (props.picker) selected.value = [...next];
}

const allVisibleSquadsSelected = computed(() => {
  const squads = visibleSquads.value;
  return squads.length > 0 && squads.every((squad) => selectedAgentIds.value.has(squad.id));
});

function onSelectAllVisibleSquads(event: Event) {
  const checked = (event.target as HTMLInputElement).checked;
  const next = new Set(selectedAgentIds.value);
  for (const squad of visibleSquads.value) {
    if (checked) next.add(squad.id);
    else next.delete(squad.id);
  }
  selectedAgentIds.value = next;
  if (props.picker) selected.value = [...next];
}

function onSelectAllVisibleAgents(event: Event) {
  const checked = (event.target as HTMLInputElement).checked;
  const next = new Set(selectedAgentIds.value);
  for (const agent of visibleAgents.value) {
    if (checked) next.add(agent.id);
    else next.delete(agent.id);
  }
  selectedAgentIds.value = next;
  if (props.picker) selected.value = [...next];
}

async function applyBatchAgentRuntime(runtimeId: string | null) {
  const nextRuntimeId = runtimeId ?? "";
  if (!nextRuntimeId || !selectedAgentIds.value.size) return;
  const ids = [...selectedAgentIds.value];
  for (const agentId of ids) {
    const agent = store.data?.agents.find((item) => item.id === agentId);
    if (!agent) continue;
    await setAgentRuntime(agent, nextRuntimeId);
  }
}

function openBatchRuntime() {
  if (!selectedAgentIds.value.size) return;
  batchRuntimeId.value = "";
  batchRuntimeOpen.value = true;
}

async function confirmBatchRuntime() {
  if (!batchRuntimeId.value) return;
  await applyBatchAgentRuntime(batchRuntimeId.value);
  batchRuntimeOpen.value = false;
}

const runningAgentCount = computed(
  () => (store.data?.agents ?? []).filter((agent) => agentStatusKey(agent) === "running").length,
);

const runtimesById = computed(() => new Map((store.data?.runtimes ?? []).map((runtime) => [runtime.id, runtime])));
const taskCountByAgent = computed(() => {
  const counts = new Map<string, number>();
  for (const task of store.data?.tasks ?? []) counts.set(task.agentId, (counts.get(task.agentId) ?? 0) + 1);
  return counts;
});
const busyAgentIds = computed(() => new Set(
  Object.values(store.runStates)
    .filter((event) =>
      (event.status === "running" || event.status === "queued")
      && !event.runId.startsWith("pending:"),
    )
    .map((event) => event.agentId),
));

function agentRuntime(agent: Agent) {
  return runtimesById.value.get(agent.runtimeId) ?? null;
}

function usersOfRuntime(runtime: Runtime) {
  return store.data?.agents.filter((agent) => agent.runtimeId === runtime.id) ?? [];
}

function agentTaskCount(agentId: string) {
  return taskCountByAgent.value.get(agentId) ?? 0;
}

function agentStatusKey(agent: Agent): "running" | "online" | "offline" | "detecting" {
  if (busyAgentIds.value.has(agent.id)) return "running";
  if (!store.runtimesReady) return "detecting";
  return agentRuntime(agent)?.status === "online" ? "online" : "offline";
}

function agentStatus(agent: Agent) {
  const key = agentStatusKey(agent);
  if (key === "running") return t("collection.status.running");
  if (key === "detecting") return t("runtime.detecting");
  if (key === "online") return t("collection.status.online");
  return t("collection.status.offline");
}

const agentForm = reactive<Omit<Agent, "id"> & { id?: string }>({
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
const squadQuery = ref("");
const visibleSquads = computed(() => {
  const query = squadQuery.value.trim().toLowerCase();
  return squadPool.value.filter((squad) => {
    if (!query) return true;
    const leader = agentPool.value.find((agent) => agent.id === squad.leaderAgentId)?.name ?? "";
    return squad.name.toLowerCase().includes(query)
      || squad.description.toLowerCase().includes(query)
      || leader.toLowerCase().includes(query);
  });
});
const squadForm = reactive<Omit<Squad, "id"> & { id?: string }>({
  name: "",
  description: "",
  instructions: "",
  leaderAgentId: "",
  memberAgentIds: [],
});
const availableAgentResources = computed(() => store.data?.resources ?? []);

function squadMemberItems(squad: Squad) {
  const agents = agentPool.value;
  return squad.memberAgentIds.map((id) => {
    const agent = agents.find((item) => item.id === id);
    return {
      key: id,
      name: agent?.name ?? id,
      image: agent?.avatar,
    };
  });
}

const actionChanges = ref<ActionChanges>({});
function editAgent(agent?: Agent) {
  actionChanges.value = {};
  Object.assign(agentForm, agent ?? {
    id: undefined,
    name: "",
    avatar: "🤖",
    description: "",
    instructions: "",
    runtimeId: store.data?.runtimes.find((runtime) => runtime.status === "online")?.id ?? "",
    model: "auto",
    maxConcurrentTasks: 1,
    skillIds: [],
    mcpIds: [],
  });
  agentForm.skillIds = [...(agent?.skillIds ?? [])];
  agentForm.mcpIds = [...(agent?.mcpIds ?? [])];
  error.value = "";
  editor.value = "agent";
}

function editSquad(squad?: Squad) {
  const firstAgent = store.data?.agents[0]?.id ?? "";
  Object.assign(squadForm, squad ?? {
    id: undefined,
    name: "",
    description: "",
    instructions: "",
    leaderAgentId: firstAgent,
    memberAgentIds: firstAgent ? [firstAgent] : [],
  });
  squadForm.memberAgentIds = [...(squad?.memberAgentIds ?? (firstAgent ? [firstAgent] : []))];
  error.value = "";
  editor.value = "squad";
}

function editRuntime(runtime?: Runtime) {
  runtimeModal.value = runtime ?? "new";
}

async function saveEditor() {
  busy.value = true;
  error.value = "";
  try {
    if (editor.value === "agent") await store.saveAgent({ ...agentForm }, actionChanges.value);
    if (editor.value === "squad") {
      const members = squadForm.memberAgentIds.includes(squadForm.leaderAgentId)
        ? squadForm.memberAgentIds
        : [...squadForm.memberAgentIds, squadForm.leaderAgentId];
      await store.saveSquad({ ...squadForm, memberAgentIds: members });
    }
    editor.value = "";
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  } finally {
    busy.value = false;
  }
}

async function removeRuntime(runtime: Runtime) {
  if (!(await confirmDialog(t("runtime.deleteConfirm", { name: runtime.name }), { danger: true }))) return;
  try {
    await store.deleteCustomRuntime(runtime.id);
  } catch (cause) {
    window.alert(cause instanceof Error ? cause.message : String(cause));
  }
}

async function removeAgent(agent: Agent) {
  if (isMiku(agent)) return;
  if (!(await confirmDialog(t("collection.deleteAgentConfirm", { name: agent.name }), { danger: true }))) return;
  try {
    await store.deleteAgent(agent.id);
  } catch (cause) {
    window.alert(cause instanceof Error ? cause.message : String(cause));
  }
}

async function removeSquad(squad: Squad) {
  if (!(await confirmDialog(t("collection.deleteSquadConfirm", { name: squad.name }), { danger: true }))) return;
  await store.deleteSquad(squad.id);
}

async function updateRuntime(runtimeId: string, value: unknown) {
  await store.configureRuntime(runtimeId, Number(value));
}

async function explainRuntime(message: string, detail?: string) {
  await confirmDialog(message, {
    type: "warning",
    cancel: false,
    primary: t("common.gotIt"),
    detail,
  });
}

async function setAgentRuntime(agent: Agent, runtimeId: string) {
  if (!runtimeId || runtimeId === agent.runtimeId) return;
  const runtime = store.data?.runtimes.find((item) => item.id === runtimeId);
  if (!runtime) {
    await explainRuntime(t("collection.runtimeMissing"));
    return;
  }
  if (runtime.status !== "online") {
    const command = runtime.command || runtime.name;
    await explainRuntime(
      runtime.status === "not_found" || !runtime.path
        ? t("collection.runtimeNotFound", { name: runtime.name, command })
        : t("collection.runtimeUnavailable", { name: runtime.name }),
    );
    return;
  }
  try {
    await store.saveAgent({ ...agent, runtimeId, model: "auto" });
  } catch (cause) {
    const detail = cause instanceof Error ? cause.message : String(cause);
    await explainRuntime(t("collection.runtimeSwitchFailed"), detail);
  }
}

async function setAgentModel(agent: Agent, model: string) {
  const next = model || "auto";
  if (next === (agent.model || "auto")) return;
  try {
    await store.saveAgent({ ...agent, model: next });
  } catch (cause) {
    window.alert(cause instanceof Error ? cause.message : String(cause));
  }
}

function runtimePath(runtime: Runtime) {
  if (runtime.kind === "gateway" && runtime.apiUrl) return gatewayHost(runtime.apiUrl);
  return runtime.path ?? runtime.command ?? "";
}

function runtimeSubtitle(runtime: Runtime) {
  if (runtime.id.startsWith("custom:")) {
    return runtime.provider === "custom"
      ? t("runtime.legacy")
      : t("runtime.basedOn", { name: t(`runtime.family.${runtime.provider}`) });
  }
  return runtime.version || t("runtime.unknownVersion");
}
</script>

<template>
  <div class="page">
    <header class="page-header">
      <div>
        <h1>{{ title }}</h1>
        <p>{{ subtitle }}</p>
      </div>
      <div v-if="kind === 'runtimes'" class="header-actions">
        <div v-if="visibleRuntimes.length" class="ds-segmented" role="tablist" :aria-label="t('runtime.view')">
          <button type="button" :class="{ active: runtimeView === 'list' }" :aria-selected="runtimeView === 'list'" @click="setRuntimeView('list')">
            <Rows3 :size="14" /> {{ t("runtime.view.list") }}
          </button>
          <button type="button" :class="{ active: runtimeView === 'card' }" :aria-selected="runtimeView === 'card'" @click="setRuntimeView('card')">
            <LayoutGrid :size="14" /> {{ t("runtime.view.card") }}
          </button>
        </div>
        <UiButton @click="store.refreshRuntimes"><RefreshCw :size="15" /> {{ t("runtime.redetect") }}</UiButton>
        <UiButton :disabled="usageLoading" @click="refreshUsages">
          <RefreshCw :size="15" :class="{ spin: usageLoading }" /> {{ t("runtimeUsage.refresh") }}
        </UiButton>
        <UiButton variant="primary" @click="editRuntime()"><Plus :size="15" /> {{ t("runtime.add") }}</UiButton>
      </div>
      <div v-else-if="kind === 'agents'" class="header-actions">
        <RemoteImportButton v-if="!picker" kind="agents" />
        <UiButton v-if="!picker" variant="primary" @click="editAgent()"><Plus :size="15" /> {{ t("collection.newAgent") }}</UiButton>
      </div>
      <div v-else-if="kind === 'squads'" class="header-actions">
        <RemoteImportButton v-if="!picker" kind="squads" />
        <UiButton v-if="!picker" variant="primary" @click="editSquad()"><Plus :size="15" /> {{ t("collection.newSquad") }}</UiButton>
      </div>
    </header>

    <div v-if="kind === 'agents' || kind === 'squads'" class="page-toolbar">
      <label class="ds-search collection-search">
        <Search :size="14" />
        <UiInput
          v-if="kind === 'agents'"
          v-model="agentQuery"
          type="search"
          :placeholder="t('collection.searchAgent')"
        />
        <UiInput v-else v-model="squadQuery" type="search" :placeholder="t('collection.searchSquad')" />
      </label>
      <UiButton
        v-if="kind === 'agents' && !picker"
        class="agent-batch-settings-fallback"
        size="small"
        :disabled="!selectedAgentCount"
        @click="openBatchRuntime"
      >{{ t("collection.batchSettings") }}</UiButton>
      <span class="collection-summary">
        <template v-if="kind === 'agents'">
          {{ t("collection.agentCount", { n: agentPool.length }) }}
          <template v-if="runningAgentCount">{{ t("collection.runningCount", { n: runningAgentCount }) }}</template>
        </template>
        <template v-else>{{ t("collection.squadCount", { n: squadPool.length }) }}</template>
      </span>
    </div>

    <div v-if="kind === 'runtimes' && allVisibleRuntimes.length" class="page-toolbar">
      <SegmentedTabs
        :model-value="runtimeKindFilter"
        :items="runtimeFilterItems"
        :label="t('runtime.filter.label')"
        @update:model-value="setRuntimeFilter"
      />
    </div>

    <section v-if="kind === 'runtimes'" class="page-section">
      <div v-if="!store.runtimesReady" class="ds-card ds-empty">
        <span class="ds-empty-icon"><Boxes :size="18" /></span>
        <h3>{{ t("runtime.detecting") }}</h3>
      </div>
      <div v-else-if="!allVisibleRuntimes.length" class="ds-card ds-empty">
        <span class="ds-empty-icon"><Boxes :size="18" /></span>
        <h3>{{ t("runtime.empty") }}</h3>
        <p>{{ t("runtime.emptyHint") }}</p>
        <UiButton @click="store.refreshRuntimes"><RefreshCw :size="15" /> {{ t("runtime.redetect") }}</UiButton>
      </div>
      <div v-else-if="!visibleRuntimes.length" class="ds-card ds-empty">
        <span class="ds-empty-icon"><Boxes :size="18" /></span>
        <h3>{{ t("runtime.emptyFilter") }}</h3>
        <p>{{ t("runtime.emptyFilterHint") }}</p>
      </div>
      <div v-else-if="runtimeView === 'list'" class="agent-directory runtime-directory">
        <div class="agent-directory-head">
          <span>{{ t("runtime.col.runtime") }}</span>
          <span>{{ t("runtime.col.status") }}</span>
          <span>{{ t("runtime.col.users") }}</span>
          <span>{{ t("runtime.col.path") }}</span>
          <span>{{ t("runtime.col.concurrent") }}</span>
          <span>{{ t("common.actions") }}</span>
        </div>
        <div v-for="runtime in visibleRuntimes" :key="runtime.id" class="agent-directory-row">
          <span class="agent-directory-identity">
            <span class="runtime-logo"><ProviderLogo :provider="runtime.provider" :size="20" /></span>
            <span>
              <strong>{{ runtime.name }}</strong>
              <small>
                {{ runtimeSubtitle(runtime) }}
                <template v-if="accountSummaries[runtime.id]?.live.label">
                  · <RuntimeAccountMasked :value="accountSummaries[runtime.id]!.live.label!" />
                </template>
                <span v-if="runtime.kind === 'gateway'" class="tag">{{ t("runtime.gatewayBadge") }}</span>
              </small>
              <RuntimeUsageBars
                v-if="supportsRuntimeUsage(runtime)"
                compact
                :usage="runtimeUsages[runtime.id]"
                :loading="usageLoading"
              />
            </span>
          </span>
          <span class="agent-directory-status" :data-status="runtime.status === 'online' ? 'online' : 'offline'">
            {{ runtime.status === "online" ? t("runtime.online") : t("runtime.offline") }}
          </span>
          <span class="skill-used-by" @click.stop>
            <AvatarStack
              v-if="usersOfRuntime(runtime).length"
              :items="usersOfRuntime(runtime).map((agent) => ({ key: agent.id, name: agent.name, image: agent.avatar }))"
              :max="3"
              :size="22"
              :dialog-title="t('runtime.col.users')"
            />
          </span>
          <UiTooltip :content="runtime.path ?? runtime.command ?? ''">
            <code class="runtime-directory-path">
              {{ runtimePath(runtime) || t("runtime.notFound", { command: runtime.command }) }}
            </code>
          </UiTooltip>
          <span class="agent-directory-field" @click.stop>
            <UiSelect
              :model-value="runtime.maxConcurrent"
              size="sm"
              :options="Array.from({ length: 6 }, (_, index) => ({ value: index + 1, label: String(index + 1) }))"
              :aria-label="t('collection.maxConcurrent')"
              @change="updateRuntime(runtime.id, $event)"
            />
          </span>
          <span class="runtime-directory-actions">
            <template v-if="runtime.id.startsWith('custom:')">
              <UiButton class="icon-button" size="icon" :tip="t('common.edit')" @click="editRuntime(runtime)"><Pencil :size="14" /></UiButton>
              <UiButton class="icon-button" size="icon" variant="danger" :tip="t('common.delete')" @click="removeRuntime(runtime)"><Trash2 :size="14" /></UiButton>
            </template>
            <UiButton
              v-else-if="hasAccounts(runtime)"
              variant="ghost"
              size="small"
              @click="accountRuntime = runtime"
            >
              {{ t("runtimeAccount.manage") }}
            </UiButton>
          </span>
        </div>
      </div>
      <div v-else class="runtime-grid">
        <article v-for="runtime in visibleRuntimes" :key="runtime.id" class="ds-card runtime-card">
          <div class="runtime-card-head">
            <span class="runtime-logo"><ProviderLogo :provider="runtime.provider" :size="20" /></span>
            <div class="runtime-card-title">
              <strong>{{ runtime.name }}</strong>
              <small>
                {{ runtimeSubtitle(runtime) }}
                <template v-if="accountSummaries[runtime.id]?.live.label">
                  · <RuntimeAccountMasked :value="accountSummaries[runtime.id]!.live.label!" />
                </template>
                <span v-if="runtime.kind === 'gateway'" class="tag">{{ t("runtime.gatewayBadge") }}</span>
              </small>
              <small v-if="runtime.description">{{ runtime.description }}</small>
            </div>
            <span class="ds-badge" :data-tone="runtime.status === 'online' ? 'success' : undefined">
              {{ runtime.status === "online" ? t("runtime.online") : t("runtime.offline") }}
            </span>
          </div>
          <code v-if="runtime.kind === 'gateway' && runtime.apiUrl" class="runtime-path">{{ gatewayHost(runtime.apiUrl) }}</code>
          <UiTooltip :content="runtime.path ?? runtime.command ?? ''">
            <code class="runtime-path">{{ runtime.path ?? t("runtime.notFound", { command: runtime.command }) }}</code>
          </UiTooltip>
          <RuntimeUsageBars
            v-if="supportsRuntimeUsage(runtime)"
            compact
            :usage="runtimeUsages[runtime.id]"
            :loading="usageLoading"
          />
          <footer class="runtime-card-foot">
            <label class="runtime-concurrency">
              {{ t("collection.maxConcurrent") }}
              <UiSelect
                :model-value="runtime.maxConcurrent"
                size="sm"
                :options="Array.from({ length: 6 }, (_, index) => ({ value: index + 1, label: String(index + 1) }))"
                :aria-label="t('collection.maxConcurrent')"
                @change="updateRuntime(runtime.id, $event)"
              />
            </label>
            <div v-if="runtime.id.startsWith('custom:')" class="runtime-actions">
              <UiButton class="icon-button" size="icon" :tip="t('common.edit')" @click="editRuntime(runtime)"><Pencil :size="14" /></UiButton>
              <UiButton class="icon-button" size="icon" variant="danger" :tip="t('common.delete')" @click="removeRuntime(runtime)"><Trash2 :size="14" /></UiButton>
            </div>
            <div v-else-if="hasAccounts(runtime)" class="runtime-actions">
              <UiButton variant="ghost" size="small" @click="accountRuntime = runtime">
                {{ t("runtimeAccount.manage") }}
              </UiButton>
            </div>
          </footer>
        </article>
      </div>
    </section>

    <div v-else-if="kind === 'agents'" class="agent-directory agent-list">
      <div class="agent-directory-head">
        <span class="agent-directory-check">
          <input
            ref="selectAllVisibleEl"
            type="checkbox"
            class="ui-checkbox"
            :checked="allVisibleAgentsSelected"
            :aria-label="t('collection.selectAllAgents')"
            @change="onSelectAllVisibleAgents"
          />
        </span>
        <span>{{ t("collection.col.agent") }}</span>
        <span class="agent-directory-runtime-head">
          <span>{{ t("collection.col.runtime") }}</span>
          <UiButton
            v-if="!picker"
            size="small"
            :disabled="!selectedAgentCount"
            @click="openBatchRuntime"
          >{{ t("collection.batchSettings") }}</UiButton>
        </span>
        <span>{{ t("collection.col.model") }}</span>
        <span>{{ t("collection.col.status") }}</span>
        <span>{{ t("collection.col.tasks") }}</span>
        <span />
      </div>
      <p v-if="!agentPool.length" class="empty-copy">{{ t("collection.emptyAgents") }}</p>
      <p v-else-if="!visibleAgents.length" class="empty-copy">{{ t("collection.noMatchAgent", { query: agentQuery }) }}</p>
      <div v-for="agent in visibleAgents" :key="agent.id" class="agent-directory-row">
        <span class="agent-directory-check" @click.stop @mousedown.stop>
          <input
            type="checkbox"
            class="ui-checkbox"
            :checked="agentRowSelected(agent.id)"
            :aria-label="t('collection.selectAgentForBatch', { name: agent.name })"
            @change="setAgentRowSelected(agent.id, ($event.target as HTMLInputElement).checked)"
          />
        </span>
        <component :is="picker ? 'span' : 'RouterLink'" v-bind="picker ? {} : { to: `/agents/${agent.id}` }" class="agent-directory-hit">
          <span class="agent-directory-identity">
            <AgentAvatar :value="agent.avatar" :name="agent.name" :size="32" />
            <span>
              <strong>
                <span class="agent-directory-name">{{ agent.name }}</span>
                <span v-if="isMiku(agent)" class="tag">{{ t("collection.steward") }}</span>
              </strong>
              <small>{{ agentListDescription(agent) }}</small>
            </span>
          </span>
        </component>
        <span v-if="picker" class="agent-directory-field">{{ agent.runtimeId || t("collection.unspecified") }}</span>
        <span v-else class="agent-directory-field" @click.stop @mousedown.stop>
          <RuntimeSelect
            size="sm"
            variant="ghost"
            class="agent-directory-inline-select"
            :model-value="agent.runtimeId"
            :online-only="false"
            :menu-min-width="AGENT_LIST_SELECT_MENU_MIN_WIDTH"
            :placeholder="t('collection.pickRuntime')"
            @update:model-value="setAgentRuntime(agent, $event ?? '')"
          />
        </span>
        <span v-if="picker" class="agent-directory-field">{{ agent.model || "auto" }}</span>
        <span v-else class="agent-directory-field" @click.stop @mousedown.stop>
          <RuntimeModelSelect
            compact
            size="sm"
            class="agent-directory-inline-select"
            :model-value="agent.model || 'auto'"
            :runtime-id="agent.runtimeId"
            :menu-min-width="AGENT_LIST_SELECT_MENU_MIN_WIDTH"
            @update:model-value="setAgentModel(agent, $event)"
          />
        </span>
        <span class="agent-directory-status" :data-status="picker ? undefined : agentStatusKey(agent)">{{ picker ? "" : agentStatus(agent) }}</span>
        <component :is="picker ? 'span' : 'RouterLink'" v-bind="picker ? {} : { to: `/agents/${agent.id}` }" class="agent-directory-hit">
          <span>{{ picker ? "" : agentTaskCount(agent.id) }}</span>
        </component>
        <UiButton v-if="!picker && !isMiku(agent)" class="icon-button" :tip="t('collection.deleteAgent')" @click.stop="removeAgent(agent)"><Trash2 :size="13" /></UiButton>
        <span v-else />
      </div>
    </div>

    <div v-else-if="kind === 'squads'" class="agent-directory squad-directory" :class="{ 'is-picker': picker }">
      <div class="agent-directory-head">
        <span v-if="picker" class="agent-directory-check">
          <input
            type="checkbox"
            class="ui-checkbox"
            :checked="allVisibleSquadsSelected"
            :aria-label="t('collection.selectAllAgents')"
            @change="onSelectAllVisibleSquads"
          />
        </span>
        <span>{{ t("collection.col.squad") }}</span>
        <span>{{ t("collection.col.leader") }}</span>
        <span>{{ t("collection.col.members") }}</span>
        <span v-if="!picker" />
      </div>
      <p v-if="!squadPool.length" class="empty-copy">{{ t("collection.emptySquads") }}</p>
      <p v-else-if="!visibleSquads.length" class="empty-copy">{{ t("collection.noMatchSquad", { query: squadQuery }) }}</p>
      <div v-for="squad in visibleSquads" :key="squad.id" class="agent-directory-row">
        <span v-if="picker" class="agent-directory-check" @click.stop @mousedown.stop>
          <input
            type="checkbox"
            class="ui-checkbox"
            :checked="agentRowSelected(squad.id)"
            :aria-label="squad.name"
            @change="setAgentRowSelected(squad.id, ($event.target as HTMLInputElement).checked)"
          />
        </span>
        <component :is="picker ? 'span' : 'RouterLink'" v-bind="picker ? {} : { to: `/squads/${squad.id}` }" class="agent-directory-hit">
          <span class="agent-directory-identity">
            <span class="squad-mark" aria-hidden="true"><Users :size="16" /></span>
            <span>
              <strong>{{ squad.name }}</strong>
              <small>{{ squad.description || t("common.noDescription") }}</small>
            </span>
          </span>
          <span class="squad-leader-cell">
            <AgentAvatar
              :value="agentPool.find((agent) => agent.id === squad.leaderAgentId)?.avatar"
              :name="agentPool.find((agent) => agent.id === squad.leaderAgentId)?.name"
              :size="22"
            />
            <span>{{ agentPool.find((agent) => agent.id === squad.leaderAgentId)?.name ?? t("collection.unspecified") }}</span>
          </span>
        </component>
        <span class="squad-member-stack" @click.stop @mousedown.stop>
          <AvatarStack
            :items="squadMemberItems(squad)"
            :max="SQUAD_AVATAR_VISIBLE"
            :size="22"
            :dialog-title="t('collection.members')"
          />
        </span>
        <UiButton v-if="!picker" class="icon-button" :tip="t('collection.deleteSquad')" @click.stop="removeSquad(squad)"><Trash2 :size="13" /></UiButton>
      </div>
    </div>

    <div v-else-if="kind === 'stats'" class="ds-stat-grid">
      <div class="ds-stat"><span>{{ t("collection.stat.completedToday") }}</span><strong>{{ store.data?.stats.completedToday ?? 0 }}</strong></div>
      <div class="ds-stat"><span>{{ t("collection.stat.running") }}</span><strong>{{ store.runningCount }}</strong></div>
      <div class="ds-stat"><span>{{ t("collection.stat.queued") }}</span><strong>{{ store.queuedCount }}</strong></div>
      <div class="ds-stat"><span>{{ t("collection.stat.failedToday") }}</span><strong>{{ store.data?.stats.failedToday ?? 0 }}</strong></div>
    </div>

    <section v-else class="ds-card ds-empty">
      <h3>{{ t("collection.skeletonTitle") }}</h3>
      <p>{{ t("collection.skeletonHint") }}</p>
    </section>

    <UiModal v-if="batchRuntimeOpen" @click.self="batchRuntimeOpen = false">
      <form class="modal domain-modal" @submit.prevent="confirmBatchRuntime">
        <header class="modal-heading">
          <h2>{{ t("collection.batchSetRuntime") }}</h2>
          <UiButton class="icon-button" type="button" @click="batchRuntimeOpen = false"><X :size="16" /></UiButton>
        </header>
        <p>{{ t("collection.batchRuntimeCount", { n: selectedAgentCount }) }}</p>
        <RuntimeSelect
          :model-value="batchRuntimeId"
          :online-only="false"
          :placeholder="t('collection.pickRuntime')"
          :aria-label="t('collection.batchSetRuntime')"
          @update:model-value="batchRuntimeId = $event ?? ''"
        />
        <div class="modal-actions">
          <UiButton type="button" @click="batchRuntimeOpen = false">{{ t("common.cancel") }}</UiButton>
          <UiButton type="submit" variant="primary" :disabled="!batchRuntimeId">{{ t("common.save") }}</UiButton>
        </div>
      </form>
    </UiModal>

    <UiModal v-if="editor" @click.self="editor = ''">
      <form class="modal domain-modal" @submit.prevent="saveEditor">
        <header class="modal-heading">
          <h2 v-if="editor === 'agent'">{{ agentForm.id ? t("collection.editAgent") : t("collection.newAgent") }}</h2>
          <h2 v-else>{{ squadForm.id ? t("collection.editSquad") : t("collection.newSquad") }}</h2>
          <UiButton class="icon-button" @click="editor = ''"><X :size="16" /></UiButton>
        </header>
        <template v-if="editor === 'agent'">
          <span class="ds-overline">{{ t("collection.basicInfo") }}</span>
          <AvatarPicker
            v-model="agentForm.avatar"
            :name="agentForm.name"
            :locked="Boolean(agentForm.id && (isMiku({ id: agentForm.id, systemKey: agentForm.systemKey }) || agentForm.id === 'miku'))"
            @error="error = $event"
          />
          <label>{{ t("collection.field.name") }}<UiInput v-model="agentForm.name" required :placeholder="t('collection.namePlaceholder')" /></label>
          <label>{{ t("collection.field.description") }}<UiTextarea v-model="agentForm.description" rows="2" :placeholder="t('collection.descPlaceholder')" /></label>
          <label>{{ t("collection.field.instructions") }}<UiTextarea v-model="agentForm.instructions" rows="4" :placeholder="t('collection.instructionsPlaceholder')" /></label>
          <span class="ds-overline">{{ t("collection.runConfig") }}</span>
          <div class="form-row">
            <label>{{ t("collection.col.runtime") }}
              <RuntimeSelect
                v-model="agentForm.runtimeId"
                required
                :placeholder="t('collection.pickRuntime')"
                @update:model-value="agentForm.model = 'auto'"
              />
            </label>
            <label>{{ t("collection.field.model") }}<RuntimeModelSelect v-model="agentForm.model" :runtime-id="agentForm.runtimeId" /></label>
          </div>
          <span class="ds-overline">{{ t("collection.permissions") }}</span>
          <fieldset>
            <legend>{{ t("collection.availableSkills") }}</legend>
            <label v-for="resource in availableAgentResources.filter((item) => item.kind === 'skill')" :key="resource.id" class="check-row">
              <UiInput v-model="agentForm.skillIds" type="checkbox" :value="resource.id" />{{ resource.name }} <small>{{ resource.sourceLabel || resource.owner }}</small>
            </label>
            <small v-if="!availableAgentResources.some((item) => item.kind === 'skill')">{{ t("collection.noSkills") }}</small>
          </fieldset>
          <SkillActions v-model:changes="actionChanges" :agent-id="agentForm.id" :skill-ids="agentForm.skillIds" />
          <fieldset>
            <legend>{{ t("collection.availableMcp") }}</legend>
            <label v-for="resource in availableAgentResources.filter((item) => item.kind === 'mcp')" :key="resource.id" class="check-row">
              <UiInput v-model="agentForm.mcpIds" type="checkbox" :value="resource.id" />{{ resource.name }} <small>{{ resource.sourceLabel || resource.owner }}</small>
            </label>
            <small v-if="!availableAgentResources.some((item) => item.kind === 'mcp')">{{ t("collection.noMcp") }}</small>
          </fieldset>
        </template>
        <template v-else-if="editor === 'squad'">
          <label>{{ t("collection.squadName") }}<UiInput v-model="squadForm.name" required :placeholder="t('collection.squadNamePlaceholder')" /></label>
          <label>{{ t("collection.field.description") }}<UiTextarea v-model="squadForm.description" rows="3" /></label>
          <label>{{ t("collection.leader") }}
            <UiSelect
              v-model="squadForm.leaderAgentId"
              required
              :placeholder="t('collection.pickLeader')"
              :options="(store.data?.agents ?? []).map((agent) => ({ value: agent.id, label: agent.name, avatar: agent.avatar }))"
            />
          </label>
          <fieldset>
            <legend>{{ t("collection.members") }}</legend>
            <label v-for="agent in store.data?.agents" :key="agent.id" class="check-row">
              <UiInput v-model="squadForm.memberAgentIds" type="checkbox" :value="agent.id" />
              <AgentAvatar :value="agent.avatar" :name="agent.name" :size="20" />
              <span>{{ agent.name }}</span>
            </label>
          </fieldset>
        </template>
        <p v-if="error" class="form-error">{{ error }}</p>
        <div class="modal-actions">
          <UiButton @click="editor = ''">{{ t("common.cancel") }}</UiButton>
          <UiButton variant="primary" type="submit" :class="{ 'is-loading': busy }" :disabled="busy">{{ busy ? t("common.saving") : t("common.save") }}</UiButton>
        </div>
      </form>
    </UiModal>
    <CreateRuntimeDialog
      v-if="runtimeModal !== null"
      :runtime="runtimeModal === 'new' ? null : runtimeModal"
      @close="runtimeModal = null"
    />
    <RuntimeAccountsDialog
      v-if="accountRuntime"
      :runtime="accountRuntime"
      :status="accountSummaries[accountRuntime.id]"
      @update="setAccountStatus"
      @login="loginRuntime = accountRuntime"
      @close="accountRuntime = null"
    />
    <RuntimeLoginTerminal
      v-if="loginRuntime"
      :runtime="loginRuntime"
      @done="onLoginDone"
      @close="loginRuntime = null"
    />
  </div>
</template>
