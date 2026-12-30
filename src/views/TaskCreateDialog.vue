<script setup lang="ts">
import { appStorage } from "../utils/safe-storage";
import { computed, onBeforeUnmount, onMounted, reactive, ref, watch } from "vue";
import { useRoute } from "vue-router";
import { Maximize2, Minimize2, Plus, X } from "@lucide/vue";
import type { EditorSelectionContext, MessageAttachmentInput, TaskStatus } from "../domain/types";
import { isMiku } from "../domain/types";
import { useAppStore } from "../stores/app";
import * as backend from "../services/backend";
import { fileToBase64 } from "../utils/file-base64";
import ChatComposer from "../components/chat/ChatComposer.vue";
import ComposerPasteImages from "../components/chat/ComposerPasteImages.vue";
import { buildChatTargetOptions } from "../components/chat/chat-target-options";
import {
  formatAgentPrompt,
  parseUserPromptNodes,
  type ComposerNode,
} from "../components/chat/composer-content";
import {
  classifyClipboardEntry,
  type OsDroppedEntry,
  type WorkspaceFileDragPayload,
} from "../components/chat/workspace-file-drag";
import { externalPathChip, workspacePathChip } from "../components/chat/composer-path-chips";
import * as explorerBackend from "../services/explorer-backend";
import TagManageDialog from "../components/ui/TagManageDialog.vue";
import TagPicker from "../components/ui/TagPicker.vue";
import {
  addRequirementCategory,
  recolorRequirementCategory,
  removeRequirementCategory,
  renameRequirementCategory,
  saveRequirementCategories,
  sharedRequirementCategories,
  type RequirementCategoryState,
} from "./dashboard/requirement-categories";
import { TASK_COLUMNS } from "./task-board";
import { readTaskMeta, writeTaskMeta } from "./task-meta";
import { requirementIds, syncRequirementChips } from "./task-project-links";
import { escapeClosesDialog } from "./dialog-escape";
import { confirmDialog } from "../components/ui/confirm-dialog";
import { recordComposerRecent } from "../stores/composer-recent-paths";
import { t } from "../i18n";

const props = defineProps<{
  initialStatus: TaskStatus;
  /** 从待规划 / 待办列打开时，状态已确定，不再展示选择。 */
  lockStatus?: boolean;
}>();

const emit = defineEmits<{
  close: [];
}>();

const store = useAppStore();
const route = useRoute();
const busy = ref(false);
const error = ref("");
const expanded = ref(false);
const keepOpen = ref(false);
const showTagManage = ref(false);
const categories = sharedRequirementCategories();
const contexts = ref<EditorSelectionContext[]>([]);
const pastes = ref<Array<MessageAttachmentInput & { previewUrl: string }>>([]);
const composerEmpty = ref(true);
const composer = ref<{
  clear: () => void;
  insertChip: (item: EditorSelectionContext) => void;
  focus: () => void;
  restore: (nodes: ComposerNode[]) => void;
  snapshot: () => ComposerNode[];
  serialize: () => { text: string; nodes: ComposerNode[]; empty: boolean };
  openAttachMenu: (defaultCategory?: string) => void;
} | null>(null);
let syncingProjectChips = false;

const PASTE_LIMIT = 8;
const PASTE_MAX_BYTES = 25 * 1024 * 1024;

const form = reactive({
  status: props.initialStatus,
  agentId: "",
  projectIds: [] as string[],
  labels: [] as string[],
});

