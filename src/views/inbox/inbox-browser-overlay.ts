const BLOCKING_SELECTOR = ".modal-backdrop, .ds-backdrop, .ui-sheet-backdrop, .ds-drawer-backdrop, .image-preview-lightbox";
const FLOATING_SELECTOR = [
  "[role='dialog']",
  "[role='alertdialog']",
  "[role='menu']",
  ".context-menu",
  ".ds-select-popover",
  ".quick-pick",
  ".inbox-browser-address-options",
].join(", ");

export type BrowserFrameRect = {
  left: number;
  top: number;
  right: number;
  bottom: number;
};

function isShown(el: Element) {
  if (!(el instanceof HTMLElement) || el.hidden) return false;
  const style = getComputedStyle(el);
  if (style.display === "none" || style.visibility === "hidden") return false;
  const rect = el.getBoundingClientRect();
  return rect.width > 0 && rect.height > 0;
}

function intersects(a: BrowserFrameRect, b: DOMRect) {
  return a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top;
}

/** 主页面上的遮罩或与浏览器区域相交的浮层，都会被原生 WebView 盖住。 */
export function hostOverlayBlocksBrowser(
  frame: BrowserFrameRect | null,
  root: ParentNode = document,
) {
  for (const el of root.querySelectorAll(BLOCKING_SELECTOR)) {
    if (isShown(el)) return true;
  }
  if (!frame) return false;
  for (const el of root.querySelectorAll(FLOATING_SELECTOR)) {
    if (!isShown(el)) continue;
    if (intersects(frame, el.getBoundingClientRect())) return true;
  }
  return false;
}
