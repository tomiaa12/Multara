import { ref } from "vue";
import { getCursorHttp1ForAgent, setCursorHttp1ForAgent } from "../../services/backend";
import type { SelectOption } from "../ui/select-types";

export type CursorHttpVersion = "http2" | "http1";

/** Cursor CLI 的 network.useHttp1ForAgent 只区分这两种 */
export const CURSOR_HTTP_OPTIONS: SelectOption<CursorHttpVersion>[] = [
  { value: "http2", label: "HTTP/2" },
  { value: "http1", label: "HTTP/1.1" },
];

/** 全局只有一份配置，所有失败卡片共用，改一处其余跟着变 */
export const cursorHttp = ref<CursorHttpVersion>();
export const cursorHttpBusy = ref(false);

const toVersion = (http1: boolean): CursorHttpVersion => (http1 ? "http1" : "http2");

export async function loadCursorHttp() {
  if (cursorHttpBusy.value) return;
  try {
    const enabled = await getCursorHttp1ForAgent();
    if (!cursorHttpBusy.value) cursorHttp.value = toVersion(enabled);
  } catch {
    cursorHttp.value ??= "http2";
  }
}

export async function saveCursorHttp(version: CursorHttpVersion) {
  cursorHttpBusy.value = true;
  try {
    cursorHttp.value = toVersion(await setCursorHttp1ForAgent(version === "http1"));
    return CURSOR_HTTP_OPTIONS.find((option) => option.value === cursorHttp.value)!.label;
  } finally {
    cursorHttpBusy.value = false;
  }
}
