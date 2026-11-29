/** 桌面 Tauri WebView 内 */
export function inTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

type WebClientWindow = Window & { __MULTARA_WEB_CLIENT__?: boolean };

/**
 * 网页设备。安装包里打开的页面，或开发时由网页访问端口注入标记的页面。
 * 直接打开 1420 没有这个标记，仍走开发桥。
 */
export function isWebClient(): boolean {
  if (inTauri()) return false;
  if (import.meta.env.PROD) return true;
  if (typeof window === "undefined") return false;
  return (window as WebClientWindow).__MULTARA_WEB_CLIENT__ === true;
}

/** 能实时收到后端事件：Tauri 事件，或网页设备的 WebSocket（开发态浏览器只有轮询桥） */
export function hasLiveEvents(): boolean {
  return inTauri() || isWebClient();
}
