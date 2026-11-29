import { describe, expect, it } from "vitest";
import type { RemotePairingGroup } from "../../domain/remote";
import { defaultGroupId, isGroupSelectable } from "./pending-source";

const group = (id: string, patch: Partial<RemotePairingGroup> = {}): RemotePairingGroup => ({
  id,
  name: id,
  isDefault: false,
  remoteAdmin: false,
  ...patch,
});

describe("isGroupSelectable", () => {
  it("远程不能选含 remoteAdmin 的角色，本机不受限", () => {
    const admin = group("owner", { remoteAdmin: true });
    expect(isGroupSelectable(admin, true)).toBe(false);
    expect(isGroupSelectable(admin, false)).toBe(true);
    expect(isGroupSelectable(group("viewer"), true)).toBe(true);
  });
});

describe("defaultGroupId", () => {
  const groups = [group("owner", { remoteAdmin: true, isDefault: true }), group("viewer"), group("runner")];

  it("本机选默认角色", () => {
    expect(defaultGroupId(groups, false)).toBe("owner");
  });

  it("远程的默认角色不可选时退到第一个可选角色", () => {
    expect(defaultGroupId(groups, true)).toBe("viewer");
  });

  it("远程的默认角色可选时仍选默认", () => {
    expect(defaultGroupId([group("a"), group("b", { isDefault: true })], true)).toBe("b");
  });

  it("没有可选角色时返回空串", () => {
    expect(defaultGroupId([group("owner", { remoteAdmin: true })], true)).toBe("");
    expect(defaultGroupId([], false)).toBe("");
  });
});
