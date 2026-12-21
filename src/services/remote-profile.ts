import { invoke } from "./dev-backend";
import { remoteInvoke } from "./remote-invoke";
import { readStorage, writeStorage } from "../utils/safe-storage";

const KEY = "multara.remote-profile";

export type LocalProfile = { name: string; avatar: string };

function normalizeProfile(profile: Partial<LocalProfile> | null | undefined): LocalProfile {
  return { name: String(profile?.name ?? "").trim(), avatar: String(profile?.avatar ?? "") };
}

function cacheLocalProfile(profile: LocalProfile) {
  const next = normalizeProfile(profile);
  writeStorage(KEY, JSON.stringify(next));
  return next;
}

function profilesEqual(left: LocalProfile, right: LocalProfile) {
  return left.name === right.name && left.avatar === right.avatar;
}

export function loadLocalProfile(): LocalProfile {
  const raw = readStorage(KEY);
  if (!raw) return { name: "", avatar: "" };
  try {
    return normalizeProfile(JSON.parse(raw) as Partial<LocalProfile>);
  } catch {
    return { name: "", avatar: "" };
  }
}

export async function saveLocalProfile(profile: LocalProfile) {
  const next = cacheLocalProfile(profile);
  await invoke("remote_publish_profile", next).catch(() => undefined);
}

/**
 * 开发页（localhost）和生产包的 localStorage 各存一份。
 * 数据库 `remote.host_face` 才是两边共用的本机头像和名称。
 * 库里已有档案时以库为准，并回写这一侧缓存；库是空的才把本侧缓存迁进去。
 */
export async function adoptPublishedProfile(): Promise<LocalProfile> {
  const local = loadLocalProfile();
  const published = await invoke<{ name?: string; avatar?: string } | null>("remote_local_face").catch(() => null);
  const shared = normalizeProfile(published);
  if (shared.name || shared.avatar) {
    if (!profilesEqual(local, shared)) cacheLocalProfile(shared);
    return shared;
  }
  if (local.name || local.avatar) {
    void invoke("remote_publish_profile", local).catch(() => undefined);
  }
  return local;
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
  const profile = await adoptPublishedProfile();
  if (!profile.name) return;
  await remoteInvoke(hostId, "remote.set_profile", { name: profile.name, avatar: profile.avatar });
}
