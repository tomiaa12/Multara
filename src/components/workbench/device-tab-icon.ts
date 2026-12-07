export type DevicePlatform = "ios" | "android";

export function devicePlatformOf(device: { id?: string; platform?: string } | null | undefined): DevicePlatform | undefined {
  if (!device) return undefined;
  if (device.platform === "ios" || device.platform === "android") return device.platform;
  if (device.id?.startsWith("ios:")) return "ios";
  if (device.id?.startsWith("android:") || device.id?.startsWith("avd:")) return "android";
  return undefined;
}

export function deviceTabIcon(
  device: "list" | { id?: string; platform?: string } | null | undefined,
): "apple" | "android" | "phone" {
  const platform = device && device !== "list" ? devicePlatformOf(device) : undefined;
  if (platform === "ios") return "apple";
  if (platform === "android") return "android";
  return "phone";
}
