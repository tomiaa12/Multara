<script lang="ts">
type Page = { name: string; content: string; revision: string };
// Keep unsaved edits when the user closes the rail or changes requirements.
const drafts = new Map<string, Map<string, Page>>();
</script>

<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { Pencil, Plus, RefreshCw, Trash2 } from "@lucide/vue";
import { remoteHostId } from "../../services/remote-target";
import { confirmDialog } from "../ui/confirm-dialog";
import { invoke } from "../../services/dev-backend";
import { t } from "../../i18n";
import UiButton from "../ui/UiButton.vue";
import WorkspaceFileTree from "./WorkspaceFileTree.vue";
import EditorWithDiff from "./EditorWithDiff.vue";
import MarkdownPreview from "./MarkdownPreview.vue";
import MarkdownSourceSwitch from "./MarkdownSourceSwitch.vue";

const props = defineProps<{ projectId: string; target?: HTMLElement | null }>();
const projectId = props.projectId;
const draftKey = JSON.stringify([remoteHostId(), projectId]);
const pending = drafts.get(draftKey) ?? new Map<string, Page>();
const files = ref<Page[]>([]);
const name = ref("MEMORY.md");
const mode = ref<"preview" | "source">("source");
const busy = ref(false);
const error = ref("");
const saved = ref(false);
const creating = ref(false);
const filename = ref("");
const renaming = ref(false);
function startName(rename: boolean) {
  creating.value = !creating.value || renaming.value !== rename;
  renaming.value = rename;
  filename.value = rename ? name.value : "";
  error.value = "";
}
const current = computed(() => files.value.find(p => p.name === name.value));
const dirty = ref(false);

function select(path: string) {
  creating.value = false;
  name.value = path;
  dirty.value = pending.has(path);
  saved.value = false;
  error.value = "";
}

async function reload() {
  busy.value = true;
  error.value = "";
  try {
    const pages = await invoke<Page[]>("list_project_memory", { projectId });
    const merged = new Map(pages.map(p => [p.name, p]));
    for (const [key, draft] of pending) merged.set(key, draft);
    files.value = [...merged.values()];
    select(merged.has(name.value) ? name.value : "MEMORY.md");
  } catch (e) { error.value = String(e); }
  finally { busy.value = false; }
}
onMounted(reload);

async function listDirectory(path: string) {
  return path ? [] : files.value.map(p => ({
    name: p.name, path: p.name, isDirectory: false, depth: 0, size: new Blob([p.content]).size,
  }));
}

function edit(content: string, fromUser: boolean) {
  if (!current.value || !fromUser) return;
  current.value.content = content;
  pending.set(name.value, current.value);
  drafts.set(draftKey, pending);
  dirty.value = true;
  saved.value = false;
}

function create() {
  const base = filename.value.trim().replace(/\.md$/, "");
  const path = base + ".md";
  if (!/^[\p{L}\p{N}_-][\p{L}\p{N}_.-]*$/u.test(base) || path.includes("..") ||
      new Blob([path]).size > 180 || files.value.some(p => p.name === path)) {
    error.value = t("projectMemory.invalid");
    return;
  }
  if (renaming.value) {
    void changeFile(path);
    return;
  }
  files.value.push({ name: path, content: "", revision: "" });
  select(path);
  edit("", true);
  creating.value = false;
  filename.value = "";
  mode.value = "source";
}

async function save() {
  const page = current.value;
  if (!page || busy.value || !dirty.value) return;
  busy.value = true;
  error.value = "";
  const content = page.content;
  try {
    page.revision = await invoke<string>("save_project_memory", {
      projectId, name: page.name, content, revision: page.revision,
    });
    if (page.content === content) {
      pending.delete(page.name);
      if (!pending.size) drafts.delete(draftKey);
      if (current.value === page) { saved.value = true; dirty.value = false; }
    }
  } catch (e) {
    error.value = String(e) === "memory_conflict" ? t("projectMemory.conflict") : String(e);
  } finally { busy.value = false; }
}
async function changeFile(newName: string | null) {
  const page = current.value;
  if (busy.value || !page || dirty.value || page.name === "MEMORY.md") return;
  if (!newName && !await confirmDialog(t("explorer.delete.confirmTrash", { what: page.name }), { danger: true })) return;
  busy.value = true;
  try {
    await invoke("change_project_memory_file", { projectId, name: page.name, revision: page.revision, newName });
    select(newName || "MEMORY.md");
    await reload();
  } catch (e) {
    error.value = String(e) === "memory_conflict" ? t("projectMemory.conflict") : String(e);
  } finally { busy.value = false; }
}
async function discard() {
  if (!await confirmDialog(t("common.discardUnsavedConfirm"), { danger: true })) return;
  pending.delete(name.value);
  if (!pending.size) drafts.delete(draftKey);
  void reload();
}
</script>

