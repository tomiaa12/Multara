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

export type InstallNote =
  | { kind: "phase"; phase: string }
  | { kind: "line"; text: string; replace?: boolean };

export type InstallFeed = { lines: string[]; live: string };

/** 安装日志：阶段和普通输出往下接，带 replace 的一行留在末尾原地更新。 */
export function pushInstallNote(
  feed: InstallFeed,
  note: InstallNote,
  label: (phase: string) => string,
): InstallFeed {
  if (note.kind === "phase") {
    const text = label(note.phase).trim();
    const lines = feed.live ? [...feed.lines, feed.live] : [...feed.lines];
    if (!text || lines[lines.length - 1] === text) return { lines: lines.slice(-20), live: "" };
    return { lines: [...lines, text].slice(-20), live: "" };
  }
  const text = note.text.trim();
  if (!text) return feed;
  if (note.replace) return { lines: feed.lines, live: text };
  if (feed.lines[feed.lines.length - 1] === text) return feed;
  return { lines: [...feed.lines, text].slice(-20), live: feed.live };
}

export function installStatus(feed: InstallFeed) {
  return feed.live || feed.lines[feed.lines.length - 1] || "";
}

export function installFeedText(feed: InstallFeed) {
  return [...feed.lines, feed.live].filter(Boolean).join("\n");
}

export function installHistory(feed: InstallFeed) {
  const lines = feed.live ? feed.lines : feed.lines.slice(0, -1);
  return lines.join("\n");
}

export type InstallStep = {
  label: string;
  state: "wait" | "run" | "done";
  received: number;
  total: number;
};

export type InstallMeter = {
  kind: "meter";
  phase: "package" | "download" | "extract" | "check";
  label: string;
  received: number;
  total: number;
  steps: InstallStep[];
};

/** 有总大小时给出 0–100；还不知道总大小时返回 null，界面用不确定进度。 */
export function downloadPercent(meter: InstallMeter): number | null {
  if (meter.phase === "extract") return 100;
  if (meter.phase !== "download" || meter.total <= 0) return null;
  return Math.max(0, Math.min(100, Math.round((meter.received / meter.total) * 100)));
}

/** 已完成的步骤算 1，正在下载的步骤按已写入字节 / 总大小计入。 */
export function installPercent(meter: InstallMeter): number | null {
  if (meter.phase === "package" || !meter.steps.length) return null;
  const sum = meter.steps.reduce((acc, step) => {
    if (step.state === "done") return acc + 1;
    if (step.state === "run" && meter.phase === "extract" && step.label === meter.label)
      return acc + 1;
    if (step.state === "run" && step.total > 0)
      return acc + Math.min(1, step.received / step.total);
    return acc;
  }, 0);
  return Math.max(0, Math.min(100, Math.round((sum / meter.steps.length) * 100)));
}

export function formatBytes(bytes: number) {
  if (!Number.isFinite(bytes) || bytes < 0) return "0 MB";
  if (bytes < 1024 * 1024) return `${Math.max(1, Math.round(bytes / 1024))} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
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
