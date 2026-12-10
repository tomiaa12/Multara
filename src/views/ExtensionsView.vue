<script setup lang="ts">
import { onMounted, ref } from "vue";
import { t } from "../i18n";
import { confirmDialog } from "../components/ui/confirm-dialog";
import {
  commitExtension,
  forkExtension,
  listExtensions,
  previewExtension,
  restoreExampleExtension,
  setExtensionEnabled,
  uninstallExtension,
  type ExtensionRow,
} from "../services/extensions";

const rows = ref<ExtensionRow[]>([]);
const source = ref("");
const error = ref("");
const busy = ref(false);

async function reload() {
  rows.value = await listExtensions();
}

onMounted(() => {
  reload().catch((reason: unknown) => {
    error.value = reason instanceof Error ? reason.message : String(reason);
  });
});

async function install() {
  error.value = "";
  busy.value = true;
  try {
    const preview = await previewExtension(source.value.trim());
    const problems = preview.problems as { message?: string }[] | undefined;
    if (problems?.length) {
      error.value = problems.map((item) => item.message).filter(Boolean).join("\n");
      return;
    }
    const detail = [
      t("ext.confirmInstall"),
      JSON.stringify(preview.summary ?? {}, null, 2),
      ((preview.permissions as string[] | undefined) ?? []).join(", "),
      preview.runsProcesses ? t("ext.processes") : "",
    ]
      .filter(Boolean)
      .join("\n\n");
    const ok = await confirmDialog(preview.name as string, { detail, type: "warning" });
    if (!ok) return;
    await commitExtension(String(preview.stagingId ?? ""));
    source.value = "";
    await reload();
  } catch (reason) {
    error.value = reason instanceof Error ? reason.message : String(reason);
  } finally {
    busy.value = false;
  }
}

async function toggle(row: ExtensionRow) {
  await setExtensionEnabled(row.row.id, !row.row.enabled);
  await reload();
}

async function remove(row: ExtensionRow) {
  const ok = await confirmDialog(t("ext.uninstall"), { danger: true });
  if (!ok) return;
  await uninstallExtension(row.row.id);
  await reload();
}

async function fork(row: ExtensionRow) {
  await forkExtension(row.row.id);
  await reload();
}

async function restore() {
  error.value = "";
  const ok = await confirmDialog(t("ext.restoreExample"), {
    detail: t("ext.restoreExampleDetail"),
    type: "warning",
  });
  if (!ok) return;
  busy.value = true;
  try {
    await restoreExampleExtension();
    await reload();
  } catch (reason) {
    error.value = reason instanceof Error ? reason.message : String(reason);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <main class="extensions-page">
    <header>
      <h1>{{ t("nav.extensions") }}</h1>
      <button type="button" :disabled="busy" @click="restore">{{ t("ext.restoreExample") }}</button>
    </header>
    <form class="extensions-install" @submit.prevent="install">
      <input v-model="source" :placeholder="t('ext.source')" :disabled="busy" />
      <button type="submit" :disabled="busy || !source.trim()">{{ t("ext.install") }}</button>
    </form>
    <p v-if="error" class="extensions-error">{{ error }}</p>
    <p v-if="!rows.length" class="extensions-empty">{{ t("ext.empty") }}</p>
    <ul v-else>
      <li v-for="row in rows" :key="row.row.id">
        <div>
          <strong>{{ row.name || row.row.id }}</strong>
          <span v-if="row.builtinExample" class="extensions-badge">{{ t("ext.example") }}</span>
          <span>{{ row.row.id }} · {{ row.row.version }} · {{ row.row.state }}</span>
          <p v-if="row.builtinExample" class="extensions-note">{{ t("ext.exampleHint") }}</p>
          <p v-if="row.problems?.length">{{ t("ext.problems") }}</p>
        </div>
        <div class="extensions-actions">
          <button type="button" @click="toggle(row)">
            {{ row.row.enabled ? t("ext.disable") : t("ext.enable") }}
          </button>
          <button v-if="row.row.state === 'installed'" type="button" @click="fork(row)">
            {{ t("ext.fork") }}
          </button>
          <button type="button" @click="remove(row)">{{ t("ext.uninstall") }}</button>
        </div>
      </li>
    </ul>
  </main>
</template>

<style scoped>
.extensions-page {
  padding: 24px 28px;
  max-width: 880px;
}
.extensions-page header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}
.extensions-badge {
  margin-left: 8px;
  font-size: 12px;
  opacity: 0.7;
}
.extensions-note {
  margin: 4px 0 0;
  opacity: 0.7;
}
.extensions-install {
  display: flex;
  gap: 8px;
  margin: 16px 0;
}
.extensions-install input {
  flex: 1;
  min-width: 0;
}
.extensions-page ul {
  list-style: none;
  padding: 0;
  margin: 0;
  display: grid;
  gap: 12px;
}
.extensions-page li {
  display: flex;
  justify-content: space-between;
  gap: 16px;
  padding: 12px 0;
  border-bottom: 1px solid color-mix(in srgb, currentColor 12%, transparent);
}
.extensions-actions {
  display: flex;
  gap: 8px;
  align-items: center;
}
.extensions-error {
  white-space: pre-wrap;
}
.extensions-page span,
.extensions-empty {
  opacity: 0.7;
}
</style>
