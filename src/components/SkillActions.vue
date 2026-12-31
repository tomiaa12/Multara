<script setup lang="ts">
import { ref, watch } from "vue";
import { t } from "../i18n";
import { skillActionPreviews, type SkillActionPreview, type ActionChanges } from "../services/backend";

const props = defineProps<{ agentId?: string; skillIds: string[]; changes?: ActionChanges; save?: (changes: ActionChanges) => Promise<void> }>();
const emit = defineEmits<{ "update:changes": [changes: ActionChanges] }>();
const rows = ref<SkillActionPreview[]>([]);
const error = ref("");
const busy = ref(false);
let request = 0;
async function refresh() {
  const token = ++request;
  error.value = "";
  try {
    const result = await skillActionPreviews(props.agentId ?? "", props.skillIds);
    if (token !== request) return;
    rows.value = result;
    if (props.changes) {
      const next: ActionChanges = {};
      for (const row of result) {
        const digest = props.changes[row.skill];
        if (digest === null || (digest && digest === row.digest && !row.missing?.length)) next[row.skill] = digest;
      }
      emit("update:changes", next);
    }
  } catch (cause) {
    if (token === request) error.value = String(cause);
  }
}
watch(() => [props.agentId, ...props.skillIds], () => { rows.value = []; void refresh(); }, { immediate: true });
async function change(skill: string, digest: string | null) {
  if (!props.save) {
    emit("update:changes", { ...props.changes, [skill]: digest });
    return;
  }
  busy.value = true;
  try {
    await props.save({ [skill]: digest });
    await refresh();
  } finally {
    busy.value = false;
  }
}
function active(row: SkillActionPreview) {
  return props.changes && Object.hasOwn(props.changes, row.skill) ? !!props.changes[row.skill] : row.current;
}
</script>

<template>
  <section v-if="rows.length || error" class="skill-actions">
    <header><strong>{{ t("action.title") }}</strong><button type="button" :disabled="busy" @click="refresh">{{ t("common.refresh") }}</button></header>
    <small>{{ t("action.trust") }}</small>
    <span v-if="error" role="alert">{{ error }}</span>
    <article v-for="row in rows" :key="row.skill">
      <strong>{{ row.skill }}</strong>
      <span v-if="row.error" role="alert">{{ row.error }}</span>
      <template v-else>
        <details><summary>scripts/{{ row.script }}</summary><code>SHA-256 {{ row.sha256 }}</code></details>
        <div v-for="(spec, name) in row.actions" :key="name">
          <code>{{ name }}({{ [...new Set([...spec.required, ...(spec.projectContext ? ['project'] : [])])].join(', ') }})</code>
          · {{ spec.readOnly ? t("action.read") : t("action.write") }}
        </div>
        <div v-if="row.dependencies?.length">{{ t("action.dependencies") }} · {{ row.dependencies.join(", ") }}</div>
        <div v-if="row.missing?.length">{{ t("action.missing") }} · {{ row.missing.join(", ") }}</div>
      </template>
      <button v-if="!active(row) && row.digest" type="button" :disabled="busy || !!row.missing?.length" @click="change(row.skill, row.digest)">
        {{ row.registered && !row.current ? t("action.renew") : t("action.enable") }}
      </button>
      <button v-if="active(row) || (row.registered && changes?.[row.skill] !== null)" type="button" :disabled="busy" @click="change(row.skill, null)">{{ t("action.disable") }}</button>
    </article>
  </section>
</template>

<style scoped>
.skill-actions { display: grid; gap: 8px; margin-block: 12px; min-width: 0; font-size: 13px; overflow-wrap: anywhere; }
header { display: flex; align-items: center; justify-content: space-between; }
article { padding: 10px; border: 1px solid var(--color-border); border-radius: 8px; line-height: 1.7; }
summary, button { cursor: pointer; }
button { padding: 4px 8px; border-radius: 5px; background: color-mix(in srgb, currentColor 9%, transparent); }
button:disabled { opacity: .5; cursor: default; }
small, details { opacity: .8; }
[role="alert"] { display: block; color: var(--color-danger); }
</style>
