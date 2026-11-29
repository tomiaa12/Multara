export const REMOTE_PERMS = [
  "projectRead",
  "projectWrite",
  "projectDelete",
  "fileRead",
  "fileWrite",
  "fileDelete",
  "taskRead",
  "taskCreate",
  "taskManage",
  "agentPlan",
  "agentRun",
  "agentRunDirect",
  "gitRead",
  "gitWrite",
  "gitPush",
  "terminal",
  "remoteAdmin",
] as const;

export type RemotePerm = (typeof REMOTE_PERMS)[number];

/** 申请把某个需求加入分组范围时用的伪权限。 */
export const PROJECT_REQUEST = "project";

export type RemoteError = {
  code: string;
  message: string;
  perm?: string;
  approvalId?: string;
};

export type RemoteHostStatus = {
  enabled: boolean;
  running: boolean;
  port: number;
  addresses: string[];
  networks: RemoteLocalNetwork[];
  allowOther: boolean;
  fingerprint: string;
  fingerprintShort: string;
  error?: string | null;
};

/** 设备类型：Multara 客户端 / 浏览器里的网页设备 */
export type RemoteDeviceKind = "app" | "web";
/** 在线连接的传输：客户端 mTLS，网页设备 HTTP / HTTPS */
export type RemoteTransportKind = "app" | "http" | "https";

export type RemoteWebAddress = {
  address: string;
  cidr: string;
  interface: string;
  /** 有有效配对码时末尾带 `?pair=<code>` */
  url: string;
  qrSvg: string;
};

export type RemoteWebStatus = {
  enabled: boolean;
  running: boolean;
  port: number;
  https: boolean;
  addresses: RemoteWebAddress[];
  /** 仅 HTTPS 时有值 */
  fingerprint: string | null;
  fingerprintShort: string | null;
  error: string | null;
};

export type RemoteLocalNetwork = {
  interface: string;
  address: string;
  cidr: string;
  allowed: boolean;
};

export type RemoteConnectionAttempt = {
  at: string;
  ip: string;
  /** 命中的本机网段；null 表示其他来源 */
  cidr: string | null;
  allowed: boolean;
  device: string | null;
};

export type RemotePairingCode = {
  code: string;
  expiresInSecs: number;
  link: string;
  qrSvg: string;
  fingerprint: string;
};

export type RemotePendingPairing = {
  id: string;
  deviceName: string;
  fingerprint: string;
  fingerprintShort: string;
  address: string;
  kind: RemoteDeviceKind;
  userAgent: string;
  transport?: RemoteTransportKind | null;
  network?: string | null;
};

/** `remote.groups_brief`：远程确认配对时可选的角色；含 remoteAdmin 的角色远程不可选。 */
export type RemotePairingGroup = {
  id: string;
  name: string;
  isDefault: boolean;
  remoteAdmin: boolean;
};

/** 分组可单独开放的只读页面，值与路由路径同名 */
export const REMOTE_PAGES = ["workflows", "automation", "stats"] as const;
export type RemotePage = (typeof REMOTE_PAGES)[number];

/** 主机上的角色：一组权限点加上可访问的范围 */
export type RemoteGroup = {
  id: string;
  name: string;
  perms: RemotePerm[];
  /** 默认的四个角色，不能删除 */
  builtin: boolean;
  allProjects: boolean;
  allAgents: boolean;
  shareInGroup: boolean;
  requireApproval: boolean;
  maxRunning: number;
  isDefault: boolean;
  /** 允许只读查看的主机配置页面 */
  pages: RemotePage[];
  projectIds: string[];
  agentIds: string[];
  deviceCount: number;
};

export type RemoteDevice = {
  id: string;
  name: string;
  ownerNote: string;
  fingerprint: string;
  groupId: string;
  pairedAt: string;
  lastSeenAt?: string | null;
  lastAddress?: string | null;
  kind: RemoteDeviceKind;
  userAgent: string;
  online: boolean;
  /** 仅在线时有值 */
  transport?: RemoteTransportKind | null;
  /** 来源地址所在的已知网段 */
  network?: string | null;
  running: number;
  totalTokens: number;
  costUsd: number;
};

/** 远程只能拒绝，或留给主机本机处理；批准只在本机 */
export type RemoteRequestAction = "reject" | "defer";

export type RemoteRequestStatus = "pending" | "approved" | "rejected" | "cancelled";

export type RemotePermissionRequest = {
  id: string;
  deviceId: string;
  deviceName: string;
  permission: string;
  projectId?: string | null;
  note: string;
  status: RemoteRequestStatus;
  createdAt: string;
  decidedAt?: string | null;
};

export type RemoteApprovalStatus = "pending" | "approved" | "rejected" | "expired" | "used";

export type RemoteApproval = {
  id: string;
  deviceId: string;
  deviceName: string;
  cmd: string;
  argsHash: string;
  summary: string;
  status: RemoteApprovalStatus;
  createdAt: string;
  expiresAt: string;
  decidedAt?: string | null;
};

export type RemoteAuditEntry = {
  id: number;
  at: string;
  deviceId?: string | null;
  deviceName: string;
  groupId?: string | null;
  action: string;
  cmd?: string | null;
  resourceKind?: string | null;
  resourceId?: string | null;
  outcome: string;
  detail: unknown;
};

export type RemoteAuditQuery = {
  deviceId?: string | null;
  groupId?: string | null;
  action?: string | null;
  outcome?: string | null;
  beforeId?: number | null;
  limit?: number;
};

export type RemoteConnState = "connecting" | "online" | "offline" | "error";

export type RemoteHostConnStatus = {
  hostId: string;
  state: RemoteConnState;
  error?: string | null;
};

export type RemoteHost = {
  id: string;
  name: string;
  address: string;
  port: number;
  fingerprint: string;
  createdAt: string;
  lastConnectedAt?: string | null;
  status?: RemoteHostConnStatus | null;
};

/** `remote.hello` 返回的本设备在主机上的身份与权限。 */
export type RemoteHello = {
  hostName: string;
  device: { id: string; name: string };
  group: {
    id: string;
    name: string;
    allProjects: boolean;
    shareInGroup: boolean;
    requireApproval: boolean;
    maxRunning: number;
    pages?: RemotePage[];
  };
  perms: string[];
};

export type RemoteEventEnvelope = {
  hostId: string;
  event: string;
  payload: unknown;
};

/** 解析 `multara://pair?addr=&port=&fp=&code=` 配对链接。 */
export function parsePairingLink(text: string): { address: string; port: number; fingerprint: string; code: string } | null {
  const trimmed = text.trim();
  if (!trimmed.startsWith("multara://pair")) return null;
  const params = new URLSearchParams(trimmed.split("?")[1] ?? "");
  const port = Number(params.get("port"));
  const address = params.get("addr")?.trim() ?? "";
  if (!address || !Number.isInteger(port) || port <= 0) return null;
  return {
    address,
    port,
    fingerprint: params.get("fp") ?? "",
    code: params.get("code") ?? "",
  };
}
