/** 桌面 Tauri WebView 内 */
export function inTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

/** 主机托管的网页设备：生产构建且不在 Tauri 里（开发态浏览器走开发桥，不算） */
export function isWebClient(): boolean {
  return import.meta.env.PROD && !inTauri();
}