const agents = computed(() => store.data?.agents ?? []);
const squads = computed(() => store.data?.squads ?? []);
const projects = computed(() => store.data?.projects ?? []);
const project = computed(() => projects.value.find((item) => item.id === form.projectIds[0]));
const workspaces = computed(() => {
  const all = store.data?.workspaces ?? [];
  if (!form.projectIds.length) return all;
  return all.filter((item) => form.projectIds.includes(item.projectId));
});
const assigneeId = computed(() => {
  if (form.agentId.startsWith("squad:")) {
    const squadId = form.agentId.slice("squad:".length);
    return squads.value.find((item) => item.id === squadId)?.leaderAgentId ?? "";
  }
  return form.agentId.replace(/^agent:/, "");
});
const editingTask = store.data?.tasks.find((item) => item.id === store.taskCreateTaskId) ?? null;
const editingId = editingTask?.id ?? "";
if (editingTask) {
  form.status = editingTask.status;
  const session = store.data?.sessions.find((item) => item.id === editingTask.sessionId);
  form.projectIds = session?.projectIds?.length
    ? [...session.projectIds]
    : session?.projectId
      ? [session.projectId]
      : [];
  form.labels = [...(editingTask.labels?.length ? editingTask.labels : readTaskMeta(editingTask.id).labels)];
  form.agentId = session?.targetType === "squad"
    ? `squad:${session.targetId}`
    : `agent:${editingTask.agentId}`;
}
const draftNodes = editingTask ? parseUserPromptNodes(editingTask.description) : [];
const initialNodes: ComposerNode[] = draftNodes.length ? draftNodes : [];
if (editingTask) {
  composerEmpty.value = !draftNodes.some((node) =>
    node.type === "chip" || (node.type === "text" && node.value.replace(/\u00a0/g, " ").trim()),
  );
}
const targetOptions = computed(() =>
  buildChatTargetOptions(
    agents.value,
    squads.value,
    (name) => t("chat.squadLabel", { name }),
    store.data?.runtimes ?? [],
  ),
);
/** 创建入口只给待规划 / 待办；开跑后系统会同步到进行中等后续状态。 */
const CREATE_STATUS_IDS = new Set(["backlog", "todo"]);
const statusOptions = computed(() =>
  TASK_COLUMNS
    .filter((column) => CREATE_STATUS_IDS.has(column.id))
    .map((column) => ({ value: column.id, label: column.label })),
);
const projectOptions = computed(() => projects.value.map((item) => ({ value: item.id, label: item.name })));
const canCreate = computed(() =>
  Boolean(assigneeId.value && !busy.value && (!composerEmpty.value || pastes.value.length)),
);
watch(agents, (list) => {
  if (form.agentId && targetOptions.value.some((item) => item.value === form.agentId)) return;
  const miku = list.find((item) => isMiku(item)) ?? list[0];
  form.agentId = miku ? `agent:${miku.id}` : "";
}, { immediate: true });

function persistCategories(next: RequirementCategoryState) {
  categories.value = next;
  saveRequirementCategories(appStorage, next);
}

function createCategory(name: string) {
  const id = crypto.randomUUID();
  const next = addRequirementCategory(categories.value, name, id);
  if (next === categories.value) return "";
  persistCategories(next);
  return id;
}

function onTagCreate(name: string) {
  const id = createCategory(name);
  if (id) form.labels = [...form.labels, id];
}

function sameIds(left: string[], right: string[]) {
  return left.length === right.length && left.every((id, index) => id === right[index]);
}

function onComposerChange(nodes: ComposerNode[]) {
  composerEmpty.value = !nodes.some((node) =>
    node.type === "chip" || (node.type === "text" && node.value.replace(/\u00a0/g, " ").trim()),
  );
  if (syncingProjectChips) return;
  const ids = requirementIds(nodes);
  if (!sameIds(ids, form.projectIds)) form.projectIds = ids;
}

watch(
  () => [...form.projectIds],
  (ids) => {
    const current = composer.value?.snapshot() ?? [];
    if (sameIds(requirementIds(current), ids)) return;
    syncingProjectChips = true;
    composer.value?.restore(syncRequirementChips(current, ids, projects.value));
    syncingProjectChips = false;
  },
);

