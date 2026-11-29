<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { registerDiffBreadcrumbs } from "../../editor/diff-breadcrumbs";
import { pauseEditorLayoutWhileResizing } from "../../editor/layout-pause";
import { monacoReadOnlyMessage } from "../../editor/monaco-nls";
import { monacoOverflowWidgetsRoot } from "../../editor/monaco-overflow-widgets";
import { settleDiffEditor } from "../../editor/monaco-settle";
import { applyMonacoTheme } from "../../editor/monaco-workspace";
import { languageFromFilePath } from "../../monaco-language";
import { monaco, monacoLanguageId } from "../../monaco";
import { MEDIUM_MIN_WIDTH } from "../../ui/viewport";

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
  }>(),
  { autoHeight: false },
);

const host = ref<HTMLElement | null>(null);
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

function dispose() {
  stopLayoutPause?.();
  stopLayoutPause = null;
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
  host.value.style.visibility = "hidden";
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
  host.value.style.visibility = "";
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
</script>

<template>
  <p v-if="binary" class="git-diff-binary">二进制文件，无法比较内容。</p>
  <div
    v-else
    ref="host"
    class="monaco-host git-diff-editor"
    :class="{ 'is-diff-pending': !ready }"
  />
</template>
