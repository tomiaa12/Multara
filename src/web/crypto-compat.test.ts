import { describe, expect, it } from "vitest";
import { installCryptoCompat, randomUuidV4 } from "./crypto-compat";

const UUID_V4 = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;

function fakeCrypto(randomUUID?: () => string) {
  return {
    getRandomValues: <T extends ArrayBufferView | null>(array: T) => globalThis.crypto.getRandomValues(array as Uint8Array) as T,
    ...(randomUUID ? { randomUUID } : {}),
  } as unknown as Crypto;
}

describe("crypto-compat", () => {
  it("生成符合 v4 格式的 UUID", () => {
    for (let i = 0; i < 50; i += 1) expect(randomUuidV4(globalThis.crypto)).toMatch(UUID_V4);
  });

  it("缺少 randomUUID 时补上", () => {
    const target = { crypto: fakeCrypto() };
    installCryptoCompat(target);
    expect(target.crypto.randomUUID()).toMatch(UUID_V4);
  });

  it("已有原生实现时不覆盖", () => {
    const native = () => "native";
    const target = { crypto: fakeCrypto(native) };
    installCryptoCompat(target);
    expect(target.crypto.randomUUID).toBe(native);
  });

  it("没有 crypto 时不报错", () => {
    expect(() => installCryptoCompat({})).not.toThrow();
  });
});
