// @vitest-environment node
import { describe, expect, it } from "vitest";
import { projectsHomeAfterHostSwitch } from "./remote-target";

describe("projectsHomeAfterHostSwitch", () => {
  it("leaves the requirement home and other pages where they are", () => {
    expect(projectsHomeAfterHostSwitch("/projects")).toBeNull();
    expect(projectsHomeAfterHostSwitch("/inbox")).toBeNull();
    expect(projectsHomeAfterHostSwitch("/tasks/task-1")).toBeNull();
  });

  it("sends an open workbench back to the requirement home", () => {
    expect(projectsHomeAfterHostSwitch("/projects/req-1")).toBe("/projects");
    expect(projectsHomeAfterHostSwitch("/projects/req-1?tab=files")).toBe("/projects");
  });
});