function hasInput() {
  return Boolean(
    form.labels.length
    || form.projectIds.length
    || pastes.value.length
    || composer.value?.serialize().empty === false,
  );
}

async function onKey(event: KeyboardEvent) {
  if (!escapeClosesDialog(event)) return;
  if (hasInput() && !(await confirmDialog(t("common.discardUnsavedConfirm"), { type: "warning" }))) return;
  emit("close");
}

function clearPastes() {
  for (const image of pastes.value) URL.revokeObjectURL(image.previewUrl);
  pastes.value = [];
}

onMounted(() => document.addEventListener("keydown", onKey));
onBeforeUnmount(() => {
  document.removeEventListener("keydown", onKey);
  clearPastes();
});

function rememberChip(context: EditorSelectionContext) {
  contexts.value = [...contexts.value, context];
  composer.value?.insertChip(context);
  composer.value?.focus();
  recordComposerRecent("task", {
    path: context.path,
    workspaceId: context.workspaceId,
    isDirectory: context.isDirectory,
  });
}

async function attachFileFromSuggest(file: { workspaceId: string; path: string; isDirectory?: boolean }) {
  if (file.workspaceId) {
    await addWorkspaceChip(file);
    return;
  }
  const name = file.path.split(/[\\/]/).pop() || file.path;
  await addExternalChip({ path: file.path, name, isDirectory: Boolean(file.isDirectory) });
}

async function pasteImages(files: File[]) {
  error.value = "";
  const room = Math.max(0, PASTE_LIMIT - pastes.value.length);
  for (const file of files.slice(0, room)) {
    try {
      if (file.size > PASTE_MAX_BYTES) {
        error.value = t("chat.pasteTooLarge");
        continue;
      }
      const saved = await backend.savePastedAttachment(await fileToBase64(file), file.type || "image/png", file.name || undefined);
      pastes.value.push({ ...saved, previewUrl: URL.createObjectURL(file) });
    } catch (cause) {
      error.value = cause instanceof Error ? cause.message : t("chat.pasteFailed");
    }
  }
}

function removePaste(path: string) {
  const target = pastes.value.find((item) => item.path === path);
  if (target) URL.revokeObjectURL(target.previewUrl);
  pastes.value = pastes.value.filter((item) => item.path !== path);
}

async function addWorkspaceChip(file: { workspaceId: string; path: string; isDirectory?: boolean }) {
  rememberChip(await workspacePathChip(file));
}

async function addExternalChip(entry: OsDroppedEntry) {
  const chip = await externalPathChip(entry, workspaces.value);
  if (!chip) {
    error.value = t("chat.noRefFiles");
    return;
  }
  rememberChip(chip);
}

async function onDropWorkspace(file: WorkspaceFileDragPayload) {
  error.value = "";
  await addWorkspaceChip(file);
}

async function pasteOsFiles(entries: OsDroppedEntry[]) {
  error.value = "";
  let list = entries;
  if (!list.length) {
    const copied = await explorerBackend.readClipboardFiles().catch(() => []);
    list = copied.map((file) => ({
      path: file.path,
      name: file.name || file.path.split(/[\\/]/).pop() || file.path,
      isDirectory: file.isDirectory,
    }));
  }
  if (!list.length) return;
  for (const entry of list) {
    const action = classifyClipboardEntry(entry, workspaces.value);
    if (!action) {
      if (!entry.path && !entry.file) error.value = t("chat.noRefFiles");
      continue;
    }
    if (action.kind === "image") {
      await pasteImages([action.file]);
      continue;
    }
    if (action.kind === "chip") {
      rememberChip(await workspacePathChip(action));
      continue;
    }
    await addExternalChip({ path: action.path, name: action.name, isDirectory: action.kind === "folder" });
  }
}