<template>
  <div class="memory-panel" :class="{ split: !target }">
    <div class="memory-list">
      <header>
        <strong>{{ t("projectMemory.title") }}</strong>
        <template v-if="current && name !== 'MEMORY.md' && !dirty">
          <UiButton variant="ghost" size="icon" :tip="t('workbench.rename')" :disabled="busy" @click="startName(true)"><Pencil :size="14" /></UiButton>
          <UiButton variant="ghost" size="icon" :tip="t('common.delete')" :disabled="busy" @click="changeFile(null)"><Trash2 :size="14" /></UiButton>
        </template>
        <UiButton variant="ghost" size="icon" :tip="t('common.refresh')" :disabled="busy" @click="reload"><RefreshCw :size="14" /></UiButton>
        <UiButton variant="ghost" size="icon" :tip="t('workbench.newFile')" :disabled="busy || !files.length" @click="startName(false)"><Plus :size="16" /></UiButton>
      </header>
      <form v-if="creating" @submit.prevent="create">
        <input v-model="filename" :aria-label="t('workbench.newFile')" placeholder="notes.md" @keydown.esc="creating = false" />
        <UiButton type="submit" size="icon" :tip="renaming ? t('workbench.rename') : t('workbench.newFile')"><Plus :size="14" /></UiButton>
      </form>
      <small v-if="error" role="alert">{{ error }}</small>
      <WorkspaceFileTree v-if="files.length" :key="files.map(p => p.name).join('/')"
        :state-key="'project-memory.' + projectId" :selected-path="name"
        :list-directory="listDirectory" @open="select" />
    </div>
    <Teleport :to="target || 'body'" :disabled="!target">
      <div v-if="current" class="memory-editor" :class="{ overlay: target }" @keydown.stop @keydown.meta.s.prevent="save" @keydown.ctrl.s.prevent="save">
        <header>
          <strong>{{ dirty ? '● ' : '' }}{{ name }}</strong>
          <span v-if="saved">{{ t("agent.memory.saved") }}</span>
          <UiButton v-if="dirty" variant="ghost" :disabled="busy" @click="discard">{{ t("projectMemory.discard") }}</UiButton>
          <UiButton :disabled="busy || !dirty" @click="save">{{ t("common.save") }}</UiButton>
        </header>
        <div class="agent-md-editor">
          <MarkdownSourceSwitch v-model="mode" />
          <MarkdownPreview v-if="mode === 'preview'" :content="current.content" :path="name" />
          <EditorWithDiff v-show="mode === 'source'" :key="name" :file-path="name"
            :workspace-id="'memory-' + projectId" :content="current.content"
            language="markdown" :git="false" word-wrap @change="edit" />
        </div>
      </div>
    </Teleport>
  </div>
</template>

<style scoped>
.memory-panel, .memory-editor, .memory-list {
  display: flex; flex-direction: column; min-width: 0; min-height: 0; height: 100%; overflow: hidden;
}
.memory-panel { flex: 1; }
.split { position: relative; container: memory / inline-size; }
.split .memory-list { flex: 0 0 30%; }
.split .memory-editor { flex: 1; }
@container memory (min-width: 560px) {
  .memory-list { width: 32%; }
  .memory-editor { position: absolute; inset: 0 0 0 32%; border-left: 1px solid var(--color-border); }
  .split .memory-list { flex-basis: 100%; }
}
.memory-editor { background: var(--color-surface-raised); border-top: 1px solid var(--color-border); }
.overlay { position: absolute; inset: 0; z-index: 5; }
.memory-editor .agent-md-editor { flex: 1; min-height: 0; border: none; border-radius: 0; }
header, form { display: flex; align-items: center; gap: 4px; padding: 4px 8px; font-size: 12px; }
header { border-bottom: 1px solid var(--color-border); }
strong, input { min-width: 0; flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
small { padding: 6px; overflow-wrap: anywhere; }
.memory-list > :last-child:not(header, form, small) { flex: 1; min-height: 0; }
</style>
