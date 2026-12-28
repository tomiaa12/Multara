<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from "vue";
import { invoke as invokeTesting, inTauri as testingDesktop } from "../../services/dev-backend";
import { t } from "../../i18n";
import { dismissToast, showToast } from "../ui/toast";
import { save } from "@tauri-apps/plugin-dialog";
import {
  addDeviceHost,
  deviceInput,
  devicePower,
  deviceUi,
  listDeviceHosts,
  deviceHubForget,
  listHostDevices,
  removeDeviceHost,
  writeUserFile,
  type DeviceSshHost,
  type HostDevice,
} from "../../services/backend";
import { inTauri } from "../../services/runtime-env";
import UiButton from "../ui/UiButton.vue";
import Codicon from "../ui/Codicon.vue";
import UiInput from "../ui/UiInput.vue";
import UiModal from "../ui/UiModal.vue";
import { captureHubScreenshot, fetchDeviceAxTree, readAndroidFold, setAndroidFold, type AndroidFoldPosture, type AndroidFoldState, type DeviceAxElement } from "./device-hub-api";
import { foldHingeAngle } from "./device-fold";
import { hubStreamAvailable, sendDeviceButton, sendDeviceTouch, sendServeSim, startHubStream, stopHubStream, transportId } from "./device-hub-stream";
import { mountDevicePhone, type DevicePhoneView } from "./device-phone";
import { mapPointerToDevice } from "./device-pointer";
import DeviceIcon from "./DeviceIcon.vue";
import DeviceTools from "./DeviceTools.vue";

const props = withDefaults(defineProps<{
  active: boolean;
  preview?: boolean;
  mode?: "list" | "screen";
  deviceId?: string;
  placed?: "tab" | "float";
  showRail?: boolean;
}>(), {
  mode: "list",
  deviceId: "",
  placed: "tab",
  showRail: true,
});

const emit = defineEmits<{
  openDevice: [device: HostDevice];
  close: [];
  float: [device: HostDevice];
  dock: [];
}>();

const hosts = ref<DeviceSshHost[]>([]);
const hostDialog = ref(false);
const hostName = ref("");
const hostTarget = ref("");
const devices = ref<HostDevice[]>([]);
const notes = ref<string[]>([]);
const selectedId = ref("");
const testBusy = ref(false);
watch(() => props.active && props.mode === "screen" && selectedId.value, (id, _, cleanup) => {
  testBusy.value = false;
  if (!id || !testingDesktop()) return;
  let disposed = false;
  const check = async () => {
    const busy = await invokeTesting<boolean>("test_busy", { id }).catch(() => false);
    if (disposed) return;
    if (busy && !testBusy.value) releaseGesture();
    testBusy.value = busy;
  };
  void check();
  const timer = setInterval(check, 800);
  cleanup(() => { disposed = true; clearInterval(timer); });
});
const streamUrl = ref("");
const size = ref({ width: 0, height: 0 });
const status = ref("");
const text = ref("");
const screenEl = ref<HTMLImageElement | null>(null);
const viewEl = ref<HTMLCanvasElement | null>(null);
const sourceEl = ref<HTMLCanvasElement | null>(null);
const keyboardOpen = ref(false);
const appearance = ref<"light" | "dark">("light");
const textMenu = ref(false);
const moreMenu = ref(false);
const toolsOpen = ref(false);
const axOverlay = ref(false);
const axElements = ref<DeviceAxElement[]>([]);
const axFrame = ref({ left: 0, top: 0, width: 0, height: 0 });
const screenHost = ref<HTMLElement | null>(null);
let axTimer = 0;
let axAbort: AbortController | null = null;
const fold = ref<AndroidFoldState | null>(null);
const duoPose = ref<"closed" | "opened">("closed");
const isDuo = computed(() => /^iPhone Duo$/i.test(selected()?.name ?? ""));
let foldTimer = 0;
let foldAbort: AbortController | null = null;
let foldBusy = false;
const presentation = ref<"phone" | "flat">("phone");
const textSizes = ["small", "default", "large", "extra-large"] as const;
const orientations = ["portrait", "landscape_left", "portrait_upside_down", "landscape_right"] as const;
const hasFrame = ref(false);
let phone: DevicePhoneView | null = null;
let paintTimer = 0;
const bootingId = ref("");
let bootTimer = 0;
let pointerStart: { x: number; y: number } | null = null;
let orbiting = false;
let orbitPoint: { x: number; y: number } | null = null;
let wheelTimer = 0;
let wheelDragging = false;

const selected = () => devices.value.find((item) => item.id === selectedId.value) ?? null;

const groups = computed(() => {
  const buckets = new Map<string, { id: string; title: string; devices: HostDevice[]; notes: string[] }>();
  const ensure = (kind: "ios" | "android" | "phone", host = "") => {
    const id = `${host || "local"}:${kind}`;
    const titleBase = kind === "ios"
      ? t("device.group.ios")
      : kind === "phone"
        ? t("device.group.phone")
        : t("device.group.android");
    const title = host ? `${host} · ${titleBase}` : titleBase;
    const bucket = buckets.get(id) ?? { id, title, devices: [], notes: [] };
    buckets.set(id, bucket);
    return bucket;
  };
  for (const device of devices.value) {
    const kind = device.kind === "phone" ? "phone" : device.platform === "ios" ? "ios" : "android";
    ensure(kind, device.host || "").devices.push(device);
  }
  for (const note of notes.value) {
    const kind = noteGroup(note);
    if (!kind) continue;
    const [host, code] = note.includes(": device.")
      ? [note.slice(0, note.indexOf(": ")), note.slice(note.indexOf(": ") + 2)]
      : ["", note];
    const bucket = ensure(kind, host);
    if (!bucket.notes.includes(code)) bucket.notes.push(code);
  }
  return [...buckets.values()];
});