async function onDropOs(entries: OsDroppedEntry[]) {
  error.value = "";
  if (!entries.length) {
    error.value = t("chat.noRefFiles");
    return;
  }
  const images = entries.flatMap((entry) =>
    entry.file?.type.startsWith("image/") ? [entry.file] : [],
  );
  if (images.length) await pasteImages(images);
  for (const entry of entries) {
    if (entry.file?.type.startsWith("image/")) continue;
    await addExternalChip(entry);
  }
}

async function pickFilesOrFolders() {
  error.value = "";
  const picked = await backend.selectFilesOrFolders(backend.workspacePickDirectory(workspaces.value));
  if (!picked.length) return;
  for (const item of picked) {
    const name = item.path.split(/[\\/]/).pop() || item.path;
    await addExternalChip({ path: item.path, name, isDirectory: item.isDirectory });
  }
}

/** 需求工作台、任务会话、右下角聊天里新建时，挂上来源会话；当前就在某条任务里则记成它的子任务。Alt+C 不记来源。 */
function taskCreateLink() {
  const sessionId = store.activeSessionId?.trim() ?? "";
  const tasks = store.data?.tasks ?? [];
  const routeTaskId = typeof route.params.taskId === "string" ? route.params.taskId : "";
  if (routeTaskId) {
    const current = tasks.find((item) => item.id === routeTaskId);
    return {
      parentTaskId: routeTaskId,
      sourceSessionId: store.taskCreateOmitSource ? null : (current?.sessionId || sessionId || null),
    };
  }
  if (!sessionId || sessionId === "welcome") return { parentTaskId: null, sourceSessionId: null };
  const owning = tasks.find((item) => item.sessionId === sessionId);
  if (owning) {
    return {
      parentTaskId: owning.id,
      sourceSessionId: store.taskCreateOmitSource ? null : sessionId,
    };
  }
  const session = store.data?.sessions.find((item) => item.id === sessionId);
  if (!session || session.id.startsWith("automation-run:")) {
    return { parentTaskId: null, sourceSessionId: null };
  }
  return { parentTaskId: null, sourceSessionId: store.taskCreateOmitSource ? null : sessionId };
}

