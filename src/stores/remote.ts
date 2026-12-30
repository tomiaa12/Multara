import { defineStore } from "pinia";
import { flushStorage } from "../utils/safe-storage";
import { computed, ref, watch } from "vue";
import type { RemoteConnState, RemoteHello, RemoteHost, RemoteHostConnStatus, RemotePage, RemotePerm } from "../domain/remote";
import { pendingSource } from "../components/remote/pending-source";
import { adminActionMessage, type RemoteAdminActionEvent } from "../components/remote/remote-admin-toast";
import { permLabel } from "../components/remote/remote-labels";
import { showToast } from "../components/ui/toast";
import { onAppEvent, onLocalEvent } from "../dev/dev-events";
import { t } from "../i18n";
import { notifyDesktop } from "../utils/desktop-notify";
import * as remote from "../services/remote-backend";
import { pushLocalProfile } from "../services/remote-profile";
import { remoteHostId, switchHost } from "../services/remote-target";
import { inTauri, isWebClient } from "../services/runtime-env";
import { RECONNECTED_EVENT, webTransport, type WebTransportState } from "../services/web-transport";
import { useAppStore } from "./app";

const ONLINE: RemoteConnState = "online";
const WEB_CONN_STATES: Partial<Record<WebTransportState, RemoteConnState>> = {
  online: "online",
  connecting: "connecting",
  idle: "connecting",
};
const REMOTE_ADMIN = "remoteAdmin";
const ADMIN_ACTION_EVENT = "remote-admin-action";
/** 主机端：这些本机事件变化时重新统计待处理数；远程管理设备收到的是主机转发的同名事件。 */
const HOST_PENDING_EVENTS = [
  "remote-approvals-changed",
  "remote-pairing-request",
  "remote-pairing-changed",
];

