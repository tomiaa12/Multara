<script setup lang="ts">
import { computed, defineAsyncComponent, ref } from "vue";
import { Download } from "@lucide/vue";
import type { Agent, GlobalResource, Squad } from "../../domain/types";
import type { RemoteHost } from "../../domain/remote";
import { showToast } from "../../components/ui/toast";
import { t } from "../../i18n";
import { invoke } from "../../services/dev-backend";
import { RemoteCallError, remoteInvoke } from "../../services/remote-invoke";
import { useAppStore } from "../../stores/app";
import { useRemoteStore } from "../../stores/remote";

const CollectionView = defineAsyncComponent(() => import("../CollectionView.vue"));
const SkillsView = defineAsyncComponent(() => import("../SkillsView.vue"));
const McpView = defineAsyncComponent(() => import("../McpView.vue"));

type Kind = "agents" | "squads" | "skills" | "mcp";
type Conflict = "skip" | "rename" | "overwrite";
type TextFile = { path: string; content: string };
type SkillBundle = GlobalResource & { files: TextFile[]; exportError?: string | null };
type McpBundle = GlobalResource & { entry: unknown; exportError?: string | null };
type Snapshot = {
  kind: string;
  agents: Agent[];
  squads: Squad[];
  skills: SkillBundle[];
  mcps: McpBundle[];
};
type Report = { imported: string[]; skipped: { name: string; reason: string }[] };

const props = defineProps<{ kind: Kind }>();
const remote = useRemoteStore();
const store = useAppStore();
const open = ref(false);
const host = ref<RemoteHost | null>(null);
const loading = ref(false);
const importing = ref(false);
const error = ref("");
const snapshot = ref<Snapshot | null>(null);
const selected = ref<string[]>([]);
const conflict = ref<Conflict>("skip");

const onlineHosts = computed(() => remote.hosts.filter((item) => item.status?.state === "online"));
const visible = computed(() => !remote.isRemote && onlineHosts.value.length > 0);

const skills = computed(() => (snapshot.value?.skills ?? []).filter((item) => !item.exportError));
const mcps = computed(() => (snapshot.value?.mcps ?? []).filter((item) => !item.exportError));
const blocked = computed(() => {
  const skillsBlocked = (snapshot.value?.skills ?? []).filter((item) => item.exportError).length;
  const mcpBlocked = (snapshot.value?.mcps ?? []).filter((item) => item.exportError).length;
  return skillsBlocked + mcpBlocked;
});

function resetPicker() {
  host.value = null;
  snapshot.value = null;
  selected.value = [];
  error.value = "";
  conflict.value = "skip";
}

function close() {
  open.value = false;
  resetPicker();
}

async function choose(item: RemoteHost) {
  host.value = item;
  loading.value = true;
  error.value = "";
  selected.value = [];
  try {
    snapshot.value = await remoteInvoke<Snapshot>(item.id, "export_catalog", { kind: props.kind });
  } catch (cause) {
    snapshot.value = null;
    error.value = cause instanceof RemoteCallError ? cause.detail.message : cause instanceof Error ? cause.message : String(cause);
  } finally {
    loading.value = false;
  }
}

async function confirm() {
  const current = snapshot.value;
  const picked = new Set(selected.value);
  if (!current || !host.value || !picked.size || importing.value) return;
  importing.value = true;
  error.value = "";
  try {
    const report = await invoke<Report>("import_catalog", {
      request: {
        kind: props.kind,
        onConflict: conflict.value,
        hostId: host.value.id,
        agents: props.kind === "squads" ? current.agents : current.agents.filter((item) => picked.has(item.id)),
        squads: current.squads.filter((item) => picked.has(item.id)),
        skills: current.skills
          .filter((item) => picked.has(item.id) && !item.exportError)
          .map((item) => ({ owner: item.owner, name: item.name, files: item.files })),
        mcps: current.mcps
          .filter((item) => picked.has(item.id) && !item.exportError)
          .map((item) => ({ owner: item.owner, name: item.name, entry: item.entry })),
      },
    });
    if (props.kind === "agents" || props.kind === "squads") await store.refreshAgentsAndSquads();
    else await store.refreshResources();
    const skipped = report.skipped[0];
    showToast(
      skipped
        ? t("catalog.importedWithSkip", { imported: report.imported.length, skipped: report.skipped.length, reason: skipped.reason })
        : t("catalog.imported", { imported: report.imported.length }),
      report.imported.length ? "success" : "warning",
    );
    close();
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  } finally {
    importing.value = false;
  }
}
</script>

