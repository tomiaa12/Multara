<script setup lang="ts">
import { computed, nextTick, onActivated, onBeforeUnmount, onDeactivated, onMounted, ref, watch } from "vue";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { Combobox, ComboboxInput, ComboboxOption, ComboboxOptions } from "@headlessui/vue";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { ArrowLeft, ArrowRight, ChevronDown, ExternalLink, RotateCw } from "@lucide/vue";
import { onLocalEvent } from "../../dev/dev-events";
import { t } from "../../i18n";
import * as backend from "../../services/backend";
import { inTauri } from "../../services/runtime-env";
import { useCanvasStore } from "../../stores/canvas";
import { fillComposerFromUi } from "../../components/chat/ui-outbound";
import Codicon from "../../components/ui/Codicon.vue";
import UiButton from "../../components/ui/UiButton.vue";
import { attachBrowserImage } from "./browser-chat-attach";
import { browserViews } from "./browser-view-manager";
import { hostOverlayBlocksBrowser } from "./inbox-browser-overlay";
import { normalizeBrowserUrl } from "./inbox-browser-links";
import {
  AREA_PICK_SCRIPT,
  STOP_PICK_SCRIPT,
  chatMenuScript,
  elementPickScript,
} from "./inbox-browser-scripts";

const props = withDefaults(
  defineProps<{
    links: string[];
    sessionId: string;
    openUrl?: string;
    /** 当前 surface 是否可见；切走时隐藏子 Webview */
    active?: boolean;
    /** 终端诊断里区分收件箱、执行、编码 */
    logLabel?: string;
    /** 每个标签一个原生视口，互不共用页面 */
    browserId: string;
  }>(),
  { active: true, logLabel: "" },
);

const emit = defineEmits<{
  navigate: [url: string];
}>();

const canvas = useCanvasStore();

const useNative = inTauri();

const stack = ref<string[]>([]);
const index = ref(-1);
const addressQuery = ref("");
const addressBox = ref<HTMLElement | null>(null);
const reloadNonce = ref(0);
const frameHost = ref<HTMLElement | null>(null);
const freezeImg = ref<HTMLImageElement | null>(null);
const freezeSrc = ref("");
const chatMenuOpen = ref(false);
const chatBusy = ref(false);
const pickMode = ref<"" | "select" | "comment" | "area">("");

const pageLive = ref(true);
let resizeObserver: ResizeObserver | undefined;
let overlayObserver: MutationObserver | undefined;
let unlistenNavigated: UnlistenFn | undefined;
let syncTimer: ReturnType<typeof setTimeout> | undefined;
let nativeCreated = false;
let pendingNavigation: { url: string } | null = null;
let lastOpenRequest = "";
let frozen = false;
let overlayHeld = false;
const viewOwner = Symbol("browser");
let disposed = false;
let pickPollTimer: ReturnType<typeof setInterval> | undefined;
let chatMenuPollTimer: ReturnType<typeof setInterval> | undefined;

const current = computed(() => stack.value[index.value] ?? "");
const canBack = computed(() => (useNative ? !!current.value : index.value > 0));
const canForward = computed(() =>
  useNative
    ? !!current.value
    : index.value >= 0 && index.value < stack.value.length - 1,
);
const showFrame = computed(() => !!current.value);
const addressChoices = computed(() => {
  const query = addressQuery.value.trim();
  const matches = [...new Set([...stack.value.slice().reverse(), ...props.links])]
    .filter((url) => !query || url.toLowerCase().includes(query.toLowerCase()))
    .slice(0, 12);
  const typed = normalizeBrowserUrl(query);
  return typed && !matches.includes(typed) ? [typed, ...matches] : matches;
});

function navigate(raw: string) {
  if (typeof raw !== "string") return;
  const url = normalizeBrowserUrl(raw);
  if (!url) return;
  addressQuery.value = "";
  if (current.value === url) return;
  stack.value = [...stack.value.slice(0, index.value + 1), url];
  index.value = stack.value.length - 1;
  pendingNavigation = { url };
  void nextTick(scheduleSync);
}

