import { expect, it } from "vitest";
import {
  downloadPercent,
  envGap,
  formatBytes,
  installFeedText,
  installHistory,
  installPercent,
  installRequest,
  pushInstallNote,
  requiredEngines,
  type InstallFeed,
  type InstallMeter,
  type WebEnv,
} from "./environment";

const ready: WebEnv = {
  node: true,
  playwright: true,
  browsers: ["chromium", "webkit"],
  maestro: true,
  home: "/tmp/playwright",
};

function gap(
  patch: Partial<Parameters<typeof envGap>[0]> & { env?: WebEnv | null },
) {
  return envGap({
    checking: false,
    failed: false,
    platform: "web",
    mode: "AGENT_BRIEF.md",
    engines: ["chromium"],
    env: ready,
    booted: 1,
    ...patch,
  });
}

it("requires chromium by default and webkit for safari personas", () => {
  expect(requiredEngines("", [])).toEqual(["chromium"]);
  expect(requiredEngines("webkit", [])).toEqual(["webkit"]);
  expect(
    requiredEngines("", ["iPhone SE, Safari (WebKit)", "Pixel 7, Chrome (Chromium)"]),
  ).toEqual(["webkit", "chromium"]);
});

it("blocks a new web test until node, playwright and the browser exist", () => {
  expect(gap({ checking: true })).toBe("checking");
  expect(gap({ failed: true, env: null })).toBe("unavailable");
  expect(gap({ env: { ...ready, node: false, playwright: false } })).toBe("node");
  expect(gap({ env: { ...ready, playwright: false } })).toBe("playwright");
  expect(gap({ env: { ...ready, browsers: [] } })).toBe("browser");
  expect(gap({})).toBeNull();
});

it("blocks an app test without a booted device, and ECR without maestro", () => {
  expect(gap({ platform: "android", booted: 0 })).toBe("device");
  expect(gap({ platform: "ios", booted: 1 })).toBeNull();
  expect(
    gap({ platform: "android", mode: "ECR", env: { ...ready, maestro: false } }),
  ).toBe("maestro");
});

it("shows download size in place and keeps the earlier log", () => {
  let feed: InstallFeed = { lines: [], live: "" };
  const note = (next: Parameters<typeof pushInstallNote>[1]) => {
    feed = pushInstallNote(feed, next, (phase) => phase);
  };
  note({ kind: "phase", phase: "browsers" });
  note({ kind: "phase", phase: "browsers" });
  note({ kind: "line", text: "Downloading Chromium" });
  note({ kind: "line", text: "Chromium · 4.1 MB", replace: true });
  note({ kind: "line", text: "Chromium · 8.0 MB", replace: true });
  note({ kind: "line", text: "   " });
  expect(feed.lines).toEqual(["browsers", "Downloading Chromium"]);
  expect(feed.live).toBe("Chromium · 8.0 MB");
  expect(installHistory(feed)).toBe("browsers\nDownloading Chromium");
  expect(installFeedText(feed)).toBe(
    "browsers\nDownloading Chromium\nChromium · 8.0 MB",
  );
});

it("turns received bytes and finished steps into two percents", () => {
  const meter: InstallMeter = {
    kind: "meter",
    phase: "download",
    label: "Chromium",
    received: 6_600_000,
    total: 168_000_000,
    steps: [
      { label: "Playwright", state: "done", received: 0, total: 0 },
      { label: "Chromium", state: "run", received: 6_600_000, total: 168_000_000 },
      { label: "WebKit", state: "wait", received: 0, total: 0 },
    ],
  };
  expect(downloadPercent(meter)).toBe(4);
  expect(installPercent(meter)).toBe(35);
  expect(formatBytes(6_600_000)).toBe("6.3 MB");
  expect(downloadPercent({ ...meter, phase: "package", total: 0 })).toBeNull();
  expect(installPercent({ ...meter, phase: "package" })).toBeNull();
  expect(downloadPercent({ ...meter, phase: "extract" })).toBe(100);
});

it("tells the assistant the only directory the app will load", () => {
  const text = installRequest("/data/playwright", "Playwright", (line) => line);
  expect(text).toContain("/data/playwright");
  expect(text).toContain("npm install playwright@1.64.1");
  expect(text).toContain("npx playwright install chromium webkit");
});
