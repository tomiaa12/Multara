// @vitest-environment node
import { describe, expect, it } from "vitest";
import { resolveDeviceModelId } from "./device-models";

describe("设备网格", () => {
  it("按模拟器名字选苹果模型", () => {
    expect(resolveDeviceModelId("ios", "iPhone 18 Pro")).toBe("iphone-18-pro");
    expect(resolveDeviceModelId("ios", "iPhone 18 Pro Max")).toBe("iphone-18-pro-max");
    expect(resolveDeviceModelId("ios", "iPad Pro 13-inch (M5)")).toBe("ipad-pro-13-m5");
    expect(resolveDeviceModelId("ios", "iPhone Duo")).toBe("iphone-duo");
    expect(resolveDeviceModelId("ios", "iPhone 17")).toBeNull();
    expect(resolveDeviceModelId("android", "iPhone 18 Pro")).toBeNull();
  });
});
