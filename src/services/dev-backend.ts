import { invoke as tauriInvoke } from "@tauri-apps/api/core";
import { t } from "../i18n";
import { remoteInvoke } from "./remote-invoke";
import { remoteHostId } from "./remote-target";
import { inTauri, isWebClient } from "./runtime-env";
import { mergeBootstrapSettings, runWebLocalCommand, WEB_LOCAL_COMMANDS } from "./web-settings";
import { webTransport } from "./web-transport";

export { inTauri };

let bridgeLive = false;

/** 远程模式下仍在本机执行：主机与设备管理（remote_*）、本机界面设置。 */
const LOCAL_COMMANDS = new Set(["save_settings", "sync_app_locale"]);

function runsLocally(cmd: string) {
  return cmd.startsWith("remote_") || LOCAL_COMMANDS.has(cmd);
}

/** 数据取自远程主机，界面设置（主题、语言等）仍用本机的。 */
async function invokeRemote<T>(hostId: string, cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (cmd !== "bootstrap") return remoteInvoke<T>(hostId, cmd, args);
  const [remote, local] = await Promise.all([
    remoteInvoke<Record<string, unknown>>(hostId, cmd, args),
    tauriInvoke<Record<string, unknown>>(cmd, args),
  ]);
  return { ...remote, settings: local?.settings } as T;
}

/** 网页设备：数据经 WebSocket 取自主机；界面设置存浏览器本地；本机主机/设备管理（remote_*）没有可执行的本机。 */
async function invokeWeb<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (WEB_LOCAL_COMMANDS.has(cmd)) return runWebLocalCommand<T>(cmd, args);
  if (cmd.startsWith("remote_")) throw new Error(t("web.unavailable"));
  if (cmd !== "bootstrap") return remoteInvoke<T>(webTransport, cmd, args);
  const remote = await remoteInvoke<Record<string, unknown>>(webTransport, cmd, args);
  return { ...remote, settings: mergeBootstrapSettings(remote?.settings) } as T;
}

/** 桌面 WebView、网页设备，或浏览器经 Vite 桥连上同一套 Rust。 */
export function hasBackend(): boolean {
  return inTauri() || bridgeLive || isWebClient();
}

/**
 * 浏览器 DEV：探测隐藏 WebView 里的 invoke worker。
 * `pnpm dev`（MULTARA_BROWSER_DEV）会等 Rust 编完；`pnpm dev:web` 很快回落 preview。
 */
export async function connectDevBackend(timeoutMs?: number): Promise<boolean> {
  if (inTauri() || isWebClient()) return true;
  if (!import.meta.env.DEV || import.meta.env.MODE === "test") return false;
  if ((import.meta.env as ImportMeta["env"] & { MULTARA_MOCK?: boolean }).MULTARA_MOCK === true) return false;
  const expectBridge =
    (import.meta.env as ImportMeta["env"] & { MULTARA_BROWSER_DEV?: boolean }).MULTARA_BROWSER_DEV === true;
  const budget = timeoutMs ?? (expectBridge ? 180_000 : 2_500);
  const started = Date.now();
  while (Date.now() - started < budget) {
    try {
      const response = await fetch("/__multara/health", { cache: "no-store" });
      if (!response.ok) return false;
      const body = (await response.json()) as { worker?: boolean };
      if (body.worker) {
        bridgeLive = true;
        return true;
      }
    } catch {
      // 无 Vite 中间件（单测 / 非 serve）
      return false;
    }
    await new Promise((resolve) => setTimeout(resolve, 250));
  }
  return false;
}

export async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (isWebClient()) return invokeWeb<T>(cmd, args);
  const hostId = remoteHostId();
  if (hostId && inTauri() && !runsLocally(cmd)) return invokeRemote<T>(hostId, cmd, args);
  if (inTauri()) return tauriInvoke<T>(cmd, args);
  if (!bridgeLive) throw new Error(`dev bridge offline: ${cmd}`);
  const response = await fetch("/__multara/invoke", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ cmd, args: args ?? {} }),
  });
  const body = (await response.json().catch(() => ({}))) as {
    ok?: boolean;
    result?: T;
    error?: string;
  };
  if (response.status === 504) {
    throw new Error(body.error || `invoke ${cmd} timed out`);
  }
  if (!response.ok || body.ok === false) {
    throw new Error(body.error || `invoke ${cmd} failed`);
  }
  return body.result as T;
}