function noteGroup(note: string): "ios" | "android" | null {
  const code = note.includes(": device.") ? note.slice(note.indexOf(": ") + 2) : note;
  if (code === "device.noXcode" || code === "device.iosNoRuntime" || code === "device.iosDiscovery") return "ios";
  if (
    code === "device.noSdk"
    || code === "device.noAdb"
    || code === "device.noPlatformTools"
    || code === "device.noEmulator"
    || code === "device.androidNoDevice"
    || code === "device.noFfmpeg"
  ) return "android";
  return null;
}

function openHostDialog() {
  hostName.value = "";
  hostTarget.value = "";
  hostDialog.value = true;
}

async function addHost() {
  const target = hostTarget.value.trim();
  if (!target) return;
  try {
    await addDeviceHost(target, hostName.value.trim());
    hostDialog.value = false;
    hostName.value = "";
    hostTarget.value = "";
    status.value = "";
    await refresh();
  } catch (error) {
    status.value = explain(error);
  }
}

async function deleteHost(alias: string) {
  await removeDeviceHost(alias);
  await deviceHubForget(alias).catch(() => undefined);
  await refresh();
}

function noteText(note: string) {
  return note.startsWith("device.") ? t(note) : note;
}

function explain(error: unknown) {
  const message = error instanceof Error ? error.message : String(error);
  const [code, ...rest] = message.split("\n");
  const text = code.startsWith("device.") ? t(code) : message;
  return rest.length && code.startsWith("device.") ? `${text}\n${rest.join("\n")}` : text;
}

async function refresh() {
  if (props.preview) return;
  try {
    const result = await listHostDevices();
    devices.value = result.devices;
    notes.value = result.notes;
    hosts.value = await listDeviceHosts().catch(() => []);
    if (props.deviceId) selectedId.value = props.deviceId;
    else if (!devices.value.some((item) => item.id === selectedId.value)) {
      selectedId.value = devices.value.find((item) => item.state === "booted")?.id ?? devices.value[0]?.id ?? "";
    }
    const booting = devices.value.find((item) => item.id === bootingId.value);
    if (!booting || booting.state === "booted") {
      if (bootingId.value) status.value = "";
      bootingId.value = "";
    }
  } catch (error) {
    status.value = explain(error);
  }
}

let streamGeneration = 0;

async function openStream() {
  const generation = ++streamGeneration;
  const device = selected();
  const kept = hasFrame.value;
  stopHubStream();
  if (!props.active || props.mode !== "screen") {
    status.value = "";
    return;
  }
  streamUrl.value = "";
  if (!kept) hasFrame.value = false;
  if (!device) {
    status.value = t("device.connectingVideo");
    return;
  }
  if (device.state !== "booted") {
    status.value = t("device.stopped");
    return;
  }
  if (device.platform === "android" && device.kind !== "phone" && notes.value.includes("device.noFfmpeg")) {
    status.value = t("device.noFfmpeg");
    return;
  }
  if (!hubStreamAvailable(device)) {
    status.value = t("device.hubStart");
    return;
  }
  if (!kept) status.value = t("device.connectingVideo");
  try {
    const started = await startHubStream(device, () => sourceEl.value, {
      onFrame: (width, height) => {
        if (generation !== streamGeneration || selected()?.id !== device.id) return;
        size.value = { width, height };
        hasFrame.value = true;
        status.value = "";
        phone?.setDevice(device.platform, device.name, Math.min(width, height) / Math.max(width, height));
        phone?.paint();
      },
      onMjpeg: (url) => {
        if (generation !== streamGeneration || selected()?.id !== device.id) return;
        streamUrl.value = url;
        status.value = "";
      },
      onError: (message) => {
        if (generation !== streamGeneration || selected()?.id !== device.id || hasFrame.value) return;
        status.value = message.startsWith("device.") ? t(message) : message;
      },
    });
    if (generation !== streamGeneration) return;
    if (!started && selected()?.id === device.id && !hasFrame.value) {
      status.value = device.platform === "android" && device.kind !== "phone" && notes.value.includes("device.noFfmpeg")
        ? t("device.noFfmpeg")
        : t("device.hubStart");
    }
  } catch (error) {
    if (generation === streamGeneration && selected()?.id === device.id && !hasFrame.value) {
      status.value = explain(error);
    }
  }
}

async function power(on: boolean) {
  const device = selected();
  if (!device) return;
  if (on) {
    bootingId.value = device.id;
    status.value = t("device.bootingNamed", { name: device.name });
  } else {
    bootingId.value = "";
    status.value = "";
    streamUrl.value = "";
    stopHubStream();
    devices.value = devices.value.map((item) => item.id === device.id ? { ...item, state: "off" } : item);
  }
  try {
    await devicePower(device.id, on);
    await refresh();
    if (!on) emit("close");
  } catch (error) {
    bootingId.value = "";
    status.value = explain(error);
  }
}

async function send(action: string, point?: { x: number; y: number }, end?: { x: number; y: number }, value?: string) {
  const device = selected();
  if (!device || device.state !== "booted") return;
  try {
    await deviceInput({
      id: device.id,
      action,
      x: point?.x,
      y: point?.y,
      x2: end?.x,
      y2: end?.y,
      text: value,
    });
  } catch (error) {
    status.value = explain(error);
  }
}

const facing = ref<(typeof orientations)[number]>("portrait");
const textSize = ref<(typeof textSizes)[number]>("default");

function facingAngle(value: (typeof orientations)[number]) {
  if (value === "landscape_left") return -Math.PI / 2;
  if (value === "landscape_right") return Math.PI / 2;
  if (value === "portrait_upside_down") return Math.PI;
  return 0;
}

async function rotateDevice(next?: (typeof orientations)[number]) {
  const device = selected();
  if (!device || device.state !== "booted") return;
  const index = orientations.indexOf(facing.value);
  facing.value = next ?? orientations[(index + 1) % orientations.length] ?? "landscape_left";
  phone?.setFacing(facingAngle(facing.value));
  if (device.platform === "ios") {
    if (!sendServeSim(0x07, { orientation: facing.value })) showToast(t("device.rotateFailed"), "warning");
    return;
  }
  try {
    await deviceInput({ id: device.id, action: "rotate", text: facing.value });
  } catch (error) {
    showToast(explain(error), "warning");
  }
}

