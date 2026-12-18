import { expect, it } from "vitest";
import { envGap, installRequest, requiredEngines, type WebEnv } from "./environment";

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

it("tells the assistant the only directory the app will load", () => {
  const text = installRequest("/data/playwright", "Playwright", (line) => line);
  expect(text).toContain("/data/playwright");
  expect(text).toContain("npm install playwright@1.64.1");
  expect(text).toContain("npx playwright install chromium webkit");
});
