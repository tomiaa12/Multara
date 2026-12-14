<script setup lang="ts">
import { computed, nextTick, onUnmounted, ref, shallowRef, watch } from "vue";
import { loader, VueMonacoEditor } from "@guolao/vue-monaco-editor";
import type * as MonacoNS from "monaco-editor";
import { monaco, monacoLanguageId } from "../../monaco";
import { bindMonacoEditorChrome } from "../../editor/monaco-editor-chrome";
import { monacoOverflowWidgetsRoot } from "../../editor/monaco-overflow-widgets";
import { monacoReadOnlyMessage } from "../../editor/monaco-nls";
import { pauseEditorLayoutWhileResizing } from "../../editor/layout-pause";
import { settleMonacoEditor } from "../../editor/monaco-settle";
import { applyMonacoTheme, currentDocumentTheme, monacoThemeName } from "../../editor/monaco-workspace";
import { DiffOverlayManager, groupAnchorLine, groupConsecutiveChunks } from "./DiffOverlayManager";
import { MergeConflictEditor } from "./merge-conflict-editor";
import { GitBlame, type BlameWorkbenchAction } from "./git-blame-editor";
import { GitGutter } from "./git-gutter";
import type { ScmOpenChangesPayload } from "./scm-groups";
import { gitBaselineText } from "./git-gutter-marks";
import { monacoZoomOptions } from "./monaco-zoom";
import { useDiffStore } from "../../stores/diff";
import { useEditorStatusStore } from "../../stores/editor-status";
import * as backend from "../../services/backend";

loader.config({ monaco });

const props = withDefaults(defineProps<{
  filePath: string;
  workspaceId: string;
  content: string;
  language?: string;
  readOnly?: boolean;
  theme?: string;
  tabSize?: number;
  insertSpaces?: boolean;
  stickyScroll?: boolean;
  /** Monaco `wordWrap`：开则 `on`，关则 `off`。 */
  wordWrap?: boolean;
  gitEpoch?: number;
  writing?: boolean;
  /** 关掉后不挂 diff、行号装饰和 blame。Skill 这类不在工作区里的文件用。 */
  git?: boolean;
}>(), {
  git: true,
});

const emit = defineEmits<{
  change: [content: string, fromUser: boolean];
  mount: [editor: MonacoNS.editor.IStandaloneCodeEditor];
  "pending-chunks": [count: number];
  "diff-groups": [count: number];
  "open-changes": [payload: ScmOpenChangesPayload];
  "git-mutate": [];
  "blame-action": [action: BlameWorkbenchAction];
  "compare-conflict": [payload: { current: string; incoming: string }];
}>();

const diffStore = useDiffStore();
const editorStatus = useEditorStatusStore();
const overlayRef = shallowRef<DiffOverlayManager | null>(null);
const gutterRef = shallowRef<GitGutter | null>(null);
const blameRef = shallowRef<GitBlame | null>(null);
const conflictRef = shallowRef<MergeConflictEditor | null>(null);
const editorRef = shallowRef<MonacoNS.editor.IStandaloneCodeEditor | null>(null);
const editorReady = ref(false);
let settleGeneration = 0;
const editorDisposables: Array<{ dispose: () => void }> = [];
let applyingExternal = false;

function replaceEditorValue(editor: MonacoNS.editor.IStandaloneCodeEditor, next: string) {
  if (editor.getValue() === next) return;
  applyingExternal = true;
  // setValue 会把光标和滚动位置重置到文件开头；外部刷新（磁盘变化、AI 写文件）后要原地保留。
  const viewState = editor.saveViewState();
  try {
    editor.setValue(next);
    if (viewState) editor.restoreViewState(viewState);
  } finally {
    applyingExternal = false;
  }
}
const isRunning = computed(() => props.writing === true);
const editorOptions = computed(() => {
  const readOnly = Boolean(props.readOnly || props.writing);
  return {
    scrollBeyondLastLine: false,
    lineNumbers: "on" as const,
    lineNumbersMinChars: 3,
    lineDecorationsWidth: 10,
    glyphMargin: false,
    readOnly,
    ...(readOnly ? { readOnlyMessage: monacoReadOnlyMessage() } : {}),
    minimap: { enabled: false },
    automaticLayout: true,
    tabSize: props.tabSize ?? 4,
    insertSpaces: props.insertSpaces ?? true,
    detectIndentation: false,
    dropIntoEditor: { enabled: false },
    stickyScroll: { enabled: props.stickyScroll ?? true },
    wordWrap: props.wordWrap ? "on" : "off",
    fixedOverflowWidgets: true,
    overflowWidgetsDomNode: monacoOverflowWidgetsRoot(),
    ...monacoZoomOptions,
  };
});

