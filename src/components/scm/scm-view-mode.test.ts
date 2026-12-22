// @vitest-environment happy-dom
import { beforeEach, describe, expect, test } from "vitest";
import { SCM_VIEW_MODE_KEY, scmViewModeState, setScmViewMode } from "./scm-view-mode";

describe("scm view mode", () => {
  beforeEach(() => {
    localStorage.removeItem(SCM_VIEW_MODE_KEY);
    setScmViewMode("list");
  });

  test("defaults to list", () => {
    expect(scmViewModeState().value).toBe("list");
  });

  test("persists tree globally for later Git panels", () => {
    setScmViewMode("tree");
    expect(localStorage.getItem(SCM_VIEW_MODE_KEY)).toBe("tree");
    expect(scmViewModeState().value).toBe("tree");
    expect(scmViewModeState(SCM_VIEW_MODE_KEY).value).toBe("tree");
  });
});