<template>
  <UiButton v-if="visible" @click="open = true">
    <Download :size="14" /> {{ t("catalog.import") }}
  </UiButton>
  <UiModal v-if="open" size="lg" @close="close">
    <div class="catalog-import modal">
      <header class="modal-heading">
        <div>
          <h2>{{ t("catalog.import") }}</h2>
          <p>{{ host ? t("catalog.fromHost", { name: host.name }) : t("catalog.pickHostHint") }}</p>
        </div>
        <div class="header-actions">
          <UiButton v-if="host" size="small" @click="resetPicker">{{ t("catalog.back") }}</UiButton>
          <UiButton size="small" @click="close">{{ t("common.close") }}</UiButton>
        </div>
      </header>

      <p v-if="error" class="catalog-import-error">{{ error }}</p>
      <p v-else-if="blocked">{{ t("catalog.blocked", { n: blocked }) }}</p>

      <div v-if="!host" class="catalog-host-list">
        <button v-for="item in onlineHosts" :key="item.id" type="button" class="catalog-host" @click="choose(item)">
          <strong>{{ item.name }}</strong>
          <small>{{ item.address }}:{{ item.port }}</small>
        </button>
      </div>
      <p v-else-if="loading" class="catalog-import-status">{{ t("catalog.loading") }}</p>
      <div v-else-if="snapshot" class="catalog-import-body">
        <CollectionView
          v-if="kind === 'agents' || kind === 'squads'"
          picker
          :catalog-agents="snapshot.agents"
          :catalog-squads="snapshot.squads"
          v-model:selected="selected"
        />
        <SkillsView
          v-else-if="kind === 'skills'"
          picker
          :catalog-skills="skills"
          :catalog-agents="snapshot.agents"
          v-model:selected="selected"
        />
        <McpView
          v-else
          picker
          :catalog-servers="mcps"
          :catalog-agents="snapshot.agents"
          v-model:selected="selected"
        />
      </div>
      <footer v-if="host && snapshot" class="catalog-import-foot">
        <label>
          {{ t("catalog.conflict") }}
          <UiSelect
            v-model="conflict"
            :options="[
              { value: 'skip', label: t('catalog.conflict.skip') },
              { value: 'rename', label: t('catalog.conflict.rename') },
              { value: 'overwrite', label: t('catalog.conflict.overwrite') },
            ]"
          />
        </label>
        <UiButton variant="primary" :disabled="!selected.length || importing" @click="confirm">
          {{ t("catalog.importCount", { n: selected.length }) }}
        </UiButton>
      </footer>
    </div>
  </UiModal>
</template>

<style scoped>
.catalog-import {
  width: min(1120px, calc(100vw - 32px));
  max-height: calc(100vh - 32px);
  display: flex;
  flex-direction: column;
  gap: 12px;
}
.catalog-import-body {
  min-height: 0;
  height: min(680px, calc(100vh - 220px));
  overflow: auto;
}
.catalog-import-error { color: var(--color-danger, #c24141); }
.catalog-host-list { display: grid; gap: 8px; }
.catalog-host {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 2px;
  padding: 12px 14px;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-md, 8px);
  background: transparent;
  color: inherit;
  text-align: left;
  cursor: pointer;
}
.catalog-import-foot {
  display: flex;
  justify-content: space-between;
  align-items: end;
  gap: 12px;
}
.catalog-import-foot label { display: flex; flex-direction: column; gap: 4px; min-width: 180px; }
</style>