function onAddressChange(event: Event) {
  if (event.target instanceof HTMLInputElement) addressQuery.value = event.target.value;
}

function focusAddress() {
  addressBox.value?.querySelector("input")?.focus();
}

function browserEval(script: string) {
  return backend.inboxBrowserEval(props.browserId, script);
}

function back() {
  if (!canBack.value) return;
  if (useNative) {
    void backend.inboxBrowserBack(props.browserId);
    return;
  }
  index.value -= 1;
  addressQuery.value = "";
}

function forward() {
  if (!canForward.value) return;
  if (useNative) {
    void backend.inboxBrowserForward(props.browserId);
    return;
  }
  index.value += 1;
  addressQuery.value = "";
}

function reload() {
  if (!current.value) return;
  if (useNative) {
    void backend.inboxBrowserReload(props.browserId);
    return;
  }
  reloadNonce.value += 1;
}

function onSubmit() {
  navigate(addressBox.value?.querySelector("input")?.value ?? "");
}

/** eval 结果有时是 JSON 字符串再套一层。菜单和选区都要解到对象。 */
function evalJson<T>(raw: string): T | null {
  let value: unknown = raw;
  for (let depth = 0; depth < 2; depth += 1) {
    if (typeof value !== "string") break;
    const text = value.trim();
    if (!text || text === "null") return null;
    try {
      value = JSON.parse(text);
    } catch {
      return null;
    }
  }
  if (!value || typeof value !== "object") return null;
  return value as T;
}

/** 地址栏在主 WebView 里。子页面抢到第一响应者后，中文输入法会打出方框。对齐 VS Code：编辑地址时把焦点还给主页面。 */
function focusHost() {
  if (!useNative) return;
  void getCurrentWebview().setFocus();
}

function openUrlFromProp(raw: string) {
  if (raw === lastOpenRequest) return;
  lastOpenRequest = raw;
  const line = raw.includes("\n") ? raw.slice(raw.indexOf("\n") + 1) : raw;
  if (line) navigate(line);
}

function readBounds() {
  const el = frameHost.value;
  if (!el) return null;
  const rect = el.getBoundingClientRect();
  const pane = el.closest(".inbox-surface-pane, .editor-area")?.getBoundingClientRect();
  const left = Math.ceil(Math.max(0, rect.left, pane?.left ?? 0));
  const top = Math.ceil(Math.max(0, rect.top, pane?.top ?? 0));
  const right = Math.floor(Math.min(window.innerWidth, rect.right, pane?.right ?? window.innerWidth));
  const bottom = Math.floor(Math.min(window.innerHeight, rect.bottom, pane?.bottom ?? window.innerHeight));
  if (right - left < 2 || bottom - top < 2) return null;
  return { x: left, y: top, width: right - left, height: bottom - top, left, top, right, bottom };
}

function overlayBlocksBrowser() {
  const bounds = readBounds();
  return hostOverlayBlocksBrowser(bounds);
}

function onHostOverlayMaybeChanged() {
  const next = overlayBlocksBrowser();
  if (next === overlayHeld) return;
  overlayHeld = next;
  scheduleSync();
}

function isLive() {
  return !disposed && pageLive.value && props.active && !!current.value && document.visibilityState !== "hidden";
}

function scheduleSync() {
  if (!useNative || disposed) return;
  if (!isLive()) {
    clearTimeout(syncTimer);
    syncTimer = undefined;
    browserViews.request(viewOwner, true, async () => {
      // A rapid return to this tab schedules a normal show after layout.
      if (!isLive()) await syncNative();
    });
    return;
  }
  // Limit resize traffic without postponing updates throughout a continuous drag.
  syncTimer ??= setTimeout(() => {
    syncTimer = undefined;
    if (!disposed) browserViews.request(viewOwner, !isLive(), syncNative);
  }, 16);
}