function onEditorMount(editor: MonacoNS.editor.IStandaloneCodeEditor) {
  editorDisposables.splice(0).forEach((item) => item.dispose());
  overlayRef.value?.dispose();
  gutterRef.value?.dispose();
  blameRef.value?.dispose();
  conflictRef.value?.dispose();
  overlayRef.value = null;
  gutterRef.value = null;
  blameRef.value = null;
  conflictRef.value = null;
  editorRef.value = editor;
  editorDisposables.push({ dispose: pauseEditorLayoutWhileResizing(editor) });
  editorDisposables.push(bindMonacoEditorChrome(editor));
  const locate = () => ({ workspaceId: props.workspaceId, filePath: props.filePath });
  if (props.git !== false) {
    overlayRef.value = new DiffOverlayManager(
      editor,
      (chunkId) => diffStore.acceptChunk(chunkId, editor.getValue()),
      (chunkId) => diffStore.undoChunk(chunkId, props.workspaceId, props.filePath, editor.getValue()),
      () => isRunning.value,
    );
    gutterRef.value = new GitGutter(
      editor,
      async () => gitBaselineText(await backend.gitHeadFile(props.workspaceId, props.filePath)),
      () => `${props.workspaceId}\0${props.filePath}\0${props.gitEpoch ?? 0}`,
      locate,
      () => emit("git-mutate"),
    );
    blameRef.value = new GitBlame(
      editor,
      locate,
      (label, title) => editorStatus.setBlame(label, title),
      () => String(props.gitEpoch ?? 0),
      (action: BlameWorkbenchAction) => emit("blame-action", action),
    );
    gutterRef.value.schedule(true);
  }
  conflictRef.value = new MergeConflictEditor(
    editor,
    () => Boolean(props.readOnly || props.writing),
    (current, incoming) => emit("compare-conflict", { current, incoming }),
  );

  editorDisposables.push(
    editor.onDidChangeModelContent((event) => {
      if (applyingExternal) return;
      const current = editor.getValue();
      if (current !== props.content) emit("change", current, !event.isFlush);
      scheduleRefreshDiff();
      gutterRef.value?.schedule();
    }),
    editor.onDidChangeModel(() => {
      refreshDiff(editor.getValue());
      gutterRef.value?.schedule(true);
    }),
  );

  refreshDiff(props.content);
  emit("mount", editor);
  const generation = ++settleGeneration;
  const host = editor.getContainerDomNode();
  void (async () => {
    if (host) {
      await settleMonacoEditor(editor, host, () => generation === settleGeneration);
    }
    if (generation !== settleGeneration) return;
    const model = editor.getModel();
    const languageId = monacoLanguageId(props.language ?? "plaintext");
    if (model && languageId !== "plaintext" && model.getLanguageId() !== languageId) {
      monaco.editor.setModelLanguage(model, languageId);
    }
    applyMonacoTheme();
    editor.layout();
    editorReady.value = true;
  })();
}

watch(
  () => props.language,
  (language) => {
    const model = editorRef.value?.getModel();
    if (!model || !language) return;
    const id = monacoLanguageId(language);
    if (model.getLanguageId() !== id) {
      monaco.editor.setModelLanguage(model, id);
    }
  },
);

watch(
  () => [props.tabSize, props.insertSpaces, props.stickyScroll, props.wordWrap, props.theme] as const,
  ([tabSize, insertSpaces, stickyScroll, wordWrap, theme]) => {
    editorRef.value?.updateOptions({
      tabSize: tabSize ?? 4,
      insertSpaces: insertSpaces ?? true,
      stickyScroll: { enabled: stickyScroll ?? true },
      wordWrap: wordWrap ? "on" : "off",
    });
    if (theme) monaco.editor.setTheme(theme);
  },
);

// 按键、store 深监听都会请求刷新 diff；整文件 diff + 重建覆盖层不能每次都同步做。
let diffTimer = 0;
function scheduleRefreshDiff() {
  window.clearTimeout(diffTimer);
  diffTimer = window.setTimeout(() => {
    const editor = editorRef.value;
    if (editor) refreshDiff(editor.getValue());
  }, 150);
}

