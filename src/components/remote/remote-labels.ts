import type { RemoteConnState } from "../../domain/remote";
import { t } from "../../i18n";
import { browserLabel } from "./device-browser";

export function connStateLabel(state?: RemoteConnState | null) {
  return t(`remote.conn.${state ?? "offline"}`);
}

export function permLabel(perm?: string | null) {
  return perm ? t(`remote.perm.${perm}`) : "";
}

export function approvalStatusLabel(status: string) {
  return t(`remote.approvalStatus.${status}`);
}

export function auditOutcomeLabel(outcome: string) {
  return t(`remote.outcome.${outcome}`);
}

export function auditActionLabel(action: string) {
  return t(`remote.action.${action}`);
}

export function deviceKindLabel(kind?: string | null) {
  return t(`remote.kind.${kind ?? "app"}`);
}

/** 「网页设备 · iPhone Safari」；客户端没有浏览器信息，只有类型。 */
export function deviceOriginLabel(kind?: string | null, userAgent?: string | null) {
  return [deviceKindLabel(kind), browserLabel(userAgent)].filter(Boolean).join(" · ");
}

/** 指纹按 4 位一组显示，便于两端人工核对。 */
export function formatFingerprint(fingerprint: string) {
  return fingerprint.match(/.{1,4}/g)?.join(" ") ?? "";
}
