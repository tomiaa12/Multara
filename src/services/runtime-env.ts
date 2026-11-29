/** 桌面 Tauri WebView 内 */
export function inTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

/** 主机托管的网页设备：生产构建且不在 Tauri 里（开发态浏览器走开发桥，不算） */
export function isWebClient(): boolean {
  return import.meta.env.PROD && !inTauri();
}

/** 能实时收到后端事件：Tauri 事件，或网页设备的 WebSocket（开发态浏览器只有轮询桥） */
export function hasLiveEvents(): boolean {
  return inTauri() || isWebClient();
}