function refreshDiff(currentContent: string) {
  window.clearTimeout(diffTimer);
  const chunks = diffStore.getChunksForFile(
    props.workspaceId,
    props.filePath,
    currentContent,
  );
  overlayRef.value?.applyChunks(chunks);
  if (overlayRef.value) {
    emit("pending-chunks", chunks.length);
    emit("diff-groups", groupConsecutiveChunks(chunks).length);
  }
}

function revealDiffGroup(index: number) {
  const editor = editorRef.value;
  const groups = groupConsecutiveChunks(overlayRef.value?.pendingChunks() ?? []);
  const group = groups[index];
  if (!editor || !group) return;
  const line = groupAnchorLine(group);
  const model = editor.getModel();
  const clamped = Math.max(1, Math.min(line, model?.getLineCount() ?? line));
  editor.revealLineInCenter(clamped);
  editor.setPosition({ lineNumber: clamped, column: 1 });
}

async function acceptAll() {
  if (isRunning.value) return;
  const content = editorRef.value?.getValue() ?? props.content;
  await diffStore.acceptAllChunks(props.workspaceId, props.filePath, content);
  refreshDiff(editorRef.value?.getValue() ?? content);
}

async function undoAll() {
  if (isRunning.value) return;
  await diffStore.undoAllChunks(props.workspaceId, props.filePath);
}

watch(
  () => [diffStore.chunkStates, diffStore.baselines],
  () => scheduleRefreshDiff(),
  { deep: true },
);

watch(
  () => [props.filePath, props.workspaceId, diffStore.diskEpoch] as const,
  () => {
    const editor = editorRef.value;
    if (editor) replaceEditorValue(editor, props.content);
    refreshDiff(editor?.getValue() ?? props.content);
  },
  { flush: "post" },
);

watch(
  () => [props.filePath, props.workspaceId] as const,
  () => void nextTick(() => editorRef.value?.layout()),
  { flush: "post" },
);

watch(
  () => [props.filePath, props.workspaceId, props.gitEpoch] as const,
  () => {
    gutterRef.value?.schedule(true);
    blameRef.value?.refreshSoon();
  },
);

watch(isRunning, () => {
  const editor = editorRef.value;
  if (editor) refreshDiff(editor.getValue());
});

watch(
  () => [props.readOnly, props.writing] as const,
  ([readOnly, writing]) => {
    editorRef.value?.updateOptions({ readOnly: Boolean(readOnly || writing) });
    conflictRef.value?.refresh();
  },
);

watch(
  () => [
    props.content,
    [...diffStore.snapshots.keys()].join("|"),
    [...diffStore.turnOrder.values()].map((ids) => ids.join("|")).join(";"),
  ],
  () => {
    const editor = editorRef.value;
    refreshDiff(editor?.getValue() ?? props.content);
  },
  { flush: "post" },
);

onUnmounted(() => {
  settleGeneration += 1;
  window.clearTimeout(diffTimer);
  editorDisposables.splice(0).forEach((item) => item.dispose());
  overlayRef.value?.dispose();
  gutterRef.value?.dispose();
  blameRef.value?.dispose();
  conflictRef.value?.dispose();
});

defineExpose({
  getValue: () => editorRef.value?.getValue(),
  getEditor: () => editorRef.value,
  layout: () => editorRef.value?.layout(),
  reveal: (start: number, end?: number, column?: number, endColumn?: number) => {
    const editor = editorRef.value;
    const model = editor?.getModel();
    if (!editor || !model) return;
    const startLine = Math.max(1, Math.min(start, model.getLineCount()));
    const endLine = Math.max(startLine, Math.min(end ?? start, model.getLineCount()));
    const range = column
      ? new monaco.Range(startLine, column, endLine, endColumn ?? column)
      : new monaco.Range(startLine, 1, endLine, model.getLineMaxColumn(endLine));
    editor.revealRangeInCenter(range);
    editor.setSelection(range);
    editor.focus();
  },
  ready: () => Boolean(editorRef.value),
  acceptAll,
  undoAll,
  revealDiffGroup,
});
</script>

<template>
  <div class="monaco-host" :class="{ 'is-editor-pending': !editorReady }">
    <VueMonacoEditor
      class="editor-with-diff"
      :value="content"
      :language="monacoLanguageId(language ?? 'plaintext')"
      :path="`/${workspaceId}/${filePath}`"
      :theme="theme ?? monacoThemeName(currentDocumentTheme())"
      :options="editorOptions"
      width="100%"
      height="100%"
      @mount="onEditorMount"
    />
  </div>
</template>
