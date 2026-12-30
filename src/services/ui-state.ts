import { invoke as tauriInvoke } from "@tauri-apps/api/core";
import { THEME_STORAGE_KEY } from "../theme";
import { useDatabaseStorage } from "../utils/safe-storage";
import { connectDevBackend, invoke } from "./dev-backend";
import { inTauri, isWebClient } from "./runtime-env";

function legacyEntries(): Record<string, string> {
  const entries: Record<string, string> = {};
  try {
    for (let index = 0; index < localStorage.length; index += 1) {
      const key = localStorage.key(index);
      if (!key?.startsWith("multara.") || key === THEME_STORAGE_KEY) continue;
      const value = localStorage.getItem(key);
      if (value !== null) entries[key] = value;
    }
  } catch {
    // 读不到旧值就从空状态开始
  }
  return entries;
}

/** 必须在 App、router 和各个 store 加载之前完成。 */
export async function loadUiState() {
  if (isWebClient()) return;
  // 浏览器开发模式里隐藏的 Tauri 窗口只转发命令，不能和浏览器抢着写界面状态
  if (inTauri() && import.meta.env.MULTARA_BROWSER_DEV === true) return;
  if (!(await connectDevBackend())) return;
  // 界面状态属于本机，连远程主机时也不发往对方
  const call = inTauri() ? tauriInvoke : invoke;
  try {
    const entries = await call<Record<string, string>>("load_ui_state", { legacy: legacyEntries() });
    useDatabaseStorage(entries, (changes) => call("save_ui_state", { changes }));
  } catch (error) {
    console.error("[ui-state] load failed", error);
  }
}
