import type * as Monaco from "monaco-editor";

const FIND_WIDGET_SELECTOR = ".find-widget";
const TOP_BAND_PX = 48;
const OVERLAY_RIGHT_PX = 18;
const FIND_GAP_PX = 8;
const MIN_OVERLAY_PX = 160;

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
 * 查找条停在 VS Code 的右上角。打开时把「保留全部」那一排让到它左侧，
 * 不改查找条自己的 top/right，避免和 Monaco 每帧布局抢位置、把横向滚动条顶出来。
 */
function layoutFindReserve(editor: Monaco.editor.IStandaloneCodeEditor) {
  const container = editor.getContainerDomNode();
  const chromeHost = container?.closest<HTMLElement>(".editor-main") ?? container;
  if (!chromeHost) return;
  const widget = findWidget(editor);
  const visible = !!widget && widget.classList.contains("visible") && isVisibleChrome(widget);
  if (!visible || !widget) {
    if (chromeHost.style.getPropertyValue("--editor-find-reserve")) {
      chromeHost.style.removeProperty("--editor-find-reserve");
    }
    return;
  }
  const hostRect = chromeHost.getBoundingClientRect();
  const findRect = widget.getBoundingClientRect();
  const sameBand = findRect.bottom > hostRect.top && findRect.top < hostRect.top + TOP_BAND_PX;
  const overlapsRight = findRect.left < hostRect.right - OVERLAY_RIGHT_PX && findRect.right > hostRect.left;
  let reserve = 0;
  if (sameBand && overlapsRight) {
    reserve = Math.max(0, hostRect.right - findRect.left + FIND_GAP_PX - OVERLAY_RIGHT_PX);
    reserve = Math.min(reserve, Math.max(0, hostRect.width - MIN_OVERLAY_PX));
  }
  const next = reserve > 0 ? `${Math.ceil(reserve)}px` : "";
  const current = chromeHost.style.getPropertyValue("--editor-find-reserve");
  if (current === next) return;
  if (next) chromeHost.style.setProperty("--editor-find-reserve", next);
  else chromeHost.style.removeProperty("--editor-find-reserve");
}

export function bindMonacoEditorChrome(editor: Monaco.editor.IStandaloneCodeEditor): { dispose: () => void } {
  const domNode = editor.getDomNode();
  let frame = 0;
  const schedule = () => {
    if (frame) return;
    frame = requestAnimationFrame(() => {
      frame = 0;
      layoutFindReserve(editor);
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
  const layoutSub = editor.onDidLayoutChange(schedule);
  schedule();
  return {
    dispose: () => {
      if (frame) cancelAnimationFrame(frame);
      layoutSub.dispose();
      observer?.disconnect();
      resize?.disconnect();
      chromeHost?.style.removeProperty("--editor-find-reserve");
    },
  };
}
