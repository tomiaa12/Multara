// @vitest-environment node
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  mergeBootstrapSettings,
  readWebSettings,
  runWebLocalCommand,
  saveWebSettings,
  WEB_LOCAL_COMMANDS,
  WEB_SETTINGS_KEY,
} from "./web-settings";

function stubStorage() {
  const store = new Map<string, string>();
  vi.stubGlobal("localStorage", {
    getItem: (key: string) => store.get(key) ?? null,
    setItem: (key: string, value: string) => store.set(key, value),
    removeItem: (key: string) => store.delete(key),
  });
  return store;
}

describe("web-settings", () => {
  beforeEach(() => {
    vi.unstubAllGlobals();
  });

  it("首次进入主题、语言跟随系统", () => {
    stubStorage();
    expect(readWebSettings()).toEqual({ theme: "system", language: "system" });
  });

  it("bootstrap 用本地偏好覆盖主机设置的界面项", () => {
    const store = stubStorage();
    store.set(WEB_SETTINGS_KEY, JSON.stringify({ theme: "dark" }));
    expect(mergeBootstrapSettings({ theme: "light", defaultAgent: "codex", count: 3 })).toEqual({
      theme: "dark",
      language: "system",
      defaultAgent: "codex",
    });
  });

  it("save_settings 只写浏览器，返回主机设置 + 本地偏好", () => {
    const store = stubStorage();
    mergeBootstrapSettings({ defaultAgent: "codex" });
    const saved = runWebLocalCommand<Record<string, string>>("save_settings", { settings: { language: "en", bad: 1 } });
    expect(saved).toEqual({ defaultAgent: "codex", theme: "system", language: "en" });
    expect(JSON.parse(store.get(WEB_SETTINGS_KEY) ?? "{}")).toEqual({ language: "en" });
    expect(saveWebSettings({ theme: "light" }).theme).toBe("light");
  });

  it("本地存储损坏或不可用时退回默认值", () => {
    const store = stubStorage();
    store.set(WEB_SETTINGS_KEY, "{broken");
    expect(readWebSettings()).toEqual({ theme: "system", language: "system" });
    vi.stubGlobal("localStorage", undefined);
    expect(readWebSettings()).toEqual({ theme: "system", language: "system" });
  });

  it("sync_app_locale 在本地处理", () => {
    expect(WEB_LOCAL_COMMANDS.has("sync_app_locale")).toBe(true);
    expect(runWebLocalCommand("sync_app_locale", { locale: "ja" })).toBe("ja");
  });
});
