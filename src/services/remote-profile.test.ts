// @vitest-environment node
import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.hoisted(() => vi.fn());

vi.mock("./dev-backend", () => ({ invoke }));
vi.mock("./remote-invoke", () => ({ remoteInvoke: vi.fn() }));

function stubStorage() {
  const store = new Map<string, string>();
  vi.stubGlobal("localStorage", {
    getItem: (key: string) => store.get(key) ?? null,
    setItem: (key: string, value: string) => store.set(key, value),
    removeItem: (key: string) => store.delete(key),
  });
  return store;
}

describe("adoptPublishedProfile", () => {
  beforeEach(() => {
    vi.resetModules();
    vi.unstubAllGlobals();
    invoke.mockReset();
  });

  it("uses the shared database face even when this origin already has another avatar", async () => {
    const store = stubStorage();
    store.set("multara.remote-profile", JSON.stringify({ name: "开发机", avatar: "data:image/png;base64,dev" }));
    invoke.mockImplementation(async (cmd: string) => {
      if (cmd === "remote_local_face") return { name: "生产机", avatar: "data:image/png;base64,prod" };
      return undefined;
    });

    const { adoptPublishedProfile, loadLocalProfile } = await import("./remote-profile");
    await expect(adoptPublishedProfile()).resolves.toEqual({
      name: "生产机",
      avatar: "data:image/png;base64,prod",
    });
    expect(loadLocalProfile()).toEqual({ name: "生产机", avatar: "data:image/png;base64,prod" });
    expect(invoke).toHaveBeenCalledTimes(1);
    expect(invoke).toHaveBeenCalledWith("remote_local_face");
  });

  it("migrates this origin cache only when the shared face is empty", async () => {
    const store = stubStorage();
    store.set("multara.remote-profile", JSON.stringify({ name: "本机", avatar: "data:image/png;base64,local" }));
    invoke.mockImplementation(async (cmd: string) => {
      if (cmd === "remote_local_face") return null;
      return undefined;
    });

    const { adoptPublishedProfile } = await import("./remote-profile");
    await expect(adoptPublishedProfile()).resolves.toEqual({
      name: "本机",
      avatar: "data:image/png;base64,local",
    });
    expect(invoke).toHaveBeenCalledWith("remote_publish_profile", {
      name: "本机",
      avatar: "data:image/png;base64,local",
    });
  });
});
