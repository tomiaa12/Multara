import type * as Monaco from "monaco-editor";

const FIND_WIDGET_SELECTOR = ".find-widget";
const TOP_CHROME_SELECTORS = [".md-editor-switch", ".chat-editor-overlay-widget", ".editor-zoom-hud"] as const;
const DEFAULT_FIND_INSET_PX = 10;
const FIND_CHROME_GAP_PX = 8;
const FIND_MIN_WIDTH_PX = 200;
const TOP_CHROME_BAND_PX = 48;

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

function layoutFindWidget(editor: Monaco.editor.IStandaloneCodeEditor) {
  const widget = findWidget(editor);
  if (!widget) return;
  const visible = widget.classList.contains("visible");
  if (!visible) {
    widget.style.removeProperty("right");
    widget.style.removeProperty("max-width");
    widget.style.removeProperty("left");
    return;
  }
  const container = editor.getContainerDomNode();
  const chromeHost = container?.closest<HTMLElement>(".editor-main") ?? container;
  if (!chromeHost) return;
  const hostRect = chromeHost.getBoundingClientRect();
  let rightInset = DEFAULT_FIND_INSET_PX;
  for (const selector of TOP_CHROME_SELECTORS) {
    const el = chromeHost.querySelector<HTMLElement>(selector);
    if (!el || !isVisibleChrome(el)) continue;
    const rect = el.getBoundingClientRect();
    if (rect.bottom < hostRect.top + TOP_CHROME_BAND_PX) continue;
    if (rect.left >= hostRect.right) continue;
    const overlap = hostRect.right - rect.left + FIND_CHROME_GAP_PX;
    if (overlap > rightInset) rightInset = overlap;
  }
  const maxWidth = Math.max(FIND_MIN_WIDTH_PX, hostRect.width - rightInset - DEFAULT_FIND_INSET_PX);
  widget.style.left = "auto";
  widget.style.right = `${rightInset}px`;
  widget.style.maxWidth = `${maxWidth}px`;
}

export function bindMonacoEditorChrome(editor: Monaco.editor.IStandaloneCodeEditor): { dispose: () => void } {
  const domNode = editor.getDomNode();
  const layout = () => layoutFindWidget(editor);
  let observer: MutationObserver | null = null;
  if (domNode) {
    observer = new MutationObserver(layout);
    const watch: MutationObserverInit = {
      subtree: true,
      childList: true,
      attributes: true,
      attributeFilter: ["class", "style", "aria-hidden"],
    };
    observer.observe(domNode, watch);
    const overflowRoot = document.querySelector(".monaco-overflow-widgets-root");
    if (overflowRoot) observer.observe(overflowRoot, watch);
  }
  const chromeHost = domNode?.closest<HTMLElement>(".editor-main") ?? domNode;
  let resize: ResizeObserver | null = null;
  if (chromeHost) {
    resize = new ResizeObserver(layout);
    resize.observe(chromeHost);
  }
  const layoutSub = editor.onDidLayoutChange(layout);
  layout();
  return {
    dispose: () => {
      layoutSub.dispose();
      observer?.disconnect();
      resize?.disconnect();
    },
  };
}