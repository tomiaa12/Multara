import { readStorage, writeStorage } from "../utils/safe-storage";

/**
 * 网页设备的界面偏好只存在这台浏览器里，不写主机设置。
 * 首次进入主题、语言跟随系统（`system` 由 theme / i18n 按 prefers-color-scheme、navigator.language 解析）。
 */
export const WEB_SETTINGS_KEY = "multara.web.settings";
const SYSTEM = "system";
const DEFAULT_WEB_SETTINGS: Record<string, string> = { theme: SYSTEM, language: SYSTEM };

const SAVE_SETTINGS = "save_settings";
const SYNC_APP_LOCALE = "sync_app_locale";
/** 网页设备在浏览器本地执行、不发往主机的命令 */
export const WEB_LOCAL_COMMANDS = new Set([SAVE_SETTINGS, SYNC_APP_LOCALE]);

let hostSettings: Record<string, string> = {};

function stringEntries(value: unknown): Record<string, string> {
  if (!value || typeof value !== "object" || Array.isArray(value)) return {};
  return Object.fromEntries(Object.entries(value).filter(([, item]) => typeof item === "string")) as Record<string, string>;
}

function readStored(): Record<string, string> {
  try {
    return stringEntries(JSON.parse(readStorage(WEB_SETTINGS_KEY) ?? "{}"));
  } catch {
    return {};
  }
}

export function readWebSettings(): Record<string, string> {
  return { ...DEFAULT_WEB_SETTINGS, ...readStored() };
}

/** bootstrap 拿到主机设置后，用浏览器本地偏好覆盖界面相关项 */
export function mergeBootstrapSettings(host: unknown): Record<string, string> {
  hostSettings = stringEntries(host);
  return { ...hostSettings, ...readWebSettings() };
}

/** 与 `save_settings` 同样返回完整设置：主机设置 + 本地偏好 */
export function saveWebSettings(patch: unknown): Record<string, string> {
  writeStorage(WEB_SETTINGS_KEY, JSON.stringify({ ...readStored(), ...stringEntries(patch) }));
  return { ...hostSettings, ...readWebSettings() };
}

export function runWebLocalCommand<T>(cmd: string, args?: Record<string, unknown>): T {
  if (cmd === SAVE_SETTINGS) return saveWebSettings(args?.settings) as T;
  return String(args?.locale ?? "") as T;
}
