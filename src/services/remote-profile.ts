import { invoke } from "./dev-backend";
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
  const next = { name: profile.name.trim(), avatar: profile.avatar };
  writeStorage(KEY, JSON.stringify(next));
  void invoke("remote_publish_profile", next).catch(() => undefined);
}

export function publishLocalProfile() {
  const profile = loadLocalProfile();
  return invoke("remote_publish_profile", profile).catch(() => undefined);
}

/**
 * 开发页和生产包的 localStorage 各存一份。数据库里的已发布头像是两边共用的。
 * 这一侧还没有图片时，用已发布的那张，避免空档案把数据库盖掉。
 */
export async function adoptPublishedProfile(): Promise<LocalProfile> {
  const local = loadLocalProfile();
  if (local.avatar) return local;
  const published = await invoke<{ name?: string; avatar?: string } | null>("remote_local_face").catch(() => null);
  const name = String(published?.name ?? "").trim();
  const avatar = String(published?.avatar ?? "");
  if (!name && !avatar) return local;
  const next = { name: name || local.name, avatar: avatar || local.avatar };
  saveLocalProfile(next);
  return next;
}

export type HostFace = { name: string; avatar: string; revision: string };

const FACES = "multara.remote-host-faces";

function readFaces(): Record<string, HostFace> {
  const raw = readStorage(FACES);
  if (!raw) return {};
  try {
    const parsed = JSON.parse(raw) as Record<string, Partial<HostFace>>;
    return Object.fromEntries(
      Object.entries(parsed).flatMap(([id, face]) => {
        if (!face || typeof face.revision !== "string") return [];
        return [[id, { name: String(face.name ?? ""), avatar: String(face.avatar ?? ""), revision: face.revision }]];
      }),
    );
  } catch {
    return {};
  }
}

export function cachedHostFace(hostId: string): HostFace | null {
  return readFaces()[hostId] ?? null;
}

/** 对方头像没变时主机不回传图片，沿用本地缓存。 */
export async function refreshHostFace(hostId: string): Promise<HostFace | null> {
  const cached = cachedHostFace(hostId);
  const next = await remoteInvoke<{ name?: string; avatar?: string; revision?: string }>(hostId, "remote.host_profile", {
    revision: cached?.revision ?? "",
  });
  const revision = String(next.revision ?? "");
  if (!revision) return cached;
  if (cached && cached.revision === revision) return cached;
  const face: HostFace = {
    name: String(next.name ?? cached?.name ?? ""),
    avatar: next.avatar !== undefined ? String(next.avatar) : (cached?.avatar ?? ""),
    revision,
  };
  const all = readFaces();
  all[hostId] = face;
  writeStorage(FACES, JSON.stringify(all));
  return face;
}

/** 把本机头像和名称交给已连接的主机，只更新设备行，不触碰角色。 */
export async function pushLocalProfile(hostId: string) {
  const profile = loadLocalProfile();
  if (!profile.name) return;
  await remoteInvoke(hostId, "remote.set_profile", { name: profile.name, avatar: profile.avatar });
}
