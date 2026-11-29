export const SESSION_PATH = "/__multara/session";
export const PAIR_PATH = "/__multara/pair";
export const LOGOUT_PATH = "/__multara/logout";
/** 与主机 `pairing::CONFIRM_TIMEOUT` 一致 */
export const PAIR_CONFIRM_TIMEOUT_MS = 2 * 60 * 1000;
/** 与主机 `pairing::CODE_LEN` / 字母表一致 */
export const PAIR_CODE_LENGTH = 8;
export const DEVICE_NAME_MAX = 64;

const HTTP_TOO_MANY_REQUESTS = 429;

export type WebSession = {
  paired: boolean;
  hostName: string;
  https: boolean;
  fingerprint?: string;
};

export type PairFailure = "invalidCode" | "locked" | "rejected" | "timeout" | "busy" | "network" | "failed";
export type PairResult = { ok: true } | { ok: false; reason: PairFailure; message?: string };

/** 主机 403 / 429 响应体 `{ ok: false, reason }` 的取值（`remote/web/pair.rs`） */
const PAIR_FAILURES: Record<string, PairFailure> = {
  bad_code: "invalidCode",
  locked: "locked",
  rejected: "rejected",
  timeout: "timeout",
  busy: "busy",
};

export async function fetchSession(): Promise<WebSession> {
  const response = await fetch(SESSION_PATH, { credentials: "same-origin", cache: "no-store" });
  const body = (await response.json().catch(() => null)) as Partial<WebSession> | null;
  return {
    paired: body?.paired === true,
    hostName: typeof body?.hostName === "string" ? body.hostName : "",
    https: body?.https === true,
    fingerprint: typeof body?.fingerprint === "string" ? body.fingerprint : undefined,
  };
}

/** 配对码只含大写字母与数字，去掉用户输入的空格与连字符 */
export function normalizePairCode(raw: string) {
  return raw.toUpperCase().replace(/[^0-9A-Z]/g, "").slice(0, PAIR_CODE_LENGTH);
}

export async function requestPairing(code: string, deviceName: string, signal?: AbortSignal): Promise<PairResult> {
  let response: Response;
  try {
    response = await fetch(PAIR_PATH, {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ code: normalizePairCode(code), deviceName: deviceName.trim().slice(0, DEVICE_NAME_MAX) }),
      signal,
    });
  } catch (error) {
    if (signal?.aborted) throw error;
    return { ok: false, reason: "network" };
  }
  if (response.ok) return { ok: true };
  const body = (await response.json().catch(() => null)) as { reason?: unknown; message?: unknown } | null;
  const known = PAIR_FAILURES[String(body?.reason ?? "")];
  if (known) return { ok: false, reason: known };
  if (response.status === HTTP_TOO_MANY_REQUESTS) return { ok: false, reason: "locked" };
  return { ok: false, reason: "failed", message: String(body?.message ?? response.statusText ?? response.status) };
}

export function logout() {
  return fetch(LOGOUT_PATH, {
    method: "POST",
    credentials: "same-origin",
    headers: { "Content-Type": "application/json" },
    body: "{}",
  });
}
