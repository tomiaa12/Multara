import { deviceHubBase } from "../../services/backend";
import { isWebClient } from "../../services/runtime-env";

export interface DeviceAxElement {
  id: string;
  label: string;
  role: string;
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface DeviceEventLogEntry {
  id: number;
  timestamp: string;
  kind: string;
  summary: string;
}

export interface DeviceForeground {
  id: string;
  pid?: number;
}

const AX_LIMIT = 500;

async function hubBase(host?: string) {
  const local = await deviceHubBase(host || null);
  if (isWebClient() && !host) return `${location.origin}/__multara/device-hub`;
  return local.replace(/\/$/, "");
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

function numberOr(value: unknown, fallback: number) {
  return typeof value === "number" && Number.isFinite(value) ? value : fallback;
}

function flattenIos(roots: readonly unknown[]): DeviceAxElement[] {
  const first = roots[0];
  const rootFrame = isRecord(first) && isRecord(first.frame) ? first.frame : null;
  const screenWidth = Math.max(1, numberOr(rootFrame?.width, 1));
  const screenHeight = Math.max(1, numberOr(rootFrame?.height, 1));
  const elements: DeviceAxElement[] = [];
  const visit = (node: unknown, path: string) => {
    if (elements.length >= AX_LIMIT || !isRecord(node) || !isRecord(node.frame)) return;
    const frame = node.frame;
    const width = numberOr(frame.width, 0);
    const height = numberOr(frame.height, 0);
    const covers = Math.abs(width - screenWidth) < 0.5 && Math.abs(height - screenHeight) < 0.5;
    if (!covers && width > 0 && height > 0) {
      elements.push({
        id: typeof node.AXUniqueId === "string" ? node.AXUniqueId : path,
        label: typeof node.AXLabel === "string" ? node.AXLabel : "",
        role: typeof node.type === "string" ? node.type : "",
        x: numberOr(frame.x, 0) / screenWidth,
        y: numberOr(frame.y, 0) / screenHeight,
        width: width / screenWidth,
        height: height / screenHeight,
      });
    }
    const children = Array.isArray(node.children) ? node.children : [];
    children.forEach((child, index) => visit(child, `${path}.${index}`));
  };
  roots.forEach((root, index) => visit(root, String(index)));
  return elements;
}

function flattenAndroid(payload: unknown): DeviceAxElement[] {
  if (!isRecord(payload) || !Array.isArray(payload.nodes)) return [];
  const nodes = payload.nodes.filter((node): node is Record<string, unknown> => isRecord(node) && isRecord(node.bounds));
  const root = nodes[0]?.bounds as Record<string, unknown> | undefined;
  const screenWidth = Math.max(1, numberOr(root?.right, 1));
  const screenHeight = Math.max(1, numberOr(root?.bottom, 1));
  return nodes.slice(1).flatMap((node) => {
    const bounds = node.bounds as Record<string, unknown>;
    const left = numberOr(bounds.left, 0);
    const top = numberOr(bounds.top, 0);
    const width = (numberOr(bounds.right, left) - left) / screenWidth;
    const height = (numberOr(bounds.bottom, top) - top) / screenHeight;
    const text = typeof node.text === "string" ? node.text : "";
    const description = typeof node.contentDescription === "string" ? node.contentDescription : "";
    const label = text || description;
    if (width >= 0.95 && height >= 0.9) return [];
    if (!label && node.clickable !== true) return [];
    const className = typeof node.className === "string" ? node.className : "";
    return [{
      id: String(node.id ?? ""),
      label,
      role: className.split(".").at(-1) ?? "",
      x: left / screenWidth,
      y: top / screenHeight,
      width,
      height,
    }];
  });
}

async function hubUrl(platform: "ios" | "android", path: string, query?: Record<string, string>, host?: string) {
  const base = await hubBase(host);
  const vendor = platform === "ios" ? "serve-sim" : "serve-emu";
  const search = query ? `?${new URLSearchParams(query)}` : "";
  return `${base}/vendor/${vendor}${path}${search}`;
}

function extractPng(bytes: Uint8Array) {
  for (let i = 0; i + 8 < bytes.length; i += 1) {
    if (bytes[i] === 0x89 && bytes[i + 1] === 0x50 && bytes[i + 2] === 0x4e && bytes[i + 3] === 0x47) {
      return bytes.slice(i);
    }
  }
  return bytes;
}

export async function captureHubScreenshot(platform: "ios" | "android", hubId: string, host?: string) {
  const url = await hubUrl(platform, "/api/screenshot", { device: hubId }, host);
  const response = await fetch(url, { method: "POST" });
  if (!response.ok) throw new Error(String(response.status));
  const png = extractPng(new Uint8Array(await response.arrayBuffer()));
  return new Blob([new Uint8Array(png)], { type: "image/png" });
}

export type AndroidFoldPosture = "closed" | "opened";

export interface AndroidFoldState {
  supported: boolean;
  posture: "closed" | "half_opened" | "opened" | "flipped" | "tent" | null;
  hingeAngle: number | null;
}

export async function readAndroidFold(hubId: string, signal?: AbortSignal, host?: string) {
  return requestAndroidFold(hubId, undefined, signal, host);
}

export async function setAndroidFold(hubId: string, posture: AndroidFoldPosture, signal?: AbortSignal, host?: string) {
  return requestAndroidFold(hubId, posture, signal, host);
}

async function requestAndroidFold(hubId: string, posture?: AndroidFoldPosture, signal?: AbortSignal, host?: string) {
  const url = await hubUrl("android", "/api/fold", { device: hubId }, host);
  const response = await fetch(url, {
    method: posture ? "POST" : "GET",
    cache: "no-store",
    signal,
    ...(posture ? { headers: { "content-type": "application/json" }, body: JSON.stringify({ posture }) } : {}),
  });
  if (!response.ok) throw new Error(String(response.status));
  const payload: unknown = await response.json();
  if (!isRecord(payload) || payload.ok !== true || !isRecord(payload.fold)) throw new Error("fold");
  const { supported, posture: nextPosture, hingeAngle } = payload.fold;
  const postures = ["closed", "half_opened", "opened", "flipped", "tent"];
  if (
    typeof supported !== "boolean"
    || (nextPosture !== null && (typeof nextPosture !== "string" || !postures.includes(nextPosture)))
    || (hingeAngle !== null && (typeof hingeAngle !== "number" || !Number.isFinite(hingeAngle)))
  ) throw new Error("fold");
  return {
    supported,
    posture: nextPosture as AndroidFoldState["posture"],
    hingeAngle: hingeAngle as number | null,
  };
}

export async function fetchDeviceAxTree(platform: "ios" | "android", hubId: string, signal?: AbortSignal, host?: string) {
  const url = platform === "ios"
    ? await hubUrl(platform, `/helper/${encodeURIComponent(hubId)}/ax`, undefined, host)
    : await hubUrl(platform, "/api/accessibility", { device: hubId }, host);
  const response = await fetch(url, { cache: "no-store", signal });
  if (!response.ok) throw new Error(String(response.status));
  const payload: unknown = await response.json();
  return platform === "ios"
    ? flattenIos(Array.isArray(payload) ? payload : [])
    : flattenAndroid(payload);
}

function openEvents(url: string, onMessage: (data: unknown) => void) {
  const source = new EventSource(url);
  source.addEventListener("message", (event) => {
    try {
      onMessage(JSON.parse(String(event.data)));
    } catch {
      /* ignore a bad event */
    }
  });
  return () => source.close();
}

function toEntry(raw: unknown): DeviceEventLogEntry | null {
  if (!isRecord(raw) || typeof raw.id !== "number") return null;
  return {
    id: raw.id,
    timestamp: typeof raw.timestamp === "string" ? raw.timestamp : "",
    kind: typeof raw.kind === "string" ? raw.kind : "",
    summary: typeof raw.summary === "string" ? raw.summary : typeof raw.msg === "string" ? raw.msg : "",
  };
}

export async function subscribeDeviceEventLog(
  hubId: string,
  onEvents: (entries: DeviceEventLogEntry[], reset: boolean) => void,
  host?: string,
) {
  const url = await hubUrl("ios", "/api/event-log/events", { device: hubId, limit: "100" }, host);
  return openEvents(url, (data) => {
    if (!isRecord(data)) return;
    if (Array.isArray(data.events)) {
      onEvents(data.events.flatMap((raw) => toEntry(raw) ?? []), true);
      return;
    }
    const entry = toEntry(data.event);
    if (entry) onEvents([entry], false);
  });
}

export async function subscribeDeviceForeground(hubId: string, onChange: (app: DeviceForeground | null) => void, host?: string) {
  const url = await hubUrl("ios", "/appstate", { device: hubId }, host);
  return openEvents(url, (data) => {
    if (!isRecord(data)) return;
    if (data.bundleId === null || data.bundleId === "") {
      onChange(null);
      return;
    }
    if (typeof data.bundleId !== "string") return;
    onChange({
      id: data.bundleId,
      ...(typeof data.pid === "number" ? { pid: data.pid } : {}),
    });
  });
}
