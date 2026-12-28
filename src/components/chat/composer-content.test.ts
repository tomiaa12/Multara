// @vitest-environment node
import { describe, expect, test } from "vitest";
import {
  chipLabel,
  collectMentions,
  feishuRecipients,
  formatAgentPrompt,
  locatedChipPath,
  isOversizedInlineSelection,
  isPastedImage,
  MAX_INLINE_SELECTION_LINES,
  mentionIntentOf,
  nextMentionIntent,
  nodesWithPlanApproveChip,
  parseUserPromptNodes,
  titleSeedText,
  visiblePromptText,
  type ComposerNode,
} from "./composer-content";

const chip: ComposerNode = {
  type: "chip",
  id: "src/App.vue:1-2",
  path: "src/App.vue",
  startLine: 1,
  endLine: 2,
  text: "const a = 1;",
};

describe("feishu chips", () => {
  const person = (openId: string, label: string): ComposerNode => ({
    type: "chip",
    id: `feishu:inst:${openId}`,
    feishu: true,
    installationId: "inst",
    openId,
    label,
  });

  test("keeps the person out of entity citations and dedupes the same open id", () => {
    const nodes: ComposerNode[] = [
      person("ou_abcdef", "飞书用户 · abcdef"),
      { type: "text", value: " 你好 " },
      person("ou_abcdef", "飞书用户 · abcdef"),
      person("ou_other", "李四"),
    ];
    const prompt = formatAgentPrompt(nodes, { directMentions: true });
    expect(prompt).not.toContain("[实体引用]");
    expect(prompt).toContain("[飞书联系人]");
    expect(prompt).toContain("@飞书用户 · abcdef");
    const restored = parseUserPromptNodes(prompt).filter((node) => node.type === "chip" && "feishu" in node && node.feishu);
    expect(restored.map((node) => ("openId" in node ? node.openId : ""))).toEqual(["ou_abcdef", "ou_abcdef", "ou_other"]);
    expect(feishuRecipients(nodes).map((item) => item.openId)).toEqual(["ou_abcdef", "ou_other"]);
  });
});

describe("isPastedImage", () => {
  test("keeps clipboard images that were saved under their original filename", () => {
    expect(isPastedImage({
      name: "截图.png",
      mimeType: "image/png",
      path: "/tmp/multara-paste/abc.png",
    })).toBe(true);
    expect(isPastedImage({
      name: "截图.png",
      mimeType: "image/png",
      path: "/Users/a/Library/Application Support/com.multara.desktop/multara-paste/abc.png",
    })).toBe(true);
    expect(isPastedImage({ name: "notes.png", mimeType: "image/png", path: "/Users/a/notes.png" })).toBe(false);
  });
});