async function create() {
  if (!canCreate.value) return;
  busy.value = true;
  error.value = "";
  try {
    const nodes = composer.value?.serialize().nodes ?? [];
    const description = formatAgentPrompt(nodes, { workspaces: workspaces.value });
    const attachments = pastes.value.map(({ name, path, mimeType, size }) => ({ name, path, mimeType, size }));
    const titleSeed = description || attachments[0]?.name || "";
    const title = backend.titleFromPrompt(titleSeed);
    if (editingId) {
      await store.updateTask({
        taskId: editingId,
        description,
        status: form.status,
        agentId: assigneeId.value,
      });
      writeTaskMeta(editingId, { labels: [...form.labels] });
      await store.updateTaskMeta({ taskId: editingId, labels: [...form.labels] });
      emit("close");
      return;
    }
    // 有粘贴附件时先建为 backlog，再 send 带附件开跑，避免 todo 创建时无附件先排队。
    const createStatus = attachments.length && form.status === "todo" ? "backlog" : form.status;
    const link = taskCreateLink();
    const task = await store.createTask({
      title,
      description,
      agentId: assigneeId.value,
      projectId: form.projectIds[0] ?? null,
      projectIds: [...form.projectIds],
      status: createStatus,
      sourceSessionId: link.sourceSessionId,
      parentTaskId: link.parentTaskId,
      requestedMode: "auto",
    });
    if (task) {
      writeTaskMeta(task.id, { labels: [...form.labels] });
      await store.updateTaskMeta({ taskId: task.id, labels: [...form.labels] });
      if (attachments.length) {
        store.send(description || title, task.sessionId, attachments, { mode: "auto" });
      }
      if (titleSeed && form.status !== "backlog") void store.nameTaskFromFirstPrompt(task.id, titleSeed, title);
    }
    form.labels = [];
    form.projectIds = [];
    contexts.value = [];
    clearPastes();
    composerEmpty.value = true;
    composer.value?.clear();
    if (!keepOpen.value) emit("close");
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <UiModal :close-on-esc="false" @mousedown.self="emit('close')">
    <form class="task-create-dialog" :class="{ 'is-expanded': expanded }" @submit.prevent="create">
      <header>
        <p>
          <template v-if="project">{{ project.name }} <span>›</span> </template>
          {{ t('tasks.createSubmit') }}
        </p>
        <div>
          <UiTooltip :content="expanded ? t('skills.collapse') : t('skills.expand')"><button type="button" class="task-icon-button" @click="expanded = !expanded">
            <Minimize2 v-if="expanded" :size="15" />
            <Maximize2 v-else :size="15" />
          </button></UiTooltip>
          <UiTooltip :content="t('common.close')"><button type="button" class="task-icon-button" @click="emit('close')"><X :size="16" /></button></UiTooltip>
        </div>
      </header>
      <ChatComposer
        ref="composer"
        embedded
        dictation
        recent-place="task"
        :project-id="form.projectIds[0] ?? null"
        :placeholder="t('tasks.addDescription')"
        :initial-nodes="initialNodes"
        :contexts="contexts"
        :target-options="targetOptions"
        :target-value="form.agentId"
        target-label="Miku"
        target-avatar="M"
        :show-context-usage="false"
        :enter-to-submit="false"
        allow-file-picker
        @change="onComposerChange"
        @target-change="form.agentId = $event"
        @drop-workspace-file="onDropWorkspace"
        @drop-os-files="onDropOs"
        @paste-image="pasteImages"
        @paste-os-files="pasteOsFiles"
        @pick-files-or-folders="pickFilesOrFolders"
        @attach-file-context="attachFileFromSuggest"
      >
        <ComposerPasteImages
          :images="pastes.map((image) => ({ key: image.path, src: image.previewUrl, name: image.name }))"
          removable
          @remove="removePaste"
        />
        <template #tools>
          <div class="task-create-tools">
            <UiSelect v-if="!lockStatus" v-model="form.status" size="sm" :aria-label="t('tasks.field.status')" :options="statusOptions" />
            <TagPicker
              v-model="form.labels"
              :tags="categories.categories"
              :placeholder="t('tasks.tags')"
              @create="onTagCreate"
              @manage="showTagManage = true"
            />
            <UiSelect
              v-model="form.projectIds"
              multiple
              searchable
              :page-size="5"
              clearable
              size="sm"
              :aria-label="t('tasks.linkProject')"
              :placeholder="t('tasks.linkProject')"
              :options="projectOptions"
            />
          </div>
        </template>
        <template #actions>
          <UiButton
            type="button"
            size="icon"
            variant="ghost"
            data-composer-attach
            :tip="t('chat.addContext')"
            @click="composer?.openAttachMenu('file')"
          >
            <Plus :size="16" />
          </UiButton>
          <label v-if="!editingId" class="task-create-keep">
            <input v-model="keepOpen" class="ui-checkbox" type="checkbox" />
            {{ t('tasks.keepOpen') }}
          </label>
          <UiButton variant="primary" type="submit" :disabled="!canCreate">{{ editingId ? t('common.save') : t('tasks.createSubmit') }}</UiButton>
        </template>
      </ChatComposer>
      <p v-if="error" class="task-create-error">{{ error }}</p>
    </form>
    <TagManageDialog
      v-if="showTagManage"
      :tags="categories.categories"
      @close="showTagManage = false"
      @create="createCategory"
      @rename="(id, name) => persistCategories(renameRequirementCategory(categories, id, name))"
      @recolor="(id, color) => persistCategories(recolorRequirementCategory(categories, id, color))"
      @remove="(id) => {
        persistCategories(removeRequirementCategory(categories, id));
        form.labels = form.labels.filter((item) => item !== id);
      }"
    />
  </UiModal>
</template>
