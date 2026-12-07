import { reactive } from "vue";

export interface FloatedDevice {
  id: string;
  name: string;
  platform: "ios" | "android";
}

/** 小窗跟软件走，不跟某个环境。回到标签时由当前环境自己的标签栏接住。 */
export const deviceFloat = reactive({
  device: null as FloatedDevice | null,
  pendingDock: null as FloatedDevice | null,
});

export function floatDevice(device: FloatedDevice) {
  deviceFloat.pendingDock = null;
  deviceFloat.device = device;
}

export function closeDeviceFloat() {
  deviceFloat.device = null;
}

export function dockDeviceFloat() {
  const device = deviceFloat.device;
  if (!device) return;
  deviceFloat.device = null;
  deviceFloat.pendingDock = device;
}

export function takeDockedDevice() {
  const device = deviceFloat.pendingDock;
  deviceFloat.pendingDock = null;
  return device;
}
