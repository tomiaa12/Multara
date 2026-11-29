import type {
  RemoteApproval,
  RemotePairingGroup,
  RemotePendingPairing,
  RemotePermissionRequest,
  RemoteRequestAction,
} from "../../domain/remote";
import * as remoteApi from "../../services/remote-backend";
import { remoteHostId } from "../../services/remote-target";
import { isWebClient } from "../../services/runtime-env";

const PENDING = "pending";

export type PairingDecision = { id: string; accept: boolean; name: string; ownerNote: string; groupId: string };

/**
 * 待处理事项（配对确认、审批、权限申请）的数据源：
 * 主机本机走 `remote_*` 本机命令；网页设备与 Multara 控制端走 `remote.*` 远程命令。
 * 面板与配对弹窗只依赖这个接口，不关心数据在哪。
 */
export type PendingSource = {
  /** 远程管理：含 remoteAdmin 的角色不可选，权限申请只能拒绝或留给本机 */
  remote: boolean;
  pairings: () => Promise<RemotePendingPairing[]>;
  groups: () => Promise<RemotePairingGroup[]>;
  confirmPairing: (decision: PairingDecision) => Promise<unknown>;
  approvals: () => Promise<RemoteApproval[]>;
  decideApproval: (id: string, approve: boolean) => Promise<void>;
  /** 本机没有权限申请入口，只有远程管理端提供 */
  requests?: () => Promise<RemotePermissionRequest[]>;
  decideRequest?: (id: string, action: RemoteRequestAction) => Promise<void>;
};

const localSource: PendingSource = {
  remote: false,
  pairings: remoteApi.pendingPairings,
  groups: async () =>
    (await remoteApi.listGroups()).map((group) => ({
      id: group.id,
      name: group.name,
      isDefault: group.isDefault,
      remoteAdmin: group.perms.includes("remoteAdmin"),
    })),
  confirmPairing: remoteApi.confirmPairing,
  approvals: () => remoteApi.listApprovals(true),
  decideApproval: remoteApi.decideApproval,
};

function createRemoteSource(selfDeviceId?: string): PendingSource {
  return {
    remote: true,
    pairings: remoteApi.adminPendingPairings,
    groups: remoteApi.adminGroupsBrief,
    confirmPairing: remoteApi.adminConfirmPairing,
    // 不能批自己发起的操作，主机也会拒绝；这里直接不列出
    approvals: async () => (await remoteApi.adminListApprovals()).filter((item) => item.deviceId !== selfDeviceId),
    decideApproval: remoteApi.adminDecideApproval,
    requests: async () => (await remoteApi.adminListRequests()).filter((item) => item.status === PENDING),
    decideRequest: remoteApi.adminDecideRequest,
  };
}

/** `selfDeviceId` 是本设备在主机上的 id，只在远程模式下用来排除自己发起的审批。 */
export function pendingSource(selfDeviceId?: string): PendingSource {
  return remoteHostId() || isWebClient() ? createRemoteSource(selfDeviceId) : localSource;
}

/** 远程不能把设备放进含 remoteAdmin 的角色。 */
export function isGroupSelectable(group: RemotePairingGroup, remote: boolean) {
  return !(remote && group.remoteAdmin);
}

/** 默认选默认角色；它不可选时退到第一个可选角色。 */
export function defaultGroupId(groups: RemotePairingGroup[], remote: boolean) {
  const selectable = groups.filter((group) => isGroupSelectable(group, remote));
  return (selectable.find((group) => group.isDefault) ?? selectable[0])?.id ?? "";
}
