<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import type { DiffHunk } from "../../domain/diff";
import { registerDiffBreadcrumbs } from "../../editor/diff-breadcrumbs";
import { pauseEditorLayoutWhileResizing } from "../../editor/layout-pause";
import { monacoReadOnlyMessage } from "../../editor/monaco-nls";
import { monacoOverflowWidgetsRoot } from "../../editor/monaco-overflow-widgets";
import { settleDiffEditor } from "../../editor/monaco-settle";
import { applyMonacoTheme } from "../../editor/monaco-workspace";
import { t } from "../../i18n";
import { languageFromFilePath } from "../../monaco-language";
import { monaco, monacoLanguageId } from "../../monaco";
import { MEDIUM_MIN_WIDTH } from "../../ui/viewport";
import Codicon from "../ui/Codicon.vue";
import { hunkFromLineChange } from "./diff-hunk-actions";

const props = withDefaults(
  defineProps<{
    diffId: string;
    original: string;
    modified: string;
    language: string;
    theme: string;
    binary: boolean;
    /** 真实文件路径：写入 model URI，便于按扩展名加载与编辑器一致的语法高亮 */
    filePath?: string;
    /** MultiDiff：按内容高度撑开，随外层纵向滚动 */
    autoHeight?: boolean;
    /**
     * worktree：每个块上暂存和还原，和 VS Code diff 槽一致，不弹窗。
     * merge：整文件暂存，走删除冲突 / 仍含冲突的弹窗。
     */
    actions?: "none" | "worktree" | "merge";
    stageHunk?: (hunk: DiffHunk) => void | Promise<void>;
    revertHunk?: (hunk: DiffHunk) => void | Promise<void>;
    stageFile?: () => void | Promise<void>;
  }>(),
  { autoHeight: false, actions: "none" },
);

const shell = ref<HTMLElement | null>(null);
const host = ref<HTMLElement | null>(null);

type GutterItem = {
  key: string;
  top: number;
  left: number;
  hunk: DiffHunk;
  inline: boolean;
};

const gutterItems = ref<GutterItem[]>([]);
const gutterBusy = ref(false);
let gutterDisposable: { dispose: () => void } | null = null;
/** 字宽和折叠区都算完再露出，避免先叠成一行，或先看到全文再收起 */
const ready = ref(false);
let editor: monaco.editor.IStandaloneDiffEditor | null = null;
let originalModel: monaco.editor.ITextModel | null = null;
let modifiedModel: monaco.editor.ITextModel | null = null;
let sizeDisposable: { dispose: () => void } | null = null;
let mountGeneration = 0;

/** 编辑器宽度不到中等级别下限就改用行内 Diff，与 viewport.ts 同源 */
const SIDE_BY_SIDE_BREAKPOINT = MEDIUM_MIN_WIDTH;
const AUTO_HEIGHT_MIN = 80;

function nextFrame() {
  return new Promise<void>((resolve) => {
    requestAnimationFrame(() => requestAnimationFrame(() => resolve()));
  });
}

let stopLayoutPause: (() => void) | null = null;

function disposeGutter() {
  gutterDisposable?.dispose();
  gutterDisposable = null;
  gutterItems.value = [];
}

function syncGutter() {
  const surface = host.value;
  const frame = shell.value;
  if (!editor || !surface || !frame || props.actions === "none" || !originalModel || !modifiedModel) {
    gutterItems.value = [];
    return;
  }
  const changes = editor.getLineChanges();
  if (!changes?.length) {
    gutterItems.value = [];
    return;
  }
  const modified = editor.getModifiedEditor();
  const modDom = modified.getDomNode();
  if (!modDom) return;
  const frameRect = frame.getBoundingClientRect();
  const editorRect = modDom.getBoundingClientRect();
  const lineHeight = modified.getOption(monaco.editor.EditorOption.lineHeight);
  const scroll = modified.getScrollTop();
  const inline = surface.clientWidth < SIDE_BY_SIDE_BREAKPOINT;
  const left = editorRect.left - frameRect.left > 40
    ? editorRect.left - frameRect.left - 22
    : editorRect.left - frameRect.left + modified.getLayoutInfo().contentLeft - 24;
  const originalLines = originalModel.getLinesContent();
  const modifiedLines = modifiedModel.getLinesContent();
  gutterItems.value = changes.flatMap((change, index) => {
    const line = change.modifiedEndLineNumber === 0
      ? Math.max(1, change.modifiedStartLineNumber)
      : change.modifiedStartLineNumber;
    let top = editorRect.top - frameRect.top + modified.getTopForLineNumber(line) - scroll;
    if (change.modifiedEndLineNumber === 0) top -= lineHeight;
    if (top < -lineHeight || top > frameRect.height) return [];
    return [{
      key: `${index}:${change.originalStartLineNumber}:${change.modifiedStartLineNumber}`,
      top: Math.max(0, top),
      left: Math.max(0, left),
      hunk: hunkFromLineChange(change, originalLines, modifiedLines),
      inline,
    }];
  });
}

