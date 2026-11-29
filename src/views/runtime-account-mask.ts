import type { RuntimeAccount } from "../services/backend";

const MASK_SHORT_MAX_LEN = 4;
const MASK_HEAD_LEN = 2;
const MASK_TAIL_LEN = 2;
const MASK_ELLIPSIS = "…";

function maskSegment(segment: string): string {
  const len = segment.length;
  if (len <= MASK_SHORT_MAX_LEN) {
    return "*".repeat(len);
  }
  return `${segment.slice(0, MASK_HEAD_LEN)}${MASK_ELLIPSIS}${segment.slice(-MASK_TAIL_LEN)}`;
}

/** 邮箱按 @ 分段；其它长字符串保留首尾；过短则整段打码。 */
export function maskAccountIdentifier(value: string): string {
  const trimmed = value.trim();
  if (!trimmed) {
    return "";
  }
  const at = trimmed.indexOf("@");
  if (at > 0 && at < trimmed.length - 1) {
    const local = trimmed.slice(0, at);
    const domain = trimmed.slice(at + 1);
    return `${maskSegment(local)}@${maskSegment(domain)}`;
  }
  return maskSegment(trimmed);
}

/** 用户自定义名称与底层标识不是同一串时返回名称，否则 null。 */
export function accountPlainCustomName(account: RuntimeAccount): string | null {
  if (!account.name || !account.label) {
    return null;
  }
  if (account.name === account.label) {
    return null;
  }
  return account.name;
}

export function accountIdentifierForMask(account: RuntimeAccount): string | null {
  return account.label ?? account.name;
}

export function accountRemoveConfirmName(
  account: RuntimeAccount,
  unnamed: string,
): string {
  const plain = accountPlainCustomName(account);
  if (plain) {
    return plain;
  }
  const identifier = accountIdentifierForMask(account);
  if (!identifier) {
    return unnamed;
  }
  return maskAccountIdentifier(identifier);
}