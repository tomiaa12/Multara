import { clearLastProjectsPath } from "../views/dashboard/last-projects-path";
import { flushStorage, readStorage, removeStorage, writeStorage } from "../utils/safe-storage";

const REMOTE_HOST_KEY = "multara.remote-host";

/** 当前界面操作的主机；整页生命周期内不变，切换主机时重载页面，让所有 store 按新主机重新初始化。 */
let currentHostId: string | null | undefined;

export function remoteHostId(): string | null {
  if (currentHostId === undefined) currentHostId = readStorage(REMOTE_HOST_KEY) || null;
  return currentHostId;
}

/** 工作台地址属于上一台主机的需求。切主机后回到需求主页，避免标题只剩一个对不上的 id。 */
export function projectsHomeAfterHostSwitch(path: string): string | null {
  const bare = (path.split("?")[0] || "/").trim();
  if (bare !== "/projects" && bare.startsWith("/projects/")) return "/projects";
  return null;
}

export async function switchHost(hostId: string | null) {
  if (hostId === remoteHostId()) return;
  if (hostId) writeStorage(REMOTE_HOST_KEY, hostId);
  else removeStorage(REMOTE_HOST_KEY);
  clearLastProjectsPath();
  await flushStorage();
  const hash = window.location.hash.replace(/^#/, "");
  const home = projectsHomeAfterHostSwitch(hash);
  if (!home) {
    window.location.reload();
    return;
  }
  const next = new URL(window.location.href);
  next.hash = `#${home}`;
  window.location.replace(next.href);
}
