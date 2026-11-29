import { t } from "../../i18n";

/** 主机本机收到的 `remote-admin-action`：远程管理设备处理了配对或审批。 */
export type RemoteAdminActionEvent = {
  device?: { id?: string; name?: string };
  action?: string;
  target?: {
    accept?: boolean;
    approve?: boolean;
    deviceName?: string;
    groupName?: string;
    summary?: string;
  };
};

function messageKey(event: RemoteAdminActionEvent) {
  const { target } = event;
  switch (event.action) {
    case "pair_confirm":
      return target?.accept ? "pairAccept" : "pairReject";
    case "approval_decide":
      return target?.approve ? "approvalApprove" : "approvalReject";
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
  });
}