function bindGutter() {
  disposeGutter();
  if (!editor || props.actions === "none") return;
  const modified = editor.getModifiedEditor();
  const original = editor.getOriginalEditor();
  const listeners = [
    editor.onDidUpdateDiff(() => syncGutter()),
    modified.onDidScrollChange(() => syncGutter()),
    original.onDidScrollChange(() => syncGutter()),
    modified.onDidLayoutChange(() => syncGutter()),
  ];
  gutterDisposable = {
    dispose() {
      for (const listener of listeners) listener.dispose();
    },
  };
  syncGutter();
}

async function runGutter(action: () => void | Promise<void>) {
  if (gutterBusy.value) return;
  gutterBusy.value = true;
  try {
    await action();
  } finally {
    gutterBusy.value = false;
  }
}

function dispose() {
  stopLayoutPause?.();
  stopLayoutPause = null;
  disposeGutter();
  sizeDisposable?.dispose();
  sizeDisposable = null;
  editor?.dispose();
  originalModel?.dispose();
  modifiedModel?.dispose();
  editor = null;
  originalModel = null;
  modifiedModel = null;
}

function syncAutoHeight() {
  if (!props.autoHeight || !editor || !host.value) return;
  const height = Math.max(
    editor.getOriginalEditor().getContentHeight(),
    editor.getModifiedEditor().getContentHeight(),
    AUTO_HEIGHT_MIN,
  );
  host.value.style.height = `${height}px`;
  if (shell.value) shell.value.style.height = `${height}px`;
  editor.layout();
}

function modelUri(side: "original" | "modified") {
  const file = (props.filePath || "file.txt").replace(/^\/+/, "");
  return monaco.Uri.from({
    scheme: "scm-diff",
    path: `/${side}/${props.diffId}/${file}`,
  });
}

function applyModelLanguage(language: string) {
  if (originalModel && originalModel.getLanguageId() !== language) {
    monaco.editor.setModelLanguage(originalModel, language);
  }
  if (modifiedModel && modifiedModel.getLanguageId() !== language) {
    monaco.editor.setModelLanguage(modifiedModel, language);
  }
}

function resolveLanguage() {
  const fromProp = props.language?.trim();
  const candidate = fromProp && fromProp !== "plaintext"
    ? fromProp
    : languageFromFilePath(props.filePath || "");
  return monacoLanguageId(candidate);
}