const menuAt = ref({ top: 0, left: 0 });

function openRailMenu(event: MouseEvent, which: "text" | "more") {
  const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
  menuAt.value = { top: rect.top, left: rect.left - 8 };
  textMenu.value = which === "text" ? !textMenu.value : false;
  moreMenu.value = which === "more" ? !moreMenu.value : false;
}

async function saveShot() {
  const device = selected();
  const hubId = device ? transportId(device) : null;
  if (!device || !hubId) return;
  try {
    const blob = await captureHubScreenshot(device.platform, hubId, device.host);
    const name = `${device.name.replace(/[^\w.-]+/g, "-")}.png`;
    if (!inTauri()) {
      const url = URL.createObjectURL(blob);
      const link = document.createElement("a");
      link.href = url;
      link.download = name;
      link.style.display = "none";
      document.body.append(link);
      link.click();
      link.remove();
      window.setTimeout(() => URL.revokeObjectURL(url), 60_000);
      return;
    }
    const path = await save({
      title: t("device.screenshot"),
      defaultPath: name,
      filters: [{ name: "PNG", extensions: ["png"] }],
    });
    if (!path) return;
    await writeUserFile(path, new Uint8Array(await blob.arrayBuffer()));
  } catch (error) {
    showToast(explain(error), "warning");
  }
}

function pressHome() {
  const device = selected();
  if (!device || device.state !== "booted") return;
  if (device.platform === "ios" && sendDeviceButton("home")) return;
  void send("home");
}

function pressBack() {
  const device = selected();
  if (!device) return;
  if (device.platform === "ios" && sendDeviceButton("back")) return;
  void send("back");
}

function pressRecents() {
  const device = selected();
  if (!device) return;
  if (device.platform === "ios" && sendDeviceButton("app_switcher")) return;
  void send("recents");
}

function touchPoint(x: number, y: number) {
  return { x: Math.min(1, Math.max(0, x)), y: Math.min(1, Math.max(0, y)) };
}

function deliverTouch(phase: "begin" | "move" | "end", x: number, y: number) {
  const point = touchPoint(x, y);
  return sendDeviceTouch(phase, point.x, point.y);
}

function onStreamError() {
  if (!streamUrl.value) return;
  streamUrl.value = "";
  if (!hasFrame.value) status.value = t("device.hubStart");
}

function viewPoint(event: PointerEvent) {
  const rect = viewEl.value?.getBoundingClientRect();
  if (!rect || rect.width <= 0 || rect.height <= 0) return null;
  return {
    x: (event.clientX - rect.left) / rect.width,
    y: (event.clientY - rect.top) / rect.height,
  };
}

function pointFromEvent(event: PointerEvent, captured = false) {
  const point = viewPoint(event);
  const hit = point ? phone?.hit(point.x, point.y, captured) : null;
  if (!hit || size.value.width <= 0 || size.value.height <= 0) return null;
  return {
    x: Math.round(hit.x * (size.value.width - 1)),
    y: Math.round(hit.y * (size.value.height - 1)),
  };
}

function paintFrame() {
  const source = sourceEl.value;
  const image = screenEl.value;
  if (!source) return;
  const frame = image && image.naturalWidth > 0 ? image : null;
  if (!frame) return;
  const width = frame instanceof HTMLVideoElement ? frame.videoWidth : frame.naturalWidth;
  const height = frame instanceof HTMLVideoElement ? frame.videoHeight : frame.naturalHeight;
  if (source.width !== width || source.height !== height) {
    source.width = width;
    source.height = height;
    size.value = { width, height };
    const device = selected();
    if (device) phone?.setDevice(device.platform, device.name, Math.min(width, height) / Math.max(width, height));
  }
  source.getContext("2d")?.drawImage(frame, 0, 0, width, height);
  hasFrame.value = true;
  phone?.paint();
}

async function setAppearance(next: "light" | "dark") {
  const device = selected();
  if (!device || device.state !== "booted" || appearance.value === next) return;
  appearance.value = next;
  try {
    await deviceUi(device.id, "appearance", next);
  } catch (error) {
    showToast(explain(error), "warning");
  }
}

function toggleAppearance() {
  void setAppearance(appearance.value === "dark" ? "light" : "dark");
}

async function setTextSize(value: (typeof textSizes)[number]) {
  textMenu.value = false;
  textSize.value = value;
  const device = selected();
  if (!device || device.state !== "booted") return;
  try {
    await deviceUi(device.id, "text", value);
  } catch (error) {
    showToast(explain(error), "warning");
  }
}

function ensurePhone() {
  if (phone || props.mode !== "screen" || !hasFrame.value || !viewEl.value || !sourceEl.value) return;
  phone = mountDevicePhone(viewEl.value, sourceEl.value);
  const device = selected();
  if (device) {
    const aspect = size.value.width > 0 && size.value.height > 0
      ? Math.min(size.value.width, size.value.height) / Math.max(size.value.width, size.value.height)
      : device.platform === "ios" ? 9 / 19.5 : 9 / 20;
    phone.setDevice(device.platform, device.name, aspect);
    phone.setFacing(facingAngle(facing.value));
    phone.setFit(props.placed === "float" ? 0.5 : 0.565);
    applyFold();
  }
  window.clearInterval(paintTimer);
  paintTimer = window.setInterval(paintFrame, 1000 / 30);
}

function flatPoint(event: PointerEvent) {
  const rect = sourceEl.value?.getBoundingClientRect();
  if (!rect || size.value.width <= 0 || size.value.height <= 0) return null;
  return mapPointerToDevice({
    clientX: event.clientX,
    clientY: event.clientY,
    left: rect.left,
    top: rect.top,
    boxWidth: rect.width,
    boxHeight: rect.height,
    width: size.value.width,
    height: size.value.height,
  });
}