describe("parseUserPromptNodes", () => {
  test("keeps a chip in place when the user text contains the same label", () => {
    const nodes: ComposerNode[] = [
      { type: "text", value: "看 App.vue (1-2) 和 " },
      chip,
      { type: "text", value: " 这里" },
    ];
    const parsed = parseUserPromptNodes(formatAgentPrompt(nodes));
    expect(parsed.map((node) => node.type === "chip" ? "chip" : node.value)).toEqual([
      "看 App.vue (1-2) 和 ",
      "chip",
      " 这里",
    ]);
    expect(visiblePromptText(formatAgentPrompt(nodes))).toBe("看 App.vue (1-2) 和 App.vue (1-2) 这里");
  });

  test("still parses older prompts that have no placement marks", () => {
    const content = "[代码引用] src/App.vue:1-2\n```\nconst a = 1;\n```\n\n请看 App.vue (1-2)";
    const parsed = parseUserPromptNodes(content);
    expect(parsed.some((node) => node.type === "chip")).toBe(true);
    expect(visiblePromptText(content)).toContain("App.vue (1-2)");
  });

  test("uses a longer fence when chip text contains backtick fences", () => {
    const text = "```ts\nconst a = 1;\n```\n再来 ```` 四个";
    const nodes: ComposerNode[] = [
      { ...chip, text },
      { type: "text", value: " 看看" },
    ];
    const content = formatAgentPrompt(nodes);
    expect(content).toContain("\n`````\n");
    const parsed = parseUserPromptNodes(content);
    expect(parsed).toEqual([{ ...chip, text }, { type: "text", value: " 看看" }]);
  });

  test("keeps a file chip ahead of a folder whose name sits inside the filename", () => {
    const file: ComposerNode = {
      type: "chip",
      id: "sql/20261201_backfill_proof_of_address.sql:file",
      path: "sql/20261201_backfill_proof_of_address.sql",
      startLine: 0,
      endLine: 0,
      text: "",
    };
    const folder: ComposerNode = {
      type: "chip",
      id: "sql:folder",
      path: "sql",
      startLine: 0,
      endLine: 0,
      text: "",
      isDirectory: true,
    };
    const text = "参考其他sql,只给修复数据的sql";
    const content = formatAgentPrompt([file, folder, { type: "text", value: text }]);
    expect(parseUserPromptNodes(content)).toEqual([
      file,
      folder,
      { type: "text", value: text },
    ]);
  });

  test("emits path-only refs for folder and whole-file chips", () => {
    const folder: ComposerNode = { type: "chip", id: "docs:folder", path: "docs", startLine: 0, endLine: 0, text: "a.md\n```", isDirectory: true };
    const file: ComposerNode = { type: "chip", id: "README.md:file", path: "README.md", startLine: 0, endLine: 0, text: "# t\n```sh\nls\n```" };
    const content = formatAgentPrompt([folder, file]);
    expect(content).toContain("[文件夹] docs");
    expect(content).toContain("[文件] README.md");
    expect(content).not.toContain("```");
    expect(content).not.toContain("# t");
    expect(content).not.toContain("a.md");
    expect(parseUserPromptNodes(content)).toEqual([
      { ...folder, text: "" },
      { ...file, text: "" },
    ]);
  });

  test("titleSeedText prefers human text over UUID folder chip labels", () => {
    const folder: ComposerNode = {
      type: "chip",
      id: "uuid:folder",
      path: "/tmp/1a39df9c-6690-48a9-837c-8d620e66cb3c",
      startLine: 0,
      endLine: 0,
      text: "",
      isDirectory: true,
    };
    const content = formatAgentPrompt([
      folder,
      { type: "text", value: "这个账户美股期权开户页面进不去" },
    ]);
    expect(visiblePromptText(content).startsWith("1a39df9c-6690-48a9")).toBe(true);
    expect(titleSeedText(content)).toBe("这个账户美股期权开户页面进不去");
  });

  test("joins a workspace-relative chip to that workspace root", () => {
    const folder: ComposerNode = {
      type: "chip",
      id: "src:folder",
      path: "src",
      startLine: 0,
      endLine: 0,
      text: "",
      isDirectory: true,
      workspaceId: "ws-1",
    };
    const workspaces = [{ id: "ws-1", workPath: "/Users/tomiaa/Documents/work/pages", sourcePath: "/other" }];
    const content = formatAgentPrompt([folder, { type: "text", value: "看这里" }], { workspaces });
    expect(content).toContain("[文件夹] /Users/tomiaa/Documents/work/pages/src");
    expect(locatedChipPath({ path: "/Users/tomiaa/Documents/work", workspaceId: "" }, workspaces))
      .toBe("/Users/tomiaa/Documents/work");
  });

  test("keeps the project name after a root directory chip is sent", () => {
    const root: ComposerNode = {
      type: "chip",
      id: "ws:root",
      path: "",
      startLine: 0,
      endLine: 0,
      text: "opman-web-new",
      isDirectory: true,
      workspaceId: "ws-1",
    };
    const workspaces = [{
      id: "ws-1",
      workPath: "/Users/tomiaa/.multara/workspaces/496623bc-f766-4818-adcb-3b3c03ae94fb/2f182cb2-6e36-485a-941f-95ca5a653b38",
      sourcePath: "",
    }];
    const content = formatAgentPrompt([root, { type: "text", value: "看这个项目" }], { workspaces });
    const parsed = parseUserPromptNodes(content);
    expect(parsed[0]).toMatchObject({ isDirectory: true, text: "opman-web-new" });
    expect(parsed.filter((node) => node.type === "chip").map((node) => chipLabel(node))).toEqual(["opman-web-new"]);
    expect(visiblePromptText(content)).toContain("opman-web-new");
    expect(visiblePromptText(content)).not.toContain("2f182cb2-6e36-485a-941f-95ca5a653b38");
  });

  test("sends the workspace root when the chip path is empty", () => {
    const root: ComposerNode = {
      type: "chip",
      id: "ws:root",
      path: "",
      startLine: 0,
      endLine: 0,
      text: "pages",
      isDirectory: true,
      workspaceId: "ws-1",
    };
    const workspaces = [{ id: "ws-1", workPath: "/Users/tomiaa/Documents/work/pages", sourcePath: "" }];
    const content = formatAgentPrompt([root], { workspaces });
    expect(content).toContain("[文件夹] /Users/tomiaa/Documents/work/pages");
    expect(content).toContain("pages");
  });

  test("drops a bare name that does not match a workspace", () => {
    const folder: ComposerNode = {
      type: "chip",
      id: "work:folder",
      path: "work",
      startLine: 0,
      endLine: 0,
      text: "",
      isDirectory: true,
    };
    const content = formatAgentPrompt(
      [folder, { type: "text", value: "找一下" }],
      { workspaces: [{ id: "ws-1", sourcePath: "/Users/tomiaa/Documents/work/pages" }] },
    );
    expect(content).not.toContain("[文件夹]");
    expect(content).toContain("找一下");
  });

  test("still parses older whole-file and folder prompts that inlined content", () => {
    const content = "[文件夹] docs\n```\na.md\n```\n\n[文件] README.md\n```\n# t\n```";
    const parsed = parseUserPromptNodes(content);
    expect(parsed).toEqual([
      { type: "chip", id: "docs:folder", path: "docs", startLine: 0, endLine: 0, text: "a.md", isDirectory: true },
      { type: "chip", id: "README.md:file", path: "README.md", startLine: 0, endLine: 0, text: "# t" },
    ]);
  });

  test("oversized code selections emit path-range only", () => {
    const lines = Array.from({ length: MAX_INLINE_SELECTION_LINES + 1 }, (_, i) => `line ${i}`).join("\n");
    const big: ComposerNode = {
      type: "chip",
      id: "big.ts:1-401",
      path: "big.ts",
      startLine: 1,
      endLine: MAX_INLINE_SELECTION_LINES + 1,
      text: lines,
    };
    expect(isOversizedInlineSelection(lines, 1, MAX_INLINE_SELECTION_LINES + 1)).toBe(true);
    const content = formatAgentPrompt([big]);
    expect(content).toContain("[代码引用] big.ts:1-401");
    expect(content).not.toContain("line 0");
    expect(parseUserPromptNodes("[代码引用] big.ts:1-401")).toEqual([
      { type: "chip", id: "big.ts:1-401", path: "big.ts", startLine: 1, endLine: 401, text: "" },
    ]);
  });

  test("round-trips structured references with stable ids", () => {
    const nodes: ComposerNode[] = [
      { type: "text", value: "请让 " },
      {
        type: "chip",
        id: "agent:agent-42",
        referenceId: "agent-42",
        referenceKind: "agent",
        label: "Miku 助手",
      },
      { type: "text", value: " 处理" },
    ];
    const content = formatAgentPrompt(nodes, { directMentions: true });
    expect(content).toContain("[实体引用] agent agent-42 Miku%20%E5%8A%A9%E6%89%8B");
    expect(content).not.toContain("[指派要求]");
    expect(parseUserPromptNodes(content)).toEqual(nodes);
    expect(formatAgentPrompt(nodes)).toContain("[指派要求]");
    // 标题截取应走可见正文，不能以协议头开头
    expect(visiblePromptText(content)).toBe("请让 @Miku 助手 处理");
    expect(visiblePromptText(content).startsWith("[实体引用]")).toBe(false);
  });

  test("multiple mentions remain candidates and do not grant delegation authority", () => {
    const nodes: ComposerNode[] = [
      { type: "text", value: "找个能进页面的账号 " },
      { type: "chip", id: "agent:db", referenceKind: "agent", referenceId: "db", label: "测试库查询" },
      { type: "text", value: " " },
      { type: "chip", id: "agent:logs", referenceKind: "agent", referenceId: "logs", label: "测试日志" },
    ];
    for (const directMentions of [true, false]) {
      const content = formatAgentPrompt(nodes, { directMentions });
      expect(content).toContain("[实体引用] agent db ");
      expect(content).toContain("[实体引用] agent logs ");
      expect(content).not.toContain("你是负责人");
      expect(parseUserPromptNodes(content)).toEqual(nodes);
      if (!directMentions) {
        expect(content).toContain("尚未派发");
        expect(content).toContain("仅参考就不要派");
      }
    }
  });

  test("round-trips a squad mention", () => {
    const nodes: ComposerNode[] = [
      { type: "text", value: "请 " },
      {
        type: "chip",
        id: "squad:sq-1",
        referenceId: "sq-1",
        referenceKind: "squad",
        label: "审查小队",
      },
      { type: "text", value: " 看一下" },
    ];
    const content = formatAgentPrompt(nodes, { directMentions: true });
    expect(content).toContain("[实体引用] squad sq-1 ");
    expect(parseUserPromptNodes(content)).toEqual(nodes);
    expect(visiblePromptText(content)).toBe("请 @审查小队 看一下");
    expect(collectMentions(nodes)).toEqual([{ kind: "squad", id: "sq-1", intent: "auto" }]);
  });

  test("round-trips a workflow mention", () => {
    const nodes: ComposerNode[] = [
      { type: "text", value: "改一下 " },
      {
        type: "chip",
        id: "workflow:wf-1",
        referenceId: "wf-1",
        referenceKind: "workflow",
        label: "建仓",
      },
    ];
    const content = formatAgentPrompt(nodes, { directMentions: true });
    expect(content).toContain("[实体引用] workflow wf-1 ");
    expect(parseUserPromptNodes(content)).toEqual(nodes);
    expect(visiblePromptText(content)).toContain("建仓");
  });

  test("round-trips an automation mention", () => {
    const nodes: ComposerNode[] = [
      { type: "text", value: "改一下 " },
      {
        type: "chip",
        id: "automation:auto-1",
        referenceId: "auto-1",
        referenceKind: "automation",
        label: "日报",
      },
    ];
    const content = formatAgentPrompt(nodes, { directMentions: true });
    expect(content).toContain("[实体引用] automation auto-1 ");
    expect(parseUserPromptNodes(content)).toEqual(nodes);
    expect(visiblePromptText(content)).toContain("日报");
  });
});

