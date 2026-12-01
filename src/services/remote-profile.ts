import { remoteInvoke } from "./remote-invoke";
import { readStorage, writeStorage } from "../utils/safe-storage";

const KEY = "multara.remote-profile";

export type LocalProfile = { name: string; avatar: string };

export function loadLocalProfile(): LocalProfile {
  const raw = readStorage(KEY);
  if (!raw) return { name: "", avatar: "" };
  try {
    const parsed = JSON.parse(raw) as Partial<LocalProfile>;
    return { name: String(parsed.name ?? "").trim(), avatar: String(parsed.avatar ?? "") };
  } catch {
    return { name: "", avatar: "" };
  }
}

export function saveLocalProfile(profile: LocalProfile) {
  writeStorage(KEY, JSON.stringify({ name: profile.name.trim(), avatar: profile.avatar }));
}

/** 把本机头像和名称交给已连接的主机，只更新设备行，不触碰角色。 */
export async function pushLocalProfile(hostId: string) {
  const profile = loadLocalProfile();
  if (!profile.name) return;
  await remoteInvoke(hostId, "remote.set_profile", { name: profile.name, avatar: profile.avatar });
}