function onPointerDown(event: PointerEvent) {
  if (event.button !== 0) return;
  textMenu.value = false;
  moreMenu.value = false;
  if (presentation.value === "flat") {
    const mapped = flatPoint(event);
    pointerStart = mapped;
    orbiting = false;
    orbitPoint = null;
    if (mapped) {
      phone?.touch(true);
      deliverTouch("begin", mapped.x / Math.max(1, size.value.width - 1), mapped.y / Math.max(1, size.value.height - 1));
    }
    sourceEl.value?.setPointerCapture(event.pointerId);
    return;
  }
  const point = viewPoint(event);
  const hit = point && !event.altKey ? phone?.hit(point.x, point.y) : null;
  if (hit && size.value.width > 0) {
    orbiting = false;
    orbitPoint = null;
    pointerStart = {
      x: Math.round(hit.x * (size.value.width - 1)),
      y: Math.round(hit.y * (size.value.height - 1)),
    };
    phone?.touch(true);
    deliverTouch("begin", hit.x, hit.y);
  } else {
    pointerStart = null;
    orbiting = true;
    orbitPoint = point;
    phone?.drag(true);
  }
  viewEl.value?.setPointerCapture(event.pointerId);
}

function onPointerMove(event: PointerEvent) {
  if (presentation.value === "flat") {
    if (!pointerStart) return;
    const mapped = flatPoint(event);
    if (!mapped) return;
    deliverTouch("move", mapped.x / Math.max(1, size.value.width - 1), mapped.y / Math.max(1, size.value.height - 1));
    return;
  }
  if (pointerStart && !orbiting) {
    const point = viewPoint(event);
    const hit = point ? phone?.hit(point.x, point.y, true) : null;
    if (hit) deliverTouch("move", hit.x, hit.y);
    return;
  }
  if (!orbiting || !orbitPoint) return;
  const point = viewPoint(event);
  if (!point) return;
  phone?.orbit(point.x - orbitPoint.x, point.y - orbitPoint.y);
  orbitPoint = point;
}

function releaseGesture() {
  if (orbiting) {
    orbiting = false;
    orbitPoint = null;
    phone?.drag(false);
  }
  if (pointerStart) {
    pointerStart = null;
    phone?.touch(false);
  }
}

function finishPointer(event: PointerEvent) {
  if (presentation.value === "flat") {
    if (event.type === "lostpointercapture") {
      pointerStart = null;
      phone?.touch(false);
      return;
    }
    const start = pointerStart;
    pointerStart = null;
    phone?.touch(false);
    const end = flatPoint(event);
    if (!start || !end) return;
    const nx = end.x / Math.max(1, size.value.width - 1);
    const ny = end.y / Math.max(1, size.value.height - 1);
    if (!deliverTouch("end", nx, ny)) {
      const moved = Math.hypot(end.x - start.x, end.y - start.y) > 12;
      void send(moved ? "swipe" : "tap", start, moved ? end : undefined);
    }
    return;
  }
  if (event.type === "lostpointercapture") {
    if (orbiting) releaseGesture();
    return;
  }
  if (orbiting) {
    orbiting = false;
    orbitPoint = null;
    phone?.drag(false);
    return;
  }
  const start = pointerStart;
  if (!start) return;
  pointerStart = null;
  phone?.touch(false);
  const end = pointFromEvent(event, true);
  if (!end) return;
  const nx = end.x / Math.max(1, size.value.width - 1);
  const ny = end.y / Math.max(1, size.value.height - 1);
  if (!deliverTouch("end", nx, ny)) {
    const moved = Math.hypot(end.x - start.x, end.y - start.y) > 12;
    void send(moved ? "swipe" : "tap", start, moved ? end : undefined);
  }
}

function showPhone() {
  if (axOverlay.value) return;
  presentation.value = "phone";
}

function placeAx() {
  const canvas = sourceEl.value;
  const host = screenHost.value;
  if (!canvas || !host || presentation.value !== "flat") return;
  const box = canvas.getBoundingClientRect();
  const parent = host.getBoundingClientRect();
  axFrame.value = {
    left: box.left - parent.left,
    top: box.top - parent.top,
    width: box.width,
    height: box.height,
  };
}

function stopAx() {
  window.clearInterval(axTimer);
  axTimer = 0;
  axAbort?.abort();
  axAbort = null;
  axElements.value = [];
}

async function pullAx() {
  const device = selected();
  const hubId = device ? transportId(device) : null;
  if (!device || !hubId || !axOverlay.value) return;
  axAbort?.abort();
  const controller = new AbortController();
  axAbort = controller;
  try {
    const elements = await fetchDeviceAxTree(device.platform, hubId, controller.signal, device.host);
    if (axOverlay.value && axAbort === controller) axElements.value = elements;
  } catch {
    /* 一次失败留着上一帧的框，下次再换。 */
  }
  placeAx();
}

watch(axOverlay, (on) => {
  stopAx();
  if (!on) return;
  presentation.value = "flat";
  void nextTick(() => void pullAx());
  axTimer = window.setInterval(() => void pullAx(), 2000);
});

function showFlat() {
  presentation.value = "flat";
}

function restoreView() {
  phone?.reset();
}

function openFloat() {
  const device = selected();
  moreMenu.value = false;
  if (device) emit("float", device);
}

function onWheel(event: WheelEvent) {
  if (presentation.value !== "phone") return;
  const rect = viewEl.value?.getBoundingClientRect();
  if (!rect || rect.width <= 0 || rect.height <= 0 || event.ctrlKey) return;
  const unit = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? rect.height : 1;
  const clamp = (value: number) => Math.min(0.25, Math.max(-0.25, value));
  const x = clamp((-event.deltaX * unit) / rect.width);
  const y = clamp((-event.deltaY * unit) / rect.height);
  if (!x && !y) return;
  if (!wheelDragging) {
    wheelDragging = true;
    phone?.drag(true);
  }
  phone?.orbit(x, y);
  window.clearTimeout(wheelTimer);
  wheelTimer = window.setTimeout(() => {
    wheelDragging = false;
    if (!orbiting) phone?.drag(false);
  }, 1200);
}