function nextPaint() {
  // Background windows may suspend animation frames.
  return new Promise<void>((resolve) => {
    const timeout = setTimeout(resolve, 100);
    requestAnimationFrame(() => requestAnimationFrame(() => {
      clearTimeout(timeout);
      resolve();
    }));
  });
}

async function hideNative() {
  await backend.inboxBrowserSet({
    browserId: props.browserId,
    url: null,
    x: -10_000,
    y: -10_000,
    width: 1,
    height: 1,
    visible: false,
    logLabel: props.logLabel,
  });
}

async function freezeThenHide() {
  if (!frozen) {
    try {
      const base64 = await backend.inboxBrowserFreezeSnapshot(props.browserId);
      freezeSrc.value = `data:image/png;base64,${base64}`;
      await nextTick();
      if (freezeImg.value) await freezeImg.value.decode().catch(() => undefined);
      await nextPaint();
    } catch (error) {
      console.warn(`[browser:${props.logLabel || "浏览器"}]`, error);
    }
    frozen = true;
  }
  await hideNative();
}

async function unfreeze() {
  if (!frozen) return;
  frozen = false;
  freezeSrc.value = "";
}

async function syncNative() {
  if (!useNative || disposed) return;
  const url = current.value;
  const live = isLive();
  const bounds = readBounds();
  const blocked = live && !!bounds && overlayBlocksBrowser();
  overlayHeld = blocked;
  try {
    if (blocked) {
      if (addressBox.value?.querySelector(".inbox-browser-address-options")) await hideNative();
      else await freezeThenHide();
      return;
    }
    if (!live || !bounds) {
      await unfreeze();
      await hideNative();
      return;
    }
    const navigation = pendingNavigation;
    await backend.inboxBrowserSet({
      browserId: props.browserId,
      url: navigation?.url ?? (nativeCreated ? null : url),
      x: bounds.x,
      y: bounds.y,
      width: bounds.width,
      height: bounds.height,
      visible: true,
      logLabel: props.logLabel,
    });
    nativeCreated = true;
    if (pendingNavigation === navigation) pendingNavigation = null;
    if (frozen) {
      await nextPaint();
      await unfreeze();
    }
  } catch (error) {
    console.error(`[browser:${props.logLabel || "浏览器"}]`, error);
  }
}

