import { invoke, hasBackend } from "./dev-backend";
import { remoteInvoke } from "./remote-invoke";
import type {
  RemoteApproval,
  RemoteAuditPage,
  RemoteAuditQuery,
  RemoteConnectionAttempt,
  RemoteDevice,
  RemoteGroup,
  RemoteHello,
  RemoteHost,
  RemoteHostStatus,
  RemotePairingCode,
  RemotePairingGroup,
  RemotePendingPairing,
  RemoteWebStatus,
} from "../domain/remote";

// ---------- 主机端（本机） ----------

export const hostStatus = () => invoke<RemoteHostStatus>("remote_host_get_status");
export const setHostEnabled = (enabled: boolean) => invoke<RemoteHostStatus>("remote_host_set_enabled", { enabled });
export const setHostPort = (port: number) => invoke<RemoteHostStatus>("remote_host_set_port", { port });
export const setNetworkAllowed = (cidr: string, allowed: boolean) =>
  invoke<RemoteHostStatus>("remote_host_set_network_allowed", { cidr, allowed });
export const setAllowOther = (allowed: boolean) => invoke<RemoteHostStatus>("remote_host_set_allow_other", { allowed });
export const connectionLog = () => invoke<RemoteConnectionAttempt[]>("remote_host_connection_log");

export const createPairingCode = () => invoke<RemotePairingCode>("remote_pairing_create");
export const cancelPairingCode = () => invoke<void>("remote_pairing_cancel");
export const pendingPairings = () => invoke<RemotePendingPairing[]>("remote_pairing_pending");
export const confirmPairing = (input: { id: string; accept: boolean; name: string; ownerNote: string; groupId: string }) =>
  invoke<RemoteDevice | null>("remote_pairing_confirm", input);

export const listDevices = () => invoke<RemoteDevice[]>("remote_devices_list");
export const updateDevice = (input: { id: string; name: string; ownerNote: string; groupId: string }) =>
  invoke<void>("remote_device_update", input);
export const disconnectDevice = (id: string) => invoke<void>("remote_device_disconnect", { id });
export const removeDevice = (id: string) => invoke<void>("remote_device_remove", { id });

export const listGroups = () => invoke<RemoteGroup[]>("remote_groups_list");
export const saveGroup = (group: RemoteGroup) => invoke<RemoteGroup>("remote_group_save", { group });
export const deleteGroup = (id: string) => invoke<void>("remote_group_delete", { id });

export const listApprovals = (pendingOnly: boolean) => invoke<RemoteApproval[]>("remote_approvals_list", { pendingOnly });
export const decideApproval = (id: string, approve: boolean) => invoke<void>("remote_approval_decide", { id, approve });

export const queryAudit = (query: RemoteAuditQuery) => invoke<RemoteAuditPage>("remote_audit_query", { query });

export const webStatus = () => invoke<RemoteWebStatus>("remote_web_get_status");
export const setWebEnabled = (enabled: boolean) => invoke<RemoteWebStatus>("remote_web_set_enabled", { enabled });
export const setWebPort = (port: number) => invoke<RemoteWebStatus>("remote_web_set_port", { port });
export const setWebHttps = (https: boolean) => invoke<RemoteWebStatus>("remote_web_set_https", { https });

// ---------- 控制端（本机） ----------

const previewHosts: RemoteHost[] = [
  {
    id: "host-lin",
    name: "林澄的电脑",
    address: "10.36.0.18",
    port: 8787,
    fingerprint: "a1b2c3d4e5f67890",
    createdAt: "2026-12-02T10:00:00.000Z",
    lastConnectedAt: "2026-12-02T14:20:00.000Z",
    status: { hostId: "host-lin", state: "online" },
  },
  {
    id: "host-studio",
    name: "工作室主机",
    address: "100.84.12.6",
    port: 8787,
    fingerprint: "1122334455667788",
    createdAt: "2026-11-20T08:00:00.000Z",
    lastConnectedAt: "2026-12-01T09:00:00.000Z",
    status: { hostId: "host-studio", state: "offline" },
  },
];

export const listHosts = () =>
  hasBackend() ? invoke<RemoteHost[]>("remote_hosts_list") : Promise.resolve(previewHosts);
export const localFingerprint = () => invoke<string>("remote_identity");
export const pairHost = (input: { address: string; port: number; code: string; fingerprint: string; deviceName: string }) =>
  invoke<RemoteHost>("remote_host_pair", input);
export const updateHost = (input: { id: string; name: string; address: string; port: number }) =>
  invoke<void>("remote_host_update", input);
export const syncHostName = (id: string, name: string) => invoke<void>("remote_host_sync_name", { id, name });
export const removeHost = (id: string) => invoke<void>("remote_host_remove", { id });
export const connectHost = (id: string) => invoke<void>("remote_host_connect", { id });
export const disconnectHost = (id: string) => invoke<void>("remote_host_disconnect", { id });

// ---------- 控制端发往远程主机 ----------

export const hello = (hostId: string) => remoteInvoke<RemoteHello>(hostId, "remote.hello");

// ---------- 远程管理：带 remoteAdmin 的设备发往主机（网页设备与控制端同一套命令名） ----------

export const adminPendingPairings = () => invoke<RemotePendingPairing[]>("remote.pairing_pending");
export const adminGroupsBrief = () => invoke<RemotePairingGroup[]>("remote.groups_brief");
export const adminConfirmPairing = (input: { id: string; accept: boolean; name: string; ownerNote: string; groupId: string }) =>
  invoke<RemoteDevice | null>("remote.pairing_confirm", input);
export const adminListApprovals = () => invoke<RemoteApproval[]>("remote.approvals_list", { pendingOnly: true });
export const adminDecideApproval = (id: string, approve: boolean) => invoke<void>("remote.approval_decide", { id, approve });

// ---------- 网页设备发往提供页面的主机 ----------

export const helloSelf = () => invoke<RemoteHello>("remote.hello");
