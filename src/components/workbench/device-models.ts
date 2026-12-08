export type DeviceModelId = "iphone-18-pro" | "iphone-18-pro-max" | "ipad-pro-13-m5" | "iphone-duo";

export interface DeviceModelSource {
  id: DeviceModelId;
  url: string;
  accessoryUrl: string | null;
}

const modelUrls = import.meta.glob<string>("./models/*.glb", {
  eager: true,
  import: "default",
  query: "?url",
});

function urlFor(file: string) {
  const match = Object.entries(modelUrls).find(([path]) => path.endsWith(`/${file}`));
  return match?.[1] ?? null;
}

export function resolveDeviceModelId(platform: "ios" | "android", name: string): DeviceModelId | null {
  if (platform !== "ios") return null;
  if (/^iPhone Duo$/i.test(name)) return "iphone-duo";
  if (/^iPhone 18 Pro Max$/i.test(name)) return "iphone-18-pro-max";
  if (/^iPhone 18 Pro$/i.test(name)) return "iphone-18-pro";
  if (/^iPad Pro 13-inch \(M5\)$/i.test(name)) return "ipad-pro-13-m5";
  return null;
}

export function deviceModel(platform: "ios" | "android", name: string): DeviceModelSource | null {
  const id = resolveDeviceModelId(platform, name);
  if (!id) return null;
  const url = urlFor(`${id}.glb`);
  if (!url) return null;
  return {
    id,
    url,
    accessoryUrl: id === "ipad-pro-13-m5" ? urlFor("ipad-pro-13-m5-magic-keyboard.glb") : null,
  };
}