describe("mention intent", () => {
  test("cycles auto, do, and ref", () => {
    expect(nextMentionIntent("auto")).toBe("do");
    expect(nextMentionIntent("do")).toBe("ref");
    expect(nextMentionIntent("ref")).toBe("auto");
  });

  test("defaults missing or unknown intent to auto", () => {
    expect(mentionIntentOf({
      type: "chip",
      id: "agent:a1",
      referenceId: "a1",
      referenceKind: "agent",
      label: "甲",
    })).toBe("auto");
    expect(mentionIntentOf({
      type: "chip",
      id: "agent:a1",
      referenceId: "a1",
      referenceKind: "agent",
      label: "甲",
      intent: "do",
    })).toBe("do");
  });

  test("collects only agent and squad mentions with their intent", () => {
    const nodes: ComposerNode[] = [
      { type: "text", value: "请 " },
      {
        type: "chip",
        id: "agent:a1",
        referenceId: "a1",
        referenceKind: "agent",
        label: "甲",
        intent: "do",
      },
      {
        type: "chip",
        id: "squad:s1",
        referenceId: "s1",
        referenceKind: "squad",
        label: "小队",
      },
      {
        type: "chip",
        id: "skill:k1",
        referenceId: "k1",
        referenceKind: "skill",
        label: "技能",
      },
    ];
    expect(collectMentions(nodes)).toEqual([
      { kind: "agent", id: "a1", intent: "do" },
      { kind: "squad", id: "s1", intent: "auto" },
    ]);
  });

  test("keeps the assignment block when mentions are not sent as structured payload", () => {
    const nodes: ComposerNode[] = [
      {
        type: "chip",
        id: "agent:a1",
        referenceId: "a1",
        referenceKind: "agent",
        label: "甲",
        intent: "ref",
      },
    ];
    const content = formatAgentPrompt(nodes);
    expect(content).toContain("[指派要求]");
    expect(content).toContain("agent:a1:甲");
    expect(formatAgentPrompt(nodes, { directMentions: true })).not.toContain("[指派要求]");
  });
});

describe("nodesWithPlanApproveChip", () => {
  test("turns the approve prefix into a chip and leaves the title", () => {
    expect(nodesWithPlanApproveChip("批准计划：修登录", "m1", "批准计划")).toEqual([
      { type: "chip", id: "plan-approve:m1", planAction: "approve", label: "批准计划：" },
      { type: "text", value: "修登录" },
    ]);
  });

  test("leaves ordinary text alone", () => {
    expect(nodesWithPlanApproveChip("先这样", "m1", "批准计划")).toEqual([
      { type: "text", value: "先这样" },
    ]);
  });
});
