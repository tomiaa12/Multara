import { describe, expect, it } from "vitest";
import { t } from "../../i18n";
import { adminActionMessage } from "./remote-admin-toast";

const device = { id: "d1", name: "手机" };

describe("adminActionMessage", () => {
  it("配对：批准带角色，拒绝不带", () => {
    const accept = adminActionMessage({ device, action: "pair_confirm", target: { accept: true, deviceName: "iPad", groupName: "开发者" } });
    expect(accept).toContain("手机");
    expect(accept).toContain("iPad");
    expect(accept).toContain("开发者");
    const reject = adminActionMessage({ device, action: "pair_confirm", target: { accept: false, deviceName: "iPad" } });
    expect(reject).toBe(t("remote.adminAction.pairReject", { device: "手机", name: "iPad", group: "", summary: "", permission: "" }));
    expect(reject).not.toBe(accept);
  });

  it("审批：批准与拒绝文案不同，带操作摘要", () => {
    const base = { device, action: "approval_decide" };
    const approve = adminActionMessage({ ...base, target: { approve: true, deviceName: "笔记本", summary: "git_push" } });
    const reject = adminActionMessage({ ...base, target: { approve: false, deviceName: "笔记本", summary: "git_push" } });
    expect(approve).toContain("git_push");
    expect(approve).not.toBe(reject);
  });

  it("权限申请：拒绝与留给本机文案不同", () => {
    const base = { device, action: "request_decide" };
    const reject = adminActionMessage({ ...base, target: { action: "reject", deviceName: "平板", permission: "fileWrite" } });
    const defer = adminActionMessage({ ...base, target: { action: "defer", deviceName: "平板", permission: "fileWrite" } });
    expect(reject).not.toBe(defer);
    expect(defer).toContain("平板");
  });

  it("认不出的动作或空事件不出消息", () => {
    expect(adminActionMessage({ device, action: "unknown" })).toBe("");
    expect(adminActionMessage(null)).toBe("");
    expect(adminActionMessage(undefined)).toBe("");
  });
});
