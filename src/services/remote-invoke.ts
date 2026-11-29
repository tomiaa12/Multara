import { invoke as tauriInvoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { reactive } from "vue";
import type { RemoteApproval, RemoteError, RemoteEventEnvelope } from "../domain/remote";
import { showToast } from "../components/ui/toast";
import { t } from "../i18n";

export const REMOTE_EVENT = "remote-event";
const APPROVAL_EVENT = "remote-approval";
const APPROVED = "approved";

/** 发往主机的底层通道：Multara 控制端经本机 Rust（mTLS），网页设备经 WebSocket。失败时 reject 主机返回的 RemoteError。 */
export interface RemoteTransport {
  call<T>(cmd: string, args: Record<string, unknown>, approval?: string): Promise<T>;
  onEvent(name: string, handler: (payload: unknown) => void): () => void;
}

export function tauriTransport(hostId: string): RemoteTransport {
  return {
    call: <T>(cmd: string, args: Record<string, unknown>, approval?: string) =>
      tauriInvoke<T>("remote_invoke", { hostId, cmd, args, approval: approval ?? null }),
    onEvent(name, handler) {
      let done = false;
      let unlisten: (() => void) | undefined;
      void listen<RemoteEventEnvelope>(REMOTE_EVENT, ({ payload }) => {
        if (payload?.hostId === hostId && payload.event === name) handler(payload.payload);
      }).then((stop) => {
        if (done) stop();
        else unlisten = stop;
      });
      return () => {
        done = true;
        unlisten?.();
      };
    },
  };
}

export type ApprovalWait = {
  id: string;
  summary: string;
  expiresAt: string;
  cancel: () => void;
};

/** 正在等主机端审批的操作，全局等待条显示。 */
export const approvalWaits = reactive<ApprovalWait[]>([]);
const toastedPerms = new Set<string>();

export class RemoteCallError extends Error {
  constructor(readonly detail: RemoteError) {
    super(detail.message);
  }
}

function asRemoteError(cause: unknown): RemoteError {
  const value = cause as Partial<RemoteError> | null;
  if (typeof value?.code !== "string") return { code: "internal", message: String(cause) };
  return { code: value.code, message: value.message ?? value.code, perm: value.perm, approvalId: value.approvalId };
}

function call<T>(transport: RemoteTransport, cmd: string, args?: Record<string, unknown>, approval?: string) {
  return transport.call<T>(cmd, args ?? {}, approval)
    .catch((cause: unknown) => {
      throw new RemoteCallError(asRemoteError(cause));
    });
}

const DECISION_MESSAGES: Record<string, string> = {
  rejected: "remote.approval.rejected",
  expired: "remote.approval.expired",
  cancelled: "remote.approval.cancelled",
};

function waitForDecision(transport: RemoteTransport, ticket: RemoteApproval): Promise<string> {
  return new Promise((resolve) => {
    let done = false;
    const timer = window.setTimeout(() => finish("expired"), Math.max(0, Date.parse(ticket.expiresAt) - Date.now()));
    const stop = transport.onEvent(APPROVAL_EVENT, (payload) => {
      const decided = payload as Partial<RemoteApproval> | null;
      if (decided?.id === ticket.id && decided.status !== "pending") finish(decided.status ?? "rejected");
    });
    function finish(status: string) {
      if (done) return;
      done = true;
      window.clearTimeout(timer);
      stop();
      const index = approvalWaits.findIndex((wait) => wait.id === ticket.id);
      if (index >= 0) approvalWaits.splice(index, 1);
      resolve(status);
    }
    approvalWaits.push({ id: ticket.id, summary: ticket.summary, expiresAt: ticket.expiresAt, cancel: () => finish("cancelled") });
  });
}

async function approveAndRetry<T>(transport: RemoteTransport, cmd: string, args?: Record<string, unknown>): Promise<T> {
  const ticket = await call<RemoteApproval>(transport, "remote.request_approval", { cmd, args: args ?? {} });
  const status = await waitForDecision(transport, ticket);
  if (status !== APPROVED) {
    throw new RemoteCallError({ code: `approval_${status}`, message: t(DECISION_MESSAGES[status] ?? DECISION_MESSAGES.rejected) });
  }
  return call<T>(transport, cmd, args, ticket.id);
}

function noteDenied(error: RemoteError) {
  const perm = error.perm ?? error.code;
  if (toastedPerms.has(perm)) return;
  toastedPerms.add(perm);
  showToast(error.message, "warning");
}

/** 发往远程主机（`hostId` 走本机 Rust 转发，或直接给传输通道）；需要审批时自动申请、等待并带票据重试。 */
export async function remoteInvoke<T>(target: string | RemoteTransport, cmd: string, args?: Record<string, unknown>): Promise<T> {
  const transport = typeof target === "string" ? tauriTransport(target) : target;
  try {
    return await call<T>(transport, cmd, args);
  } catch (cause) {
    const error = (cause as RemoteCallError).detail;
    if (error?.code === "approval_required") return approveAndRetry<T>(transport, cmd, args);
    if (error?.code === "forbidden") noteDenied(error);
    throw cause;
  }
}
