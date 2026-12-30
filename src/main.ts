import "./web/crypto-compat";
import { createApp } from "vue";
import { createPinia } from "pinia";
import { installViewport } from "./ui/viewport";
import { installNonCharacterInputGuard } from "./ui/non-character-input";
import { isWebClient } from "./services/runtime-env";
import { webTransport } from "./services/web-transport";
import { fetchSession, type WebSession } from "./web/web-session";
import { showToast } from "./components/ui/toast";
import { t } from "./i18n";
import { forgetPersistedTerminalOpen } from "./stores/terminal-layout";
import { forgetPersistedTerminalViews } from "./components/workbench/workbench-view";
import { loadUiState } from "./services/ui-state";

function isEditableTarget(target: EventTarget | null) {
  return (
    target instanceof Element
    && Boolean(target.closest("input, textarea, select, [contenteditable='true'], [contenteditable='']"))
  );
}

function clientPointInRange(range: Range, x: number, y: number) {
  for (const rect of range.getClientRects()) {
    if (x >= rect.left && x <= rect.right && y >= rect.top && y <= rect.bottom) return true;
  }
  return false;
}

/**
 * macOS / WKWebView：右键会先划选光标下的词（供「查询 / 翻译」）。
 * preventDefault 拦不住划词，需再清掉；若用户已拖选且点在选区内则保留。
 */
document.addEventListener(
  "mousedown",
  (event) => {
    if (import.meta.env.DEV && !isWebClient()) return;
    if (event.button !== 2 || isEditableTarget(event.target)) return;
    event.preventDefault();

    const selection = window.getSelection();
    const preserved =
      selection
      && !selection.isCollapsed
      && selection.rangeCount > 0
      && clientPointInRange(selection.getRangeAt(0), event.clientX, event.clientY)
        ? selection.getRangeAt(0).cloneRange()
        : null;

    const restore = () => {
      const next = window.getSelection();
      if (!next) return;
      next.removeAllRanges();
      if (preserved) next.addRange(preserved);
    };
    restore();
    queueMicrotask(restore);
    requestAnimationFrame(restore);
  },
  true,
);

/**
 * 禁用系统默认右键菜单（含 macOS「查询 / 翻译」）。
 * 自定义 ContextMenu 仍走各处的 @contextmenu；输入框保留系统菜单以便复制粘贴。
 * 开发时桌面端不拦右键，保留系统菜单（自定义菜单由各自的 @contextmenu 处理）。
 */
document.addEventListener(
  "contextmenu",
  (event) => {
    if (import.meta.env.DEV && !isWebClient()) return;
    if (isEditableTarget(event.target)) return;
    event.preventDefault();
  },
  true,
);
import Codicon from "./components/ui/Codicon.vue";
import UiButton from "./components/ui/UiButton.vue";
import UiInput from "./components/ui/UiInput.vue";
import UiPane from "./components/ui/UiPane.vue";
import UiPaneView from "./components/ui/UiPaneView.vue";
import UiSelect from "./components/ui/UiSelect.vue";
import UiShimmerText from "./components/ui/UiShimmerText.vue";
import UiPathText from "./components/ui/UiPathText.vue";
import UiRelativeTime from "./components/ui/UiRelativeTime.vue";
import UiCountBadge from "./components/ui/UiCountBadge.vue";
import UiDirectoryTable from "./components/ui/UiDirectoryTable.vue";
import UiTooltip from "./components/ui/UiTooltip.vue";
import UiNotice from "./components/ui/UiNotice.vue";
import UiModal from "./components/ui/UiModal.vue";
import UiTextarea from "./components/ui/UiTextarea.vue";
import UiSwitch from "./components/ui/UiSwitch.vue";
import UiCollapse from "./components/ui/UiCollapse.vue";
import { overlayScrollPlugin } from "./ui/overlay-scroll";
import { applyThemeSetting, THEME_STORAGE_KEY } from "./theme";
import { installWindowZoom } from "./ui/window-zoom";
import "./design/tokens.css";
import "./design/base.css";
import "./design/components.css";
import "./design/motion.css";
import "./design/layout.css";
import "./styles.css";
import "./assets/diff-overlay.css";

// CSS 加载后再次对齐主题，避免只有 :root 深色规则生效。
try {
  applyThemeSetting(localStorage.getItem(THEME_STORAGE_KEY));
} catch {
  applyThemeSetting("system");
}

installViewport();
installNonCharacterInputGuard();

if (import.meta.env.DEV && !isWebClient()) {
  void import("./e2e/devBridge");
  void import("./dev/invokeWorker");
}

const HOST_CLOSED_TOAST_MS = 10_000;

async function mountApp() {
  await loadUiState();
  forgetPersistedTerminalOpen();
  forgetPersistedTerminalViews();
  installWindowZoom();
  // App 与 router 会拉起 store，配对页不能提前加载它们
  const [{ default: App }, { router }] = await Promise.all([import("./App.vue"), import("./router")]);
  createApp(App)
    .use(overlayScrollPlugin)
    .component("Codicon", Codicon)
    .component("UiButton", UiButton)
    .component("UiSwitch", UiSwitch)
    .component("UiInput", UiInput)
    .component("UiPane", UiPane)
    .component("UiPaneView", UiPaneView)
    .component("UiSelect", UiSelect)
    .component("UiShimmerText", UiShimmerText)
    .component("UiPathText", UiPathText)
    .component("UiRelativeTime", UiRelativeTime)
    .component("UiCountBadge", UiCountBadge)
    .component("UiDirectoryTable", UiDirectoryTable)
    .component("UiTooltip", UiTooltip)
    .component("UiTextarea", UiTextarea)
    .component("UiNotice", UiNotice)
    .component("UiModal", UiModal)
    .component("UiCollapse", UiCollapse)
    .use(createPinia())
    .use(router)
    .mount("#app");
}

async function mountPairing(session: WebSession) {
  const { default: PairingApp } = await import("./web/PairingApp.vue");
  createApp(PairingApp, { session }).mount("#app");
}

async function bootWebClient() {
  const session = await fetchSession().catch(() => ({ paired: false, hostName: "", https: location.protocol === "https:" }));
  if (!session.paired) {
    installWindowZoom();
    await mountPairing(session);
    return;
  }
  webTransport.setOnEnd((end) => {
    if (end === "host-closed") {
      showToast(t("web.conn.hostClosed"), "warning", HOST_CLOSED_TOAST_MS);
      return;
    }
    location.replace(`/?reason=${end}`);
  });
  await webTransport.connect();
  await mountApp();
}

void (isWebClient() ? bootWebClient() : mountApp());