export const useRemoteStore = defineStore("remote", () => {
  const hostId = remoteHostId();
  const webClient = isWebClient();
  /** 网页设备就是连着主机的远程设备，门控恒生效 */
  const isRemote = Boolean(hostId) || webClient;
  const hosts = ref<RemoteHost[]>([]);
  const me = ref<RemoteHello | null>(null);
  /** 主机端待处理的审批、配对确认总数。 */
  const pendingCount = ref(0);
  /** 控制端曾在线后断开：不整页刷新，等用户选择切回本机或自己刷新。 */
  const disconnectPrompt = ref(false);

  const currentHost = computed(() => hosts.value.find((host) => host.id === hostId) ?? null);
  const connState = computed<RemoteConnState>(() => {
    if (webClient) return WEB_CONN_STATES[webTransport.state.value] ?? "offline";
    return currentHost.value?.status?.state ?? "connecting";
  });

  /** 只用于界面提示；真正的校验在主机端。 */
  function can(perm: RemotePerm) {
    return !isRemote || Boolean(me.value?.perms.includes(perm));
  }

  /** 主机配置类页面（工作流、自动化、统计）是否对当前分组开放；开放后也只读。 */
  function pageVisible(page: RemotePage) {
    return !isRemote || Boolean(me.value?.group.pages?.includes(page));
  }

  /** 远程模式下按钮是否要锁住：断线时写操作一律锁，角色不足时锁对应权限。 */
  function locked(perm: RemotePerm) {
    return isRemote && (connState.value !== ONLINE || !can(perm));
  }

  function lockTip(perm: RemotePerm) {
    if (!locked(perm)) return "";
    if (webClient && webTransport.state.value === "host-closed") return t("web.conn.hostClosed");
    if (connState.value !== ONLINE) return t("remote.lock.offline");
    return t("remote.lock.need", { perm: permLabel(perm), group: me.value?.group.name ?? "" });
  }

  async function loadHosts() {
    hosts.value = await remote.listHosts().catch(() => hosts.value);
  }

  async function loadMe() {
    if (webClient) {
      me.value = await remote.helloSelf().catch(() => me.value);
      return;
    }
    if (!hostId) return;
    me.value = await remote.hello(hostId).catch(() => me.value);
    const name = me.value?.hostName?.trim();
    const host = hosts.value.find((item) => item.id === hostId);
    if (!name || !host) return;
    // 旧配对可能把主机记成产品名 Multara；连上后换成对方电脑名。
    await remote.syncHostName(hostId, name).catch(() => undefined);
    if (/^multara$/i.test(host.name) || !host.name.trim() || host.name === host.address) {
      host.name = name;
    }
  }

  /** 上次提醒时的审批数；首次加载只记录不提醒。 */
  let notifiedCount = -1;
  /** 本机主机，或带 remoteAdmin 的远程设备才有待处理事项。 */
  async function loadPending() {
    if (!can(REMOTE_ADMIN)) return;
    const source = pendingSource(me.value?.device.id);
    const [approvals, pairings] = await Promise.all([
      source.approvals().catch(() => []),
      source.pairings().catch(() => []),
    ]);
    const actionable = approvals.length;
    if (notifiedCount >= 0 && actionable > notifiedCount) {
      showToast(t("remote.pending.notify"), "warning");
      notifyDesktop(t("remote.title"), t("remote.pending.notify"));
    }
    notifiedCount = actionable;
    pendingCount.value = actionable + pairings.length;
  }

  let wasOnline = false;
  function onHostStatus(status: RemoteHostConnStatus | null) {
    const host = hosts.value.find((item) => item.id === status?.hostId);
    if (!host || !status) return;
    host.status = status;
    if (status.state === ONLINE) void pushLocalProfile(status.hostId).catch(() => undefined);
    if (status.hostId !== hostId || status.state !== ONLINE) return;
    void loadMe().then(loadPending);
  }

  function stayOnLocal() {
    disconnectPrompt.value = false;
    switchHost(null);
  }

  async function reloadPage() {
    await flushStorage();
    window.location.reload();
  }

  watch(connState, (state) => {
    if (!isRemote) return;
    if (state === ONLINE) {
      const resume = disconnectPrompt.value;
      disconnectPrompt.value = false;
      wasOnline = true;
      if (resume) void useAppStore().syncFromHost().catch((cause) => console.error("[remote] sync failed", cause));
      return;
    }
    if (wasOnline && (state === "offline" || state === "error")) disconnectPrompt.value = true;
  });

  /** 待处理数随事件刷新；事件只推给本机或带 remoteAdmin 的设备，其余设备收不到也不会请求。 */
  function watchPending() {
    for (const event of HOST_PENDING_EVENTS) void onAppEvent(event, () => void loadPending());
  }

  /** 主机本机：远程管理设备处理了配对或审批时弹提示。 */
  function watchAdminActions() {
    void onAppEvent<RemoteAdminActionEvent>(ADMIN_ACTION_EVENT, ({ payload }) => {
      const message = adminActionMessage(payload);
      if (message) showToast(message, "info");
    });
  }

  function watchHostData() {
    void onAppEvent("remote-permissions-changed", () => {
      void loadMe();
      void useAppStore().syncFromHost().catch((cause) => console.error("[remote] sync failed", cause));
    });
    void onAppEvent("remote-data-changed", () => {
      void useAppStore().syncFromHost().catch((cause) => console.error("[remote] sync failed", cause));
    });
  }

  let started = false;
  async function start() {
    if (started || (!inTauri() && !webClient)) return;
    started = true;
    if (webClient) {
      await loadMe();
      wasOnline = connState.value === ONLINE;
      if (!wasOnline && (connState.value === "offline" || connState.value === "error")) disconnectPrompt.value = true;
      watchHostData();
      watchPending();
      void loadPending();
      // 断线期间分组或权限可能变了；数据补齐由 app store 处理
      void onAppEvent(RECONNECTED_EVENT, () => void loadMe().then(loadPending));
      return;
    }
    await Promise.all([loadHosts(), loadMe()]);
    await loadPending();
    wasOnline = connState.value === ONLINE;
    if (isRemote && !wasOnline && (connState.value === "offline" || connState.value === "error")) {
      disconnectPrompt.value = true;
    }
    void onLocalEvent<RemoteHostConnStatus>("remote-host-status", ({ payload }) => onHostStatus(payload));
    watchPending();
    if (isRemote) {
      watchHostData();
      return;
    }
    watchAdminActions();
  }

  return {
    hostId,
    isRemote,
    hosts,
    me,
    pendingCount,
    disconnectPrompt,
    stayOnLocal,
    reloadPage,
    currentHost,
    connState,
    can,
    pageVisible,
    locked,
    lockTip,
    loadHosts,
    loadMe,
    loadPending,
    start,
  };
});
