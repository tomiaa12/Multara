import { t } from "../../i18n";
import { permLabel } from "./remote-labels";

/** 主机本机收到的 `remote-admin-action`：远程管理设备处理了配对、审批或权限申请。 */
export type RemoteAdminActionEvent = {
  device?: { id?: string; name?: string };
  action?: string;
  target?: {
    accept?: boolean;
    approve?: boolean;
    action?: string;
    deviceName?: string;
    groupName?: string;
    summary?: string;
    permission?: string;
  };
};

function messageKey(event: RemoteAdminActionEvent) {
  const { target } = event;
  switch (event.action) {
    case "pair_confirm":
      return target?.accept ? "pairAccept" : "pairReject";
    case "approval_decide":
      return target?.approve ? "approvalApprove" : "approvalReject";
    case "request_decide":
      return target?.action === "defer" ? "requestDefer" : "requestReject";
    default:
      return "";
  }
}

/** 认不出的动作返回空串，调用方不弹 toast。 */
export function adminActionMessage(event?: RemoteAdminActionEvent | null): string {
  const key = event ? messageKey(event) : "";
  if (!key) return "";
  return t(`remote.adminAction.${key}`, {
    device: event?.device?.name ?? "",
    name: event?.target?.deviceName ?? "",
    group: event?.target?.groupName ?? "",
    summary: event?.target?.summary ?? "",
    permission: permLabel(event?.target?.permission),
  });
}
