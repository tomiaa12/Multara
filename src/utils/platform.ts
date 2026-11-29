import { inTauri } from "../services/runtime-env";

const APPLE_PLATFORM = /Mac|iPhone|iPad|iPod/;
const MAC = /Mac/;
const WINDOWS = /Win/;

function platform() {
  return typeof navigator === "undefined" ? "" : navigator.platform ?? "";
}

/** 快捷键文案用 ⌘：Mac、iPhone，以及把自己报成 Mac 的 iPad */
export function isApplePlatform(): boolean {
  if (typeof navigator === "undefined") return false;
  return APPLE_PLATFORM.test(platform()) || (navigator.maxTouchPoints > 1 && MAC.test(navigator.userAgent));
}

/** 桌面端 macOS 窗口（红绿灯留白等）；网页设备上不成立 */
export function isDesktopMac(): boolean {
  return inTauri() && MAC.test(platform());
}

/** 桌面端 Windows 窗口（自绘窗口按钮）；网页设备上不成立 */
export function isDesktopWindows(): boolean {
  return inTauri() && WINDOWS.test(platform());
}
