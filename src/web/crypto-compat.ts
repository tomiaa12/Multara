/**
 * HTTP（非安全上下文）下浏览器不提供 crypto.randomUUID，而 getRandomValues 仍可用。
 * 必须在 main.ts 第一行 import，先于任何会生成 id 的业务模块求值。
 */
const UUID_BYTES = 16;
const VERSION_BYTE = 6;
const VARIANT_BYTE = 8;

export function randomUuidV4(source: Pick<Crypto, "getRandomValues">): `${string}-${string}-${string}-${string}-${string}` {
  const bytes = source.getRandomValues(new Uint8Array(UUID_BYTES));
  bytes[VERSION_BYTE] = (bytes[VERSION_BYTE] & 0x0f) | 0x40;
  bytes[VARIANT_BYTE] = (bytes[VARIANT_BYTE] & 0x3f) | 0x80;
  const hex = Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
}

export function installCryptoCompat(target: { crypto?: Crypto } = globalThis) {
  const crypto = target.crypto;
  if (!crypto?.getRandomValues || typeof crypto.randomUUID === "function") return;
  Object.defineProperty(crypto, "randomUUID", {
    configurable: true,
    writable: true,
    value: () => randomUuidV4(crypto),
  });
}

installCryptoCompat();
