export type WebEnv = {
  node: boolean;
  playwright: boolean;
  browsers: string[];
  maestro: boolean;
  home: string;
};

export type EnvGap =
  | "checking"
  | "unavailable"
  | "node"
  | "playwright"
  | "browser"
  | "device"
  | "maestro";

/** 未指定浏览器时，画像名称里带 WebKit 的用 Safari，其余用 Chromium。 */
export function requiredEngines(engine: string, personaNames: string[]) {
  if (engine === "chromium" || engine === "webkit") return [engine];
  if (!personaNames.length) return ["chromium"];
  return [
    ...new Set(
      personaNames.map((name) => (/webkit/i.test(name) ? "webkit" : "chromium")),
    ),
  ];
}

export function envGap(input: {
  checking: boolean;
  failed: boolean;
  platform: string;
  mode: string;
  engines: string[];
  env: WebEnv | null;
  booted: number;
}): EnvGap | null {
  if (input.checking) return "checking";
  if (input.failed || !input.env) return "unavailable";
  if (input.platform === "web") {
    if (!input.env.node) return "node";
    if (!input.env.playwright) return "playwright";
    if (input.engines.some((engine) => !input.env?.browsers.includes(engine)))
      return "browser";
    return null;
  }
  if (input.mode === "ECR" && (!input.env.node || !input.env.maestro))
    return "maestro";
  if (input.booted < 1) return "device";
  return null;
}

export function installRequest(
  home: string,
  missing: string,
  line: (text: string) => string,
) {
  return [
    line(
      "Install the missing web test environment, then tell me to recheck from the Testing menu.",
    ),
    line("Missing:") + " " + missing,
    line("Load Playwright only from this directory:"),
    home,
    line("In that directory run:"),
    "npm install playwright@1.64.1 --no-fund --no-audit",
    line("Then install the browsers:"),
    "npx playwright install chromium webkit",
    line(
      "Do not install it anywhere else. Node.js must be visible to the desktop app.",
    ),
  ].join("\n");
}