function submitText() {
  const value = text.value;
  text.value = "";
  if (value) void send("text", undefined, undefined, value);
}

const pictureKey = computed(() => {
  const device = selected();
  return `${props.active ? 1 : 0}|${device?.id ?? ""}|${device?.state ?? ""}`;
});

const operationError = ref("");
const pendingId = ref("");
const stoppingIds = ref<string[]>([]);
const discoveryDismissed = ref(false);
const detailsOpen = ref(false);

function discoveryDetail(note: string) {
  const hosted = note.includes(": ") && !note.startsWith("[") && !note.startsWith("device.");
  const code = hosted ? note.slice(note.indexOf(": ") + 2) : note;
  return code.startsWith("device.") ? "" : code;
}

const discoveryWarnings = computed(() => {
  const seen = new Set<string>();
  const items: { host: string; detail: string }[] = [];
  for (const note of notes.value) {
    const hosted = note.includes(": ") && !note.startsWith("[") && !note.startsWith("device.");
    const host = hosted ? note.slice(0, note.indexOf(": ")) : "";
    const detail = discoveryDetail(note);
    if (!detail || seen.has(`${host}\n${detail}`)) continue;
    seen.add(`${host}\n${detail}`);
    items.push({ host: host || t("device.thisMachine"), detail });
  }
  return items;
});

const bootingName = computed(() => devices.value.find((item) => item.id === bootingId.value)?.name ?? "");
const pendingDevice = computed(() => devices.value.find((item) => item.id === pendingId.value) ?? null);

function deviceLine(device: HostDevice) {
  const host = device.host || t("device.thisMachine");
  const version = device.platform === "ios" ? device.detail : "Android";
  return `${host} · ${version}`;
}

const catalog = computed(() => {
  return (["ios", "android"] as const).flatMap((platform) => {
    const items = devices.value
      .filter((device) => device.platform === platform)
      .slice()
      .sort((a, b) => Number(b.state === "booted") - Number(a.state === "booted") || a.name.localeCompare(b.name));
    if (!items.length) return [];
    const physical = items.some((device) => device.kind === "phone");
    const title = platform === "ios"
      ? t(physical ? "device.group.iosDevices" : "device.group.ios")
      : t(physical ? "device.group.androidDevices" : "device.group.android");
    const notesForGroup = notes.value.filter((note) => noteGroup(note) === platform);
    return [{ id: platform, title, devices: items, notes: notesForGroup }];
  });
});

const stoppable = computed(() => devices.value.filter((device) => device.state === "booted" && device.kind !== "phone"));

watch(() => props.deviceId, (id) => {
  if (id) selectedId.value = id;
}, { immediate: true });

async function openOrStart(device: HostDevice) {
  if (pendingId.value) return;
  pendingId.value = device.id;
  operationError.value = "";
  let slowToastId = 0;
  const slowTimer = window.setTimeout(() => {
    slowToastId = showToast(t("device.slowRequest"), "warning", 0);
  }, 15_000);
  try {
    if (device.platform === "android" && device.kind !== "phone" && notes.value.includes("device.noFfmpeg")) {
      operationError.value = t("device.noFfmpeg");
      return;
    }
    if (device.state !== "booted" && device.kind !== "phone") {
      bootingId.value = device.id;
      await devicePower(device.id, true);
      await refresh();
    }
    emit("openDevice", devices.value.find((item) => item.id === device.id) ?? device);
  } catch (error) {
    bootingId.value = "";
    operationError.value = explain(error);
  } finally {
    window.clearTimeout(slowTimer);
    if (slowToastId) dismissToast(slowToastId);
    pendingId.value = "";
  }
}

function isStopping(id: string) {
  return stoppingIds.value.includes(id);
}

async function stopDevice(device: HostDevice) {
  if (pendingId.value === device.id || isStopping(device.id)) return;
  stoppingIds.value = [...stoppingIds.value, device.id];
  operationError.value = "";
  try {
    await devicePower(device.id, false);
    await refresh();
  } catch (error) {
    operationError.value = explain(error);
  } finally {
    stoppingIds.value = stoppingIds.value.filter((id) => id !== device.id);
  }
}

async function stopAll() {
  await Promise.all(stoppable.value.map((device) => stopDevice(device)));
}

watch([pictureKey, () => props.mode], () => {
  if (props.mode !== "screen") {
    stopHubStream();
    hasFrame.value = false;
    return;
  }
  void openStream();
}, { immediate: true });

watch(() => props.active, (active) => {
  if (!active) return;
  discoveryDismissed.value = false;
  void refresh();
}, { immediate: true });

watch(bootingId, (id) => {
  window.clearInterval(bootTimer);
  if (!id) return;
  bootTimer = window.setInterval(() => void refresh(), 2000);
});

watch(hasFrame, (ready) => {
  if (ready) void nextTick(() => ensurePhone());
});

watch(() => [props.mode, props.deviceId, selected()?.name] as const, () => {
  if (props.mode !== "screen") {
    phone?.dispose();
    phone = null;
    window.clearInterval(paintTimer);
    return;
  }
  void nextTick(() => {
    ensurePhone();
    const device = selected();
    if (!device || !phone) return;
    const aspect = size.value.width > 0 && size.value.height > 0
      ? Math.min(size.value.width, size.value.height) / Math.max(size.value.width, size.value.height)
      : device.platform === "ios" ? 9 / 19.5 : 9 / 20;
    phone.setDevice(device.platform, device.name, aspect);
    phone.setFacing(facingAngle(facing.value));
    phone.setFit(props.placed === "float" ? 0.5 : 0.565);
    applyFold();
  });
}, { immediate: true });

