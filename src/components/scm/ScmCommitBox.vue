<script setup lang="ts">
import { computed, nextTick, onMounted, ref, watch } from "vue";
import type { GitRepositoryStatus } from "../../domain/types";
import { t } from "../../i18n";
import Codicon from "../ui/Codicon.vue";
import UiButton from "../ui/UiButton.vue";
import UiTextarea from "../ui/UiTextarea.vue";
import { useRemoteStore } from "../../stores/remote";
import {
  resetCommitMessageCursor,
  scmBusyTitle,
  stepCommitMessage,
  type ScmPrimaryAction,
} from "../workbench/scm-commit-action";

const COMMIT_INPUT_MAX_HEIGHT = 120;

const message = defineModel<string>({ required: true });
const props = defineProps<{
  workspaceId: string;
  repository: GitRepositoryStatus;
  action: ScmPrimaryAction;
  busy: string;
  canCommit: boolean;
  canPrimary: boolean;
  continueMerge?: boolean;
  blockedTip?: string;
}>();
const emit = defineEmits<{
  submit: [];
  menu: [event: MouseEvent];
  generate: [];
  settings: [];
}>();

const remote = useRemoteStore();
const field = ref<{ el: HTMLTextAreaElement | null } | null>(null);
const repoBusy = computed(() => props.busy.endsWith(`:${props.workspaceId}`));
const commitLock = computed(() => remote.lockTip("gitWrite"));
const primaryLock = computed(() => (props.action === "commit" ? commitLock.value : remote.lockTip("gitPush")));

function placeholder() {
  return `消息 (Ctrl+Enter 在 "${props.repository.branch || "HEAD"}" 上提交)`;
}

function primaryLabel() {
  if (props.continueMerge) return t("scm.continueMerge");
  if (props.action === "publish") return "发布分支";
  if (props.action === "sync") return "同步更改";
  return "提交";
}

function primaryTip() {
  if (props.continueMerge && !props.canPrimary && props.blockedTip) return props.blockedTip;
  if (props.continueMerge && props.canPrimary) return t("scm.continueMergeTitle");
  return primaryLock.value || scmBusyTitle(props.busy, [`commit:${props.workspaceId}`, `push:${props.workspaceId}`, `sync:${props.workspaceId}`], primaryLabel());
}

function onKeydown(event: KeyboardEvent) {
  if ((event.metaKey || event.ctrlKey) && event.key === "Enter") {
    event.preventDefault();
    if (primaryLock.value) return;
    emit("submit");
    return;
  }
  if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
  const input = field.value?.el;
  if (!input || event.shiftKey || event.altKey || event.metaKey || event.ctrlKey) return;
  const atStart = input.selectionStart === 0 && input.selectionEnd === 0;
  const atEnd = input.selectionStart === input.value.length && input.selectionEnd === input.value.length;
  if (event.key === "ArrowUp" && !atStart) return;
  if (event.key === "ArrowDown" && !atEnd) return;
  const next = stepCommitMessage(props.workspaceId, event.key === "ArrowUp" ? "older" : "newer");
  if (next == null) return;
  event.preventDefault();
  message.value = next;
}

function syncInputHeight() {
  const input = field.value?.el;
  if (!input) return;
  input.style.height = "auto";
  const next = Math.min(input.scrollHeight, COMMIT_INPUT_MAX_HEIGHT);
  input.style.height = `${next}px`;
  // 未顶满时 hidden，避免 placeholder/单行也冒出滚动条；顶满后可滚但不画条
  input.style.overflowY = input.scrollHeight > COMMIT_INPUT_MAX_HEIGHT ? "auto" : "hidden";
}

function onInput() {
  resetCommitMessageCursor(props.workspaceId);
  syncInputHeight();
}

watch(message, () => void nextTick(syncInputHeight));
onMounted(() => void nextTick(syncInputHeight));
</script>

<template>
  <div class="scm-commit-box">
    <div class="scm-commit-field">
      <UiTextarea
        ref="field"
        v-model="message"
        :placeholder="placeholder()"
        spellcheck="false"
        @keydown="onKeydown"
        @input="onInput"
      />
      <UiButton
        variant="ghost"
        size="icon"
        :tip="scmBusyTitle(busy, `ai:${workspaceId}`, 'AI 生成提交信息')"
        :disabled="Boolean(busy)"
        @click="emit('generate')"
      >
        <Codicon v-if="busy === `ai:${workspaceId}`" name="loading" class="codicon-modifier-spin" />
        <Codicon v-else name="sparkle" />
      </UiButton>
      <UiButton
        variant="ghost"
        size="icon"
        tip="配置提交信息生成规则"
        @click="emit('settings')"
      >
        <Codicon name="gear" />
      </UiButton>
    </div>
    <div class="scm-commit-split">
      <UiButton
        class="scm-commit-go"
        :tip="primaryTip()"
        :disabled="repoBusy || !canPrimary || Boolean(primaryLock)"
        @click="emit('submit')"
      >
        <Codicon v-if="busy.startsWith(`commit:${workspaceId}`) || busy === `push:${workspaceId}` || busy === `sync:${workspaceId}`" name="loading" class="codicon-modifier-spin" />
        <Codicon v-else-if="action === 'sync'" name="sync" />
        <Codicon v-else name="check" />
        {{ primaryLabel() }}
        <template v-if="action === 'sync'">
          <span v-if="repository.ahead > 0" class="scm-sync-count">{{ repository.ahead }}↑</span>
          <span v-if="repository.behind > 0" class="scm-sync-count">{{ repository.behind }}↓</span>
        </template>
      </UiButton>
      <UiButton
        v-if="action === 'commit' && !continueMerge"
        class="scm-commit-more"
        :tip="commitLock || scmBusyTitle(busy, `commit:${workspaceId}`, '更多提交操作')"
        :disabled="repoBusy || !canCommit || Boolean(commitLock)"
        @click="emit('menu', $event)"
      >
        <Codicon name="chevron-down" />
      </UiButton>
    </div>
  </div>
</template>