function onNativeNavigated(url: string) {
  if (!url || !/^(https?|file):\/\//i.test(url)) return;
  if (stack.value[index.value] !== url) {
    // 页内跳转：对齐地址栏，并写入栈以便 iframe 回退路径一致
    stack.value = [...stack.value.slice(0, index.value + 1), url];
    index.value = stack.value.length - 1;
  }
  emit("navigate", url);
}

watch(
  () => props.openUrl,
  (url) => {
    if (url) openUrlFromProp(url);
  },
);

watch(
  () => [props.active, current.value] as const,
  () => scheduleSync(),
);

onActivated(() => {
  pageLive.value = true;
  scheduleSync();
});

onDeactivated(() => {
  pageLive.value = false;
  void closeChatMenu();
  void stopPagePick();
  scheduleSync();
});

onMounted(async () => {
  if (!useNative) {
    if (props.openUrl) openUrlFromProp(props.openUrl);
    return;
  }
  if (typeof ResizeObserver !== "undefined") {
    resizeObserver = new ResizeObserver(() => scheduleSync());
    if (frameHost.value) resizeObserver.observe(frameHost.value);
  }
  window.addEventListener("resize", scheduleSync);
  window.addEventListener("scroll", scheduleSync, true);
  document.addEventListener("visibilitychange", onVisibility);
  overlayObserver = new MutationObserver(() => onHostOverlayMaybeChanged());
  overlayObserver.observe(document.body, {
    childList: true,
    subtree: true,
    attributes: true,
    attributeFilter: ["class", "style", "hidden", "aria-hidden"],
  });
  unlistenNavigated = await onLocalEvent<{ id?: string; url: string }>("inbox-browser:navigated", (event) => {
    if (event.payload?.id !== props.browserId) return;
    onNativeNavigated(event.payload?.url ?? "");
  });
  if (disposed) {
    void unlistenNavigated?.();
    return;
  }
  if (props.openUrl) openUrlFromProp(props.openUrl);
  scheduleSync();
});

function onVisibility() {
  scheduleSync();
}

watch(frameHost, (el, prev) => {
  if (!useNative || !resizeObserver) return;
  if (prev) resizeObserver.unobserve(prev);
  if (el) resizeObserver.observe(el);
  scheduleSync();
});

function stopPickPolling() {
  if (pickPollTimer) {
    clearInterval(pickPollTimer);
    pickPollTimer = undefined;
  }
}

function stopChatMenuPolling() {
  if (chatMenuPollTimer) {
    clearInterval(chatMenuPollTimer);
    chatMenuPollTimer = undefined;
  }
}

async function closeChatMenu() {
  stopChatMenuPolling();
  chatMenuOpen.value = false;
  if (!useNative) return;
  try {
    await browserEval(`(() => {
      const menu = document.getElementById('__multara-chat-menu');
      if (menu) menu.remove();
      window.__multaraChatMenuActive = false;
      window.__multaraChatMenu = null;
      true;
    })()`);
  } catch {
    // 页面可能已卸载
  }
}

async function stopPagePick() {
  stopPickPolling();
  pickMode.value = "";
  if (useNative) {
    try {
      await browserEval(STOP_PICK_SCRIPT);
    } catch {
      // 页面可能已卸载
    }
  }
}

async function syncBeforeInteraction() {
  await browserViews.barrier(syncNative);
  return isLive();
}

async function openChatMenu() {
  if (!useNative || !current.value || chatBusy.value) return;
  if (chatMenuOpen.value) {
    await closeChatMenu();
    return;
  }
  await stopPagePick();
  if (!(await syncBeforeInteraction())) return;
  chatMenuOpen.value = true;
  await browserEval(
    chatMenuScript([
      {
        id: "element",
        label: t("inbox.browser.addElement"),
        key: "⇧⌘C",
        checked: pickMode.value === "select",
      },
      {
        id: "comment",
        label: t("inbox.browser.commentElements"),
        key: "⌥⌘C",
        checked: pickMode.value === "comment",
      },
      { id: "sep-1", label: "", sep: true },
      { id: "console", label: t("inbox.browser.addConsole") },
      { id: "sep-2", label: "", sep: true },
      { id: "screenshot", label: t("inbox.browser.addScreenshot") },
      {
        id: "area",
        label: t("inbox.browser.addAreaScreenshot"),
        checked: pickMode.value === "area",
      },
    ]),
  );
  stopChatMenuPolling();
  chatMenuPollTimer = setInterval(() => {
    void (async () => {
      try {
        const raw = await browserEval(
          "window.__multaraChatMenu ? JSON.stringify(window.__multaraChatMenu) : 'null'",
        );
        const payload = evalJson<{ id?: string }>(raw);
        if (!payload) return;
        await browserEval("window.__multaraChatMenu = null");
        stopChatMenuPolling();
        chatMenuOpen.value = false;
        const id = payload.id?.trim();
        if (!id) return;
        await onChatMenuSelect(id);
      } catch {
        // 忽略单次轮询失败
      }
    })();
  }, 120);
}

function attachBrowserContext(label: string, sourceId: string, text: string, data?: unknown) {
  canvas.attachContext({
    sessionId: props.sessionId,
    source: "browser",
    sourceId,
    label,
    text,
    data: data ?? null,
  });
}

async function attachScreenshot(rect?: { x: number; y: number; width: number; height: number }) {
  const base64 = await backend.inboxBrowserScreenshot(props.browserId, rect);
  attachBrowserImage({
    sessionId: props.sessionId,
    name: rect ? "browser-area.png" : "browser.png",
    mimeType: "image/png",
    base64,
  });
}

async function runElementPick(mode: "select" | "comment") {
  if (pickMode.value === mode) {
    await stopPagePick();
    return;
  }
  await stopPagePick();
  pickMode.value = mode;
  await browserEval(elementPickScript(mode));
  stopPickPolling();
  pickPollTimer = setInterval(() => {
    void (async () => {
      try {
        const raw = await browserEval(
          "window.__multaraPick ? JSON.stringify(window.__multaraPick) : 'null'",
        );
        const payload = evalJson<{
          cancelled?: boolean;
          mode?: string;
          tag?: string;
          selector?: string;
          text?: string;
          html?: string;
        }>(raw);
        if (!payload) return;
        await browserEval("window.__multaraPick = null");
        stopPickPolling();
        pickMode.value = "";
        if (payload.cancelled) return;
        const label = payload.selector || payload.tag || t("inbox.browser.element");
        const parts = [
          payload.selector ? `selector: ${payload.selector}` : "",
          payload.text ? `text:\n${payload.text}` : "",
          payload.html ? `html:\n\`\`\`html\n${payload.html}\n\`\`\`` : "",
        ].filter(Boolean);
        attachBrowserContext(label, `element-${Date.now()}`, parts.join("\n\n"), payload);
        if (mode === "comment") {
          fillComposerFromUi({
            sessionId: props.sessionId,
            source: "browser",
            sourceId: "element-comment",
            text: t("inbox.browser.commentPrompt"),
          });
        }
      } catch {
        // 忽略单次轮询失败
      }
    })();
  }, 200);
}

async function runAreaPick() {
  if (pickMode.value === "area") {
    await stopPagePick();
    return;
  }
  await stopPagePick();
  pickMode.value = "area";
  await browserEval(AREA_PICK_SCRIPT);
  stopPickPolling();
  pickPollTimer = setInterval(() => {
    void (async () => {
      try {
        const raw = await browserEval(
          "window.__multaraArea ? JSON.stringify(window.__multaraArea) : 'null'",
        );
        const payload = evalJson<{
          cancelled?: boolean;
          x?: number;
          y?: number;
          width?: number;
          height?: number;
        }>(raw);
        if (!payload) return;
        await browserEval("window.__multaraArea = null");
        stopPickPolling();
        pickMode.value = "";
        if (payload.cancelled || payload.width == null || payload.height == null) return;
        // 先去掉页内遮罩再截，避免虚线框进图
        await new Promise((resolve) => setTimeout(resolve, 40));
        await attachScreenshot({
          x: payload.x ?? 0,
          y: payload.y ?? 0,
          width: payload.width,
          height: payload.height,
        });
      } catch {
        // 忽略单次轮询失败
      }
    })();
  }, 200);
}

async function onChatMenuSelect(id: string) {
  if (!useNative || !current.value || chatBusy.value) return;
  chatBusy.value = true;
  try {
    if (!(await syncBeforeInteraction())) return;
    if (id === "element") {
      await runElementPick("select");
      return;
    }
    if (id === "comment") {
      await runElementPick("comment");
      return;
    }
    if (id === "console") {
      const logs = await backend.inboxBrowserConsoleLogs(props.browserId);
      if (!logs.trim()) {
        attachBrowserContext(
          t("inbox.browser.consoleLogs"),
          "console",
          t("inbox.browser.consoleEmpty"),
        );
        return;
      }
      attachBrowserContext(t("inbox.browser.consoleLogs"), "console", logs);
      return;
    }
    if (id === "screenshot") {
      await stopPagePick();
      await attachScreenshot();
      return;
    }
    if (id === "area") {
      await runAreaPick();
    }
  } catch (error) {
    console.error(error);
  } finally {
    chatBusy.value = false;
  }
}

watch(
  () => props.active,
  (active) => {
    if (!active) {
      addressQuery.value = "";
      addressBox.value?.querySelector("input")?.blur();
      void closeChatMenu();
      void stopPagePick();
    }
  },
);

onBeforeUnmount(() => {
  disposed = true;
  clearTimeout(syncTimer);
  stopPickPolling();
  stopChatMenuPolling();
  window.removeEventListener("resize", scheduleSync);
  window.removeEventListener("scroll", scheduleSync, true);
  document.removeEventListener("visibilitychange", onVisibility);
  overlayObserver?.disconnect();
  resizeObserver?.disconnect();
  freezeSrc.value = "";
  frozen = false;
  void unlistenNavigated?.();
  if (useNative) {
    browserViews.request(viewOwner, true, async () => {
      await backend.inboxBrowserDestroy(props.browserId);
    });
  }
});
</script>

<template>
  <section class="inbox-browser">
    <form class="inbox-browser-bar" @submit.prevent="onSubmit">
      <UiButton variant="ghost" size="icon" :tip="t('inbox.tool.back')" :disabled="!canBack" @click="back">
        <ArrowLeft :size="14" />
      </UiButton>
      <UiButton variant="ghost" size="icon" :tip="t('inbox.tool.forward')" :disabled="!canForward" @click="forward">
        <ArrowRight :size="14" />
      </UiButton>
      <UiButton variant="ghost" size="icon" :tip="t('inbox.tool.reload')" :disabled="!current" @click="reload">
        <RotateCw :size="14" />
      </UiButton>
      <div ref="addressBox" class="inbox-browser-address-box">
        <Combobox :model-value="current" immediate @update:model-value="navigate">
          <ComboboxInput
            class="inbox-browser-address"
            type="text"
            inputmode="url"
            autocapitalize="off"
            autocomplete="off"
            spellcheck="false"
            :placeholder="t('inbox.tool.address')"
            :aria-label="t('inbox.tool.address')"
            @change="onAddressChange"
            @pointerdown="focusHost"
            @blur="addressQuery = ''"
          />
          <!-- 全局 vs-scroll 会把定位改为 relative，这里用原生滚动保留下拉层的绝对定位。 -->
          <ComboboxOptions v-if="addressChoices.length" class="inbox-browser-address-options">
            <ComboboxOption v-for="url in addressChoices" :key="url" :value="url" :title="url">
              {{ url }}
            </ComboboxOption>
          </ComboboxOptions>
        </Combobox>
      </div>
      <UiButton
        v-if="useNative"
        variant="ghost"
        size="small"
        class="inbox-browser-chat-btn"
        :tip="t('inbox.browser.addToChat')"
        :disabled="!current || chatBusy"
        :aria-pressed="Boolean(pickMode) || chatMenuOpen"
        @click="openChatMenu"
      >
        <Codicon name="inspect" :size="14" />
        <ChevronDown :size="12" />
      </UiButton>
      <UiButton
        variant="ghost"
        size="icon"
        :tip="t('inbox.tool.openExternal')"
        :disabled="!current"
        @click="backend.openExternalUrl(current)"
      >
        <ExternalLink :size="14" />
      </UiButton>
    </form>
    <div
      v-show="showFrame"
      ref="frameHost"
      class="inbox-browser-frame"
      :data-native="useNative ? '1' : undefined"
    >
      <img
        v-if="freezeSrc"
        ref="freezeImg"
        class="inbox-browser-freeze"
        :src="freezeSrc"
        alt=""
      />
      <iframe
        v-if="!useNative && current"
        :key="`${current}\n${reloadNonce}`"
        class="inbox-browser-iframe"
        :src="current"
        :title="current"
      />
    </div>
    <div v-if="!showFrame" class="inbox-browser-empty">
      <div class="inbox-browser-actions sessions-watermark-actions" role="toolbar" :aria-label="t('inbox.tool.browser')">
        <button type="button" class="sessions-add-tab-watermark-entry" @click="focusAddress">
          <Codicon name="history" class="sessions-add-tab-watermark-icon" :size="16" />
          <span class="sessions-add-tab-watermark-label">{{ t("inbox.tool.history") }}</span>
        </button>
        <button type="button" class="sessions-add-tab-watermark-entry" @click="focusAddress">
          <Codicon name="link" class="sessions-add-tab-watermark-icon" :size="16" />
          <span class="sessions-add-tab-watermark-label">{{ t("inbox.tool.openAddress") }}</span>
        </button>
      </div>
    </div>
  </section>
</template>