function stopFold() {
  window.clearInterval(foldTimer);
  foldTimer = 0;
  foldAbort?.abort();
  foldAbort = null;
}

function applyFold() {
  phone?.setFold(fold.value?.supported ? foldHingeAngle(fold.value) : null);
}

async function pullFold() {
  if (foldBusy) return;
  const device = selected();
  const hubId = device ? transportId(device) : null;
  if (!device || device.platform !== "android" || !hubId) return;
  foldAbort?.abort();
  const controller = new AbortController();
  foldAbort = controller;
  try {
    const next = await readAndroidFold(hubId, controller.signal, device.host);
    if (foldAbort !== controller || foldBusy) return;
    fold.value = next;
    applyFold();
  } catch {
    /* 折叠接口不存在或这一次失败时，保持当前机框。 */
  }
}

async function changeFold(posture: AndroidFoldPosture) {
  const device = selected();
  if (isDuo.value) {
    duoPose.value = posture;
    phone?.setFold(posture === "closed" ? 0 : 180);
    return;
  }
  const hubId = device ? transportId(device) : null;
  if (!device || !hubId || foldBusy || device.state !== "booted") return;
  const previous = fold.value;
  foldBusy = true;
  phone?.setFold(posture === "closed" ? 0 : 180);
  const controller = new AbortController();
  const timeout = window.setTimeout(() => controller.abort(), 12_000);
  try {
    const next = await setAndroidFold(hubId, posture, controller.signal, device.host);
    fold.value = next;
    applyFold();
  } catch (error) {
    fold.value = previous;
    applyFold();
    showToast(explain(error) || t("device.foldFailed"), "warning");
  } finally {
    window.clearTimeout(timeout);
    foldBusy = false;
  }
}

watch(
  () => {
    const device = devices.value.find((item) => item.id === selectedId.value) ?? null;
    if (props.mode !== "screen" || !props.active || device?.platform !== "android" || device.state !== "booted") return "";
    return `${device.id}|${device.host ?? ""}`;
  },
  (key) => {
    stopFold();
    fold.value = null;
    applyFold();
    if (!key) return;
    void pullFold();
    foldTimer = window.setInterval(() => void pullFold(), 3000);
  },
);

window.addEventListener("blur", releaseGesture);

onBeforeUnmount(() => {
  window.removeEventListener("blur", releaseGesture);
  stopHubStream();
  phone?.dispose();
  window.clearInterval(bootTimer);
  window.clearInterval(paintTimer);
  window.clearTimeout(wheelTimer);
  stopAx();
  stopFold();
});
</script>

