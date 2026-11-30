import type * as Monaco from "monaco-editor";

const FIND_WIDGET_SELECTOR = ".find-widget";
const FIND_GAP_PX = 8;

function isVisibleChrome(el: HTMLElement): boolean {
  if (!el.isConnected) return false;
  const style = getComputedStyle(el);
  if (style.display === "none" || style.visibility === "hidden") return false;
  return el.getClientRects().length > 0;
}

function findWidget(editor: Monaco.editor.IStandaloneCodeEditor): HTMLElement | null {
  const host = editor.getDomNode();
  if (!host) return null;
  const inHost = host.querySelector<HTMLElement>(FIND_WIDGET_SELECTOR);
  if (inHost) return inHost;
  return document.querySelector<HTMLElement>(`.monaco-overflow-widgets-root ${FIND_WIDGET_SELECTOR}`);
}

/**
 * 查找条占住编辑器右上角。打开时按它的高度把预览开关、保留 / 撤销整排往下推，
 * 不改查找条自己的位置。
 */
function layoutFindOffset(editor: Monaco.editor.IStandaloneCodeEditor) {
  const container = editor.getContainerDomNode();
  const chromeHost = container?.closest<HTMLElement>(".editor-main") ?? container;
  if (!chromeHost) return;
  const widget = findWidget(editor);
  const visible = !!widget && widget.classList.contains("visible") && isVisibleChrome(widget);
  const height = visible && widget ? Math.ceil(widget.getBoundingClientRect().height) : 0;
  const next = height > 0 ? `${height + FIND_GAP_PX}px` : "";
  const current = chromeHost.style.getPropertyValue("--editor-find-offset");
  if (current === next) return;
  if (next) chromeHost.style.setProperty("--editor-find-offset", next);
  else chromeHost.style.removeProperty("--editor-find-offset");
}

export function bindMonacoEditorChrome(editor: Monaco.editor.IStandaloneCodeEditor): { dispose: () => void } {
  const domNode = editor.getDomNode();
  let frame = 0;
  const schedule = () => {
    if (frame) return;
    frame = requestAnimationFrame(() => {
      frame = 0;
      layoutFindOffset(editor);
    });
  };
  let observer: MutationObserver | null = null;
  if (domNode) {
    observer = new MutationObserver(schedule);
    const watch: MutationObserverInit = {
      subtree: true,
      childList: true,
      attributes: true,
      attributeFilter: ["class"],
    };
    observer.observe(domNode, watch);
    const overflowRoot = document.querySelector(".monaco-overflow-widgets-root");
    if (overflowRoot) observer.observe(overflowRoot, watch);
  }
  const chromeHost = domNode?.closest<HTMLElement>(".editor-main") ?? domNode;
  let resize: ResizeObserver | null = null;
  if (chromeHost) {
    resize = new ResizeObserver(schedule);
    resize.observe(chromeHost);
  }
  let widgetResize: ResizeObserver | null = null;
  const watchWidget = () => {
    const widget = findWidget(editor);
    if (!widgetResize) widgetResize = new ResizeObserver(schedule);
    widgetResize.disconnect();
    if (widget) widgetResize.observe(widget);
  };
  const layoutSub = editor.onDidLayoutChange(() => {
    watchWidget();
    schedule();
  });
  watchWidget();
  schedule();
  return {
    dispose: () => {
      if (frame) cancelAnimationFrame(frame);
      layoutSub.dispose();
      observer?.disconnect();
      resize?.disconnect();
      widgetResize?.disconnect();
      chromeHost?.style.removeProperty("--editor-find-offset");
      chromeHost?.style.removeProperty("--editor-find-reserve");
    },
  };
}
