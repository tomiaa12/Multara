import { getCurrentWebview } from "@tauri-apps/api/webview";
import { inTauri } from "../services/runtime-env";
import { readStorage, writeStorage } from "../utils/safe-storage";

const STORAGE_KEY = "multara.window.zoom";
const MIN_WINDOW_ZOOM = -8;
const MAX_WINDOW_ZOOM = 8;

export function clampWindowZoom(level: number) {
  if (!Number.isFinite(level)) return 0;
  return Math.min(MAX_WINDOW_ZOOM, Math.max(MIN_WINDOW_ZOOM, Math.round(level)));
}

/** 与 VS Code 相同：scale = 1.2 ** level，0 为 100%。 */
export function windowZoomFactor(level: number) {
  return 1.2 ** clampWindowZoom(level);
}

function readStoredLevel() {
  return clampWindowZoom(Number(readStorage(STORAGE_KEY)));
}

function relayout() {
  requestAnimationFrame(() => {
    requestAnimationFrame(() => {
      window.dispatchEvent(new Event("resize"));
    });
  });
}

function applyCssZoom(factor: number) {
  document.documentElement.style.setProperty("zoom", factor === 1 ? "" : String(factor));
}

export async function applyWindowZoom(level: number) {
  const next = clampWindowZoom(level);
  const factor = windowZoomFactor(next);
  if (inTauri()) {
    await getCurrentWebview().setZoom(factor);
  } else {
    applyCssZoom(factor);
  }
  writeStorage(STORAGE_KEY, String(next));
  relayout();
  return next;
}

function zoomStep(event: KeyboardEvent): number | "reset" | null {
  if (!(event.ctrlKey || event.metaKey) || event.altKey) return null;
  if (event.code === "Minus" || event.code === "NumpadSubtract") return event.shiftKey ? null : -1;
  if (event.code === "Equal" || event.code === "NumpadAdd") return 1;
  if (event.code === "Digit0" || event.code === "Numpad0") return event.shiftKey ? null : "reset";
  return null;
}

function onZoomKey(event: KeyboardEvent) {
  const step = zoomStep(event);
  if (step === null) return;
  event.preventDefault();
  event.stopPropagation();
  const current = readStoredLevel();
  void applyWindowZoom(step === "reset" ? 0 : current + step);
}

/** 尽早调用：先恢复上次档位，再接住整窗快捷键。桌面用网页视图缩放，浏览器里用页面缩放。 */
export function installWindowZoom() {
  void applyWindowZoom(readStoredLevel());
  window.addEventListener("keydown", onZoomKey, true);
}