<template>
  <div v-if="mode === 'list'" class="device-catalog">
    <div
      v-for="warning in discoveryWarnings"
      v-show="!discoveryDismissed"
      :key="warning.host + warning.detail"
      class="device-discovery"
      role="status"
    >
      <DeviceIcon name="alert" :size="14" />
      <span>{{ t("device.discoveryWarning", { host: warning.host }) }}</span>
      <span class="device-discovery-actions">
        <button type="button" @click="detailsOpen = !detailsOpen">{{ t("device.details") }}</button>
        <button type="button" :aria-label="t('common.close')" @click="discoveryDismissed = true">
          <DeviceIcon name="close" :size="14" />
        </button>
      </span>
    </div>
    <pre v-if="detailsOpen && !discoveryDismissed && discoveryWarnings.length" class="device-discovery-detail">{{ discoveryWarnings.map((warning) => warning.detail).join("\n\n") }}</pre>
    <div v-if="bootingName" class="device-booting" role="status">{{ t("device.bootingNamed", { name: bootingName }) }}</div>
    <div v-if="operationError" class="device-notice" role="alert">
      <DeviceIcon name="alert" :size="14" />
      <p>{{ operationError }}</p>
      <button type="button" :aria-label="t('common.close')" @click="operationError = ''">
        <DeviceIcon name="close" :size="14" />
      </button>
    </div>
    <div v-if="pendingDevice" class="device-loading">
      <div class="device-loading-card">
        <span class="device-loading-icon"><DeviceIcon name="phone" :size="24" /></span>
        <strong>{{ pendingDevice.name }}</strong>
        <small>{{ deviceLine(pendingDevice) }}</small>
        <p><span class="device-spin" /> {{ pendingDevice.state === "booted" ? t("device.opening") : t("device.starting") }}</p>
        <div class="device-loading-steps" :aria-label="t('device.starting')">
          <span class="is-on" />
          <span />
        </div>
      </div>
    </div>
    <div v-else class="device-catalog-body">
      <section class="device-catalog-group device-sources">
        <h3>
          {{ t("device.sources") }}
          <span class="device-source-local">{{ t("device.thisMachine") }}</span>
          <UiButton type="button" size="small" variant="default" @click="openHostDialog">
            <Codicon name="add" :size="14" />
            {{ t("device.addSource") }}
          </UiButton>
        </h3>
        <div v-for="host in hosts" :key="host.alias" class="device-host-row">
          <span class="device-host-text">
            <strong>{{ host.label || host.alias }}</strong>
            <small>{{ host.target }}</small>
          </span>
          <UiButton type="button" size="small" variant="default" @click="deleteHost(host.alias)">{{ t("device.removeHost") }}</UiButton>
        </div>
        <UiModal v-if="hostDialog" @close="hostDialog = false">
          <form class="modal domain-modal" @submit.prevent="addHost">
            <header class="modal-heading">
              <h2>{{ t("device.addSshTitle") }}</h2>
            </header>
            <div class="modal-body">
              <label>{{ t("device.sourceName") }}
                <UiInput v-model="hostName" :placeholder="t('device.sourceNamePlaceholder')" :aria-label="t('device.sourceName')" />
              </label>
              <label>{{ t("device.sshTargetLabel") }}
                <UiInput v-model="hostTarget" :placeholder="t('device.hostPlaceholder')" :aria-label="t('device.sshTargetLabel')" />
              </label>
            </div>
            <footer class="modal-actions">
              <UiButton type="button" @click="hostDialog = false">{{ t("common.cancel") }}</UiButton>
              <UiButton type="submit" variant="primary" :disabled="!hostTarget.trim()">{{ t("device.addHost") }}</UiButton>
            </footer>
          </form>
        </UiModal>
      </section>
      <div v-if="!catalog.length" class="device-catalog-empty">
        <DeviceIcon name="phone" :size="24" />
        <p class="device-empty">{{ t("device.empty") }}</p>
      </div>
      <section v-for="group in catalog" :key="group.id" class="device-catalog-group">
        <h3>
          <DeviceIcon name="phone" :size="16" />
          {{ group.title }}
        </h3>
        <p v-for="note in group.notes.filter((item) => item !== 'device.noFfmpeg')" :key="note" class="device-note">{{ noteText(note) }}</p>
        <div v-for="device in group.devices" :key="device.id" class="device-catalog-row">
          <span class="device-catalog-glyph"><DeviceIcon name="phone" :size="16" /></span>
          <span class="device-catalog-text">
            <strong>{{ device.name }}</strong>
            <small>
              {{ device.host || t("device.thisMachine") }}
              · {{ device.platform === "ios" ? device.detail : "Android" }}
              <template v-if="device.kind === 'phone'"> · {{ t("device.physical") }}</template>
              · {{ device.state === "booted" ? t("device.running") : t("device.stopped") }}
            </small>
          </span>
          <UiButton
            v-if="device.state === 'booted' && device.kind !== 'phone'"
            class="device-catalog-stop"
            variant="default"
            size="small"
            :tip="t('device.stop')"
            :disabled="pendingId === device.id || isStopping(device.id)"
            @click="stopDevice(device)"
          >
            <span v-if="isStopping(device.id)" class="device-spin" />
            <DeviceIcon v-else name="stop" :size="14" />
          </UiButton>
          <UiButton
            variant="default"
            size="small"
            :disabled="pendingId !== '' || isStopping(device.id)"
            @click="openOrStart(device)"
          >
            <span v-if="pendingId === device.id" class="device-spin" />
            <DeviceIcon v-else :name="device.state === 'booted' ? 'open' : 'play'" :size="14" />
            {{ device.state === "booted" ? t("device.open") : t("device.boot") }}
          </UiButton>
        </div>
      </section>
      <div class="device-catalog-actions">
        <UiButton variant="default" size="small" @click="refresh">
          <Codicon name="refresh" :size="14" />
          {{ t("device.refreshDevices") }}
        </UiButton>
        <UiButton v-if="stoppable.length" variant="default" size="small" @click="stopAll">{{ t("device.stopAll") }}</UiButton>
      </div>
    </div>
  </div>
  <div v-else class="device-panel is-screen" :inert="testBusy" :class="{ 'has-tools': toolsOpen, 'is-float': placed === 'float', 'is-compact': !showRail }">
    <span v-if="testBusy" class="test-readonly">{{t("nav.testing")}} · {{t("device.running")}}</span>
    <section class="device-stage">
      <div ref="screenHost" class="device-screen">
        <canvas
          ref="sourceEl"
          :class="presentation === 'flat' && hasFrame ? 'device-flat' : 'device-phone-source'"
          @pointerdown="onPointerDown"
          @pointermove="onPointerMove"
          @pointerup="finishPointer"
          @pointercancel="finishPointer"
          @lostpointercapture="finishPointer"
        />
        <img
          v-if="streamUrl"
          ref="screenEl"
          class="device-phone-source"
          crossorigin="anonymous"
          :src="streamUrl"
          alt=""
          draggable="false"
          @error="onStreamError"
          @load="paintFrame"
        />
        <div
          v-if="axOverlay && presentation === 'flat' && axFrame.width > 0"
          class="device-ax-layer"
          :style="{ left: `${axFrame.left}px`, top: `${axFrame.top}px`, width: `${axFrame.width}px`, height: `${axFrame.height}px` }"
        >
          <div
            v-for="element in axElements"
            :key="element.id"
            class="device-ax-box"
            :style="{ left: `${element.x * 100}%`, top: `${element.y * 100}%`, width: `${element.width * 100}%`, height: `${element.height * 100}%` }"
          >
            <span v-if="element.label">{{ element.label }}</span>
          </div>
        </div>
        <div v-show="hasFrame && presentation === 'phone'" class="device-phone-shadow" aria-hidden="true" />
        <canvas
          v-show="hasFrame && presentation === 'phone'"
          ref="viewEl"
          class="device-phone-view"
          @pointerdown="onPointerDown"
          @pointermove="onPointerMove"
          @pointerup="finishPointer"
          @pointercancel="finishPointer"
          @lostpointercapture="finishPointer"
          @wheel.prevent="onWheel"
        />
        <div v-if="!hasFrame" class="device-loading">
          <div class="device-loading-card">
            <span class="device-loading-icon"><DeviceIcon name="phone" :size="24" /></span>
            <strong>{{ selected()?.name }}</strong>
            <small>{{ selected() ? deviceLine(selected()!) : "" }}</small>
            <p>
              <span v-if="status === t('device.connectingVideo')" class="device-spin" />
              {{ status }}
            </p>
            <div v-if="status === t('device.connectingVideo')" class="device-loading-steps" :aria-label="t('device.connectingVideo')">
              <span class="is-on" />
              <span class="is-on" />
            </div>
            <UiButton v-else-if="status && status !== t('device.stopped')" size="small" variant="default" @click="openStream">{{ t("device.retry") }}</UiButton>
          </div>
        </div>
        <span v-if="!showRail && hasFrame" class="device-corner-grip" />
        <aside v-show="hasFrame" class="device-rail" :class="{ 'is-corner': !showRail }" :aria-label="t('device.controls')">
          <UiButton variant="ghost" size="icon" :tip="t('device.home')" :disabled="selected()?.state !== 'booted'" @click="pressHome">
            <DeviceIcon name="home" :size="16" />
          </UiButton>
          <template v-if="fold?.supported || isDuo">
            <UiButton variant="ghost" size="icon" :class="{ 'is-pressed': isDuo ? duoPose === 'closed' : fold?.posture === 'closed' }" :tip="t('device.fold')" :aria-pressed="isDuo ? duoPose === 'closed' : fold?.posture === 'closed'" :disabled="selected()?.state !== 'booted'" @click="changeFold('closed')">
              <DeviceIcon name="fold" :size="16" />
            </UiButton>
            <UiButton variant="ghost" size="icon" :class="{ 'is-pressed': isDuo ? duoPose === 'opened' : fold?.posture === 'opened' }" :tip="t('device.unfold')" :aria-pressed="isDuo ? duoPose === 'opened' : fold?.posture === 'opened'" :disabled="selected()?.state !== 'booted'" @click="changeFold('opened')">
              <DeviceIcon name="unfold" :size="16" />
            </UiButton>
          </template>
          <template v-if="selected()?.platform === 'android'">
            <UiButton variant="ghost" size="icon" :tip="t('device.back')" @click="pressBack">
              <DeviceIcon name="chevron" :size="16" />
            </UiButton>
            <UiButton variant="ghost" size="icon" :tip="t('device.recents')" @click="pressRecents">
              <DeviceIcon name="square" :size="16" />
            </UiButton>
          </template>
          <UiButton variant="ghost" size="icon" :tip="t('device.rotate')" :disabled="selected()?.state !== 'booted'" @click="rotateDevice()">
            <DeviceIcon name="rotate" :size="16" />
          </UiButton>
          <span class="device-rail-divider" />
          <UiButton variant="ghost" size="icon" :tip="appearance === 'dark' ? t('device.light') : t('device.dark')" :disabled="selected()?.state !== 'booted'" @click="toggleAppearance">
            <DeviceIcon :name="appearance === 'dark' ? 'sun' : 'moon'" :size="16" />
          </UiButton>
          <div class="device-rail-pop">
            <UiButton variant="ghost" size="icon" :tip="t('device.textSize')" :disabled="selected()?.state !== 'booted'" @click="openRailMenu($event, 'text')">
              <DeviceIcon name="type" :size="16" />
            </UiButton>
            <Teleport to="body">
              <div v-if="textMenu" class="device-text-menu" role="menu" :style="{ top: `${menuAt.top}px`, left: `${menuAt.left}px` }">
                <button v-for="size in textSizes" :key="size" type="button" :aria-checked="textSize === size" @click="setTextSize(size)">
                  <DeviceIcon v-if="textSize === size" name="check" :size="14" />
                  <span v-else class="device-menu-gap" />
                  {{ t(`device.text.${size}`) }}
                </button>
              </div>
            </Teleport>
          </div>
          <UiButton variant="ghost" size="icon" :class="{ 'is-pressed': toolsOpen }" :tip="t('device.tools')" :aria-pressed="toolsOpen" @click="toolsOpen = !toolsOpen">
            <DeviceIcon name="sliders" :size="16" />
          </UiButton>
          <UiButton variant="ghost" size="icon" :tip="t('device.screenshot')" @click="saveShot">
            <DeviceIcon name="camera" :size="16" />
          </UiButton>
          <div class="device-rail-pop">
            <UiButton variant="ghost" size="icon" :tip="t('device.more')" @click="openRailMenu($event, 'more')">
              <DeviceIcon name="more" :size="16" />
            </UiButton>
            <Teleport to="body">
              <div v-if="moreMenu" class="device-text-menu" role="menu" :style="{ top: `${menuAt.top}px`, left: `${menuAt.left}px` }">
              <button v-if="placed === 'tab'" type="button" @click="openFloat">{{ t("device.float") }}</button>
              <button v-else type="button" @click="moreMenu = false; emit('dock')">{{ t("device.dock") }}</button>
              <button type="button" @click="moreMenu = false; emit('close')">{{ t("device.closePanel") }}</button>
              <button type="button" @click="moreMenu = false; power(false)">{{ t("device.powerOff") }}</button>
            </div>
            </Teleport>
          </div>
          <span class="device-rail-divider" />
          <UiButton variant="ghost" size="icon" :class="{ 'is-pressed': presentation === 'phone' }" :tip="axOverlay ? t('device.tools.overlay') : t('device.view3d')" :disabled="axOverlay" :aria-pressed="presentation === 'phone'" @click="showPhone">
            <DeviceIcon name="box" :size="16" />
          </UiButton>
          <UiButton variant="ghost" size="icon" :class="{ 'is-pressed': presentation === 'flat' }" :tip="t('device.viewFlat')" :aria-pressed="presentation === 'flat'" @click="showFlat">
            <DeviceIcon name="phone" :size="16" />
          </UiButton>
          <UiButton v-if="presentation === 'phone'" variant="ghost" size="icon" :tip="t('device.restoreView')" @click="restoreView">
            <DeviceIcon name="maximize" :size="16" />
          </UiButton>
        </aside>
      </div>
      <form v-if="keyboardOpen" class="device-text" @submit.prevent="submitText">
        <UiInput
          v-model="text"
          :placeholder="t('device.type')"
          :aria-label="t('device.type')"
          :disabled="selected()?.state !== 'booted'"
        />
      </form>
    </section>
    <DeviceTools
      v-if="toolsOpen && selected()"
      :device-id="selected()!.id"
      :platform="selected()!.platform"
      :appearance="appearance"
      :text-size="textSize"
      :orientation="facing"
      :hub-id="transportId(selected()!) ?? ''"
      :hub-host="selected()!.host || ''"
      :overlay="axOverlay"
      @update:overlay="axOverlay = $event"
      @close="toolsOpen = false"
      @appearance="setAppearance"
      @text-size="setTextSize"
      @orientation="rotateDevice"
    />
  </div>
</template>
