type Changes = Record<string, string | null>;
type Persist = (changes: Changes) => Promise<unknown>;

let memory: Map<string, string> | null = null;
let persist: Persist | null = null;
let pending = new Map<string, string | null>();
let writing: Promise<void> | null = null;

/** 之后的读写都走这份内存副本，改动按顺序写回数据库。 */
export function useDatabaseStorage(entries: Record<string, string>, save: Persist) {
  memory = new Map(Object.entries(entries));
  persist = save;
  pending = new Map();
}

function queue(key: string, value: string | null) {
  pending.set(key, value);
  void flushStorage();
}

export function flushStorage(): Promise<void> {
  if (writing) return writing;
  if (!pending.size || !persist) return Promise.resolve();
  const save = persist;
  writing = (async () => {
    // 同一轮里的多次写入合成一次
    await Promise.resolve();
    while (pending.size) {
      const batch = pending;
      pending = new Map();
      try {
        await save(Object.fromEntries(batch));
      } catch (error) {
        for (const [key, value] of batch) {
          if (!pending.has(key)) pending.set(key, value);
        }
        console.error("[ui-state] save failed", error);
        break;
      }
    }
    writing = null;
  })();
  return writing;
}

/** 桌面端存 SQLite；网页设备和无后端的预览仍用浏览器 localStorage。 */
export const appStorage = {
  getItem(key: string): string | null {
    return memory ? (memory.get(key) ?? null) : localStorage.getItem(key);
  },
  setItem(key: string, value: string) {
    if (!memory) {
      localStorage.setItem(key, value);
      return;
    }
    const next = String(value);
    if (memory.get(key) === next) return;
    memory.set(key, next);
    queue(key, next);
  },
  removeItem(key: string) {
    if (!memory) {
      localStorage.removeItem(key);
      return;
    }
    if (memory.delete(key)) queue(key, null);
  },
};

export function storageKeys(): string[] {
  if (memory) return [...memory.keys()];
  if (typeof localStorage === "undefined") return [];
  const keys: string[] = [];
  for (let index = 0; index < localStorage.length; index += 1) {
    const key = localStorage.key(index);
    if (key) keys.push(key);
  }
  return keys;
}

// localStorage can throw when storage is blocked or the quota is full; callers treat that as "not persisted".
export function readStorage(key: string): string | null {
  try {
    return appStorage.getItem(key);
  } catch {
    return null;
  }
}

export function writeStorage(key: string, value: string): boolean {
  try {
    appStorage.setItem(key, value);
    return true;
  } catch {
    return false;
  }
}

export function removeStorage(key: string) {
  try {
    appStorage.removeItem(key);
  } catch {
    // ignore
  }
}
