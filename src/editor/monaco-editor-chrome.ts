import type * as Monaco from "monaco-editor";

const FIND_WIDGET_SELECTOR = ".find-widget";
const FIND_GAP_PX = 8;

function overflowWidgetsRoot(editor: Monaco.editor.IStandaloneCodeEditor): ParentNode | null {
  const withOverflow = editor as Monaco.editor.IStandaloneCodeEditor & {
    getOverflowWidgetsDomNode?: () => HTMLElement | null;
  };
  return withOverflow.getOverflowWidgetsDomNode?.()
    ?? document.querySelector(".monaco-overflow-widgets-root");
}

function findWidget(editor: Monaco.editor.IStandaloneCodeEditor): HTMLElement | null {
  const host = editor.getDomNode();
  const root = overflowWidgetsRoot(editor);
  const widgets = [
    ...(host?.querySelectorAll<HTMLElement>(FIND_WIDGET_SELECTOR) ?? []),
    ...(root?.querySelectorAll<HTMLElement>(FIND_WIDGET_SELECTOR) ?? []),
  ];
  const editorRect = host?.getBoundingClientRect();
  for (const widget of widgets) {
    // 滑入动画把查找条平移到编辑器外面，getClientRects 会是空的，不能拿它判断是否打开。
    if (!widget.classList.contains("visible") || widget.offsetHeight <= 0) continue;
    if (!editorRect) return widget;
    const rect = widget.getBoundingClientRect();
    const box = rect.width > 0 ? rect : { left: editorRect.left, right: editorRect.left + widget.offsetWidth };
    if (box.left < editorRect.right && box.right > editorRect.left) return widget;
  }
  return null;
}

/**
 * 查找条用 translateY 滑入，动画过程中底边还在编辑器外面。
 * 高度不受 transform 影响，打开的当下就能按它把保留 / 撤销整排往下推。
 */
function findPushPx(widget: HTMLElement): number {
  const marginTop = Number.parseFloat(getComputedStyle(widget).marginTop) || 0;
  return Math.ceil(marginTop + widget.offsetHeight + FIND_GAP_PX);
}

function layoutFindOffset(editor: Monaco.editor.IStandaloneCodeEditor): boolean {
  const container = editor.getContainerDomNode();
  const chromeHost = container?.closest<HTMLElement>(".editor-main") ?? container;
  if (!chromeHost) return true;
  const widget = findWidget(editor);
  const visible = !!widget;
  const ready = !visible || (widget?.offsetHeight ?? 0) > 0;
  const bar = chromeHost.querySelector<HTMLElement>(":scope > .chat-editor-overlay-widget");
  let next = "";
  if (visible && widget && ready) {
    const push = findPushPx(widget);
    if (push > 8) next = `${push - 8}px`;
  }
  const current = chromeHost.style.getPropertyValue("--editor-find-offset");
  if (ready && current !== next) {
    if (next) chromeHost.style.setProperty("--editor-find-offset", next);
    else chromeHost.style.removeProperty("--editor-find-offset");
  }
  if (bar && ready) {
    if (next) bar.style.setProperty("top", `calc(8px + ${next})`, "important");
    else bar.style.removeProperty("top");
  }
  return ready;
}

export function bindMonacoEditorChrome(editor: Monaco.editor.IStandaloneCodeEditor): { dispose: () => void } {
  const domNode = editor.getDomNode();
  let frame = 0;
  let followUp = 0;
  let retries = 0;
  const schedule = () => {
    if (frame) return;
    frame = requestAnimationFrame(() => {
      frame = 0;
      const settled = layoutFindOffset(editor);
      watchWidget();
      if (settled) {
        retries = 0;
        return;
      }
      if (retries >= 8) return;
      retries += 1;
      window.clearTimeout(followUp);
      followUp = window.setTimeout(schedule, 220);
    });
  };
  let observer: MutationObserver | null = null;
  const watch: MutationObserverInit = {
    subtree: true,
    childList: true,
    attributes: true,
    attributeFilter: ["class", "style"],
  };
  if (domNode) {
    observer = new MutationObserver(schedule);
    observer.observe(domNode, watch);
    const overflowRoot = overflowWidgetsRoot(editor);
    if (overflowRoot) observer.observe(overflowRoot, watch);
  }
  const chromeHost = domNode?.closest<HTMLElement>(".editor-main") ?? domNode;
  let resize: ResizeObserver | null = null;
  if (chromeHost) {
    resize = new ResizeObserver(schedule);
    resize.observe(chromeHost);
    observer?.observe(chromeHost, { childList: true });
  }
  let widgetResize: ResizeObserver | null = null;
  let watchedWidget: HTMLElement | null = null;
  const onWidgetTransition = () => schedule();
  const watchWidget = () => {
    const widget = findWidget(editor);
    if (widget === watchedWidget) return;
    watchedWidget?.removeEventListener("transitionend", onWidgetTransition);
    watchedWidget = widget;
    if (!widgetResize) widgetResize = new ResizeObserver(schedule);
    widgetResize.disconnect();
    if (!widget) return;
    widgetResize.observe(widget);
    widget.addEventListener("transitionend", onWidgetTransition);
  };
  const layoutSub = editor.onDidLayoutChange(() => {
    watchWidget();
    schedule();
  });
  const modelSub = editor.onDidChangeModel(() => {
    watchWidget();
    schedule();
  });
  watchWidget();
  schedule();
  return {
    dispose: () => {
      if (frame) cancelAnimationFrame(frame);
      window.clearTimeout(followUp);
      watchedWidget?.removeEventListener("transitionend", onWidgetTransition);
      layoutSub.dispose();
      modelSub.dispose();
      observer?.disconnect();
      resize?.disconnect();
      widgetResize?.disconnect();
      const bar = chromeHost?.querySelector<HTMLElement>(":scope > .chat-editor-overlay-widget");
      bar?.style.removeProperty("top");
      chromeHost?.style.removeProperty("--editor-find-offset");
      chromeHost?.style.removeProperty("--editor-find-reserve");
    },
  };
}