async function mount() {
  if (!host.value || props.binary) return;
  const generation = ++mountGeneration;
  ready.value = false;
  registerDiffBreadcrumbs();
  const originalUri = modelUri("original");
  const modifiedUri = modelUri("modified");
  monaco.editor.getModel(originalUri)?.dispose();
  monaco.editor.getModel(modifiedUri)?.dispose();
  const language = resolveLanguage();
  originalModel = monaco.editor.createModel(props.original, language, originalUri);
  modifiedModel = monaco.editor.createModel(props.modified, language, modifiedUri);
  applyMonacoTheme();
  if (shell.value) shell.value.style.visibility = "hidden";
  editor = monaco.editor.createDiffEditor(host.value, {
    readOnly: true,
    readOnlyMessage: monacoReadOnlyMessage(),
    originalEditable: false,
    automaticLayout: true,
    renderSideBySide: true,
    useInlineViewWhenSpaceIsLimited: true,
    renderSideBySideInlineBreakpoint: SIDE_BY_SIDE_BREAKPOINT,
    enableSplitViewResizing: true,
    renderMarginRevertIcon: false,
    renderGutterMenu: false,
    renderIndicators: true,
    // MultiDiff 外层滚动：隐藏编辑器滚动条并放行滚轮
    renderOverviewRuler: !props.autoHeight,
    ignoreTrimWhitespace: true,
    hideUnchangedRegions: {
      enabled: true,
      contextLineCount: 3,
      minimumLineCount: 3,
      revealLineCount: 20,
    },
    theme: props.theme,
    fontSize: 13,
    minimap: { enabled: false },
    scrollBeyondLastLine: false,
    ...(props.autoHeight
      ? {
          scrollbar: {
            vertical: "hidden" as const,
            horizontal: "hidden" as const,
            handleMouseWheel: false,
            alwaysConsumeMouseWheel: false,
            useShadows: false,
          },
        }
      : {}),
    // DiffEditor 强制 fixed tip；挂到 body 避开 .vs-scroll 的 transform 包含块
    overflowWidgetsDomNode: monacoOverflowWidgetsRoot(),
  });
  // 与普通编辑器对齐：开启语义高亮（语言支持时才生效）
  const semantic = { "semanticHighlighting.enabled": true as const };
  editor.getOriginalEditor().updateOptions(semantic);
  editor.getModifiedEditor().updateOptions(semantic);
  stopLayoutPause?.();
  stopLayoutPause = pauseEditorLayoutWhileResizing(editor);
  monaco.editor.setTheme(props.theme);
  applyModelLanguage(language);
  if (props.autoHeight) {
    // 先算 diff/折叠区，再 setModel，避免先全文再折叠
    const viewModel = editor.createViewModel({
      original: originalModel,
      modified: modifiedModel,
    });
    try {
      await viewModel.waitForDiff();
    } catch {
      viewModel.dispose();
      return;
    }
    if (generation !== mountGeneration) {
      viewModel.dispose();
      return;
    }
    editor.setModel(viewModel);
    await nextFrame();
    if (generation !== mountGeneration) return;
    const original = editor.getOriginalEditor();
    const modified = editor.getModifiedEditor();
    const originalDisposable = original.onDidContentSizeChange(syncAutoHeight);
    const modifiedDisposable = modified.onDidContentSizeChange(syncAutoHeight);
    sizeDisposable = {
      dispose() {
        originalDisposable.dispose();
        modifiedDisposable.dispose();
      },
    };
    await nextTick();
    if (generation !== mountGeneration || !host.value) return;
  } else {
    // 和多文件 diff 一样：diff 和折叠区算完再挂上，避免先看到全文再收起
    const viewModel = editor.createViewModel({
      original: originalModel,
      modified: modifiedModel,
    });
    try {
      await viewModel.waitForDiff();
    } catch {
      viewModel.dispose();
      return;
    }
    if (generation !== mountGeneration) {
      viewModel.dispose();
      return;
    }
    editor.setModel(viewModel);
    await nextFrame();
    if (generation !== mountGeneration || !host.value) return;
  }
  await settleDiffEditor(editor, host.value, () => generation === mountGeneration);
  if (generation !== mountGeneration || !host.value) return;
  applyModelLanguage(language);
  monaco.editor.setTheme(props.theme);
  if (props.autoHeight) syncAutoHeight();
  ready.value = true;
  if (shell.value) shell.value.style.visibility = "";
  bindGutter();
  if (props.autoHeight) {
    await nextTick();
    syncAutoHeight();
  }
}

onMounted(() => {
  void mount();
});
onBeforeUnmount(() => {
  mountGeneration += 1;
  dispose();
});

watch(
  () => [props.diffId, props.original, props.modified, props.language, props.binary, props.filePath],
  () => {
    dispose();
    void mount();
  },
);

watch(
  () => props.theme,
  (theme) => monaco.editor.setTheme(theme),
);

watch(
  () => props.actions,
  () => bindGutter(),
);
</script>

<template>
  <p v-if="binary" class="git-diff-binary">二进制文件，无法比较内容。</p>
  <div
    v-else
    ref="shell"
    class="monaco-host git-diff-editor"
    :class="{ 'is-diff-pending': !ready }"
  >
    <div ref="host" class="git-diff-editor-surface" />
    <div v-if="actions !== 'none' && ready" class="diff-hunk-gutter">
      <div
        v-for="item in gutterItems"
        :key="item.key"
        class="diff-hunk-gutter-item"
        :style="{ top: `${item.top}px`, left: `${item.left}px` }"
      >
        <button
          v-if="actions === 'worktree'"
          type="button"
          class="dirty-diff-peek-action"
          :title="t('monaco.diff.revertChange')"
          :disabled="gutterBusy"
          @mousedown.prevent
          @click="runGutter(() => props.revertHunk?.(item.hunk))"
        >
          <Codicon :name="item.inline ? 'discard' : 'arrow-right'" :size="16" />
        </button>
        <button
          type="button"
          class="dirty-diff-peek-action"
          :title="t('workbench.gitStage')"
          :disabled="gutterBusy"
          @mousedown.prevent
          @click="runGutter(() => actions === 'merge' ? props.stageFile?.() : props.stageHunk?.(item.hunk))"
        >
          <Codicon name="add" :size="16" />
        </button>
      </div>
    </div>
  </div>
</template>
