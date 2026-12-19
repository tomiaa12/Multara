import { expect, it } from "vitest";
import { locale, LOCALES } from "../../i18n";
import { drivePrompt, fresh, linkedScreens, type Run } from "./runner";
import { qaBrief } from "./briefs";
import { defaultGoal, labels } from "./words";

it("matches findings to numbered captures, excluding the initial browser frame", () => {
  const steps = ["open", "01.png", "05.png", "07.png", "08.png"].map(
    (action) => ({ id: action, action, logs: [], tree: "" }),
  );
  expect(linkedScreens({ screens: ["05", "07.png", 8] }, steps)).toEqual([
    2, 3, 4,
  ]);
  expect(linkedScreens({ screen: "01" }, steps)).toEqual([1]);
  expect(linkedScreens({ screen: "missing" }, steps)).toEqual([]);
});

it("localizes the map, test goal and outgoing instructions without translating commands", () => {
  const before = locale.value;
  const greetings = new Set<string>();
  try {
    for (const lang of LOCALES) {
      locale.value = lang;
      const prompt = drivePrompt(fresh(), {
        device: "web",
        id: "local",
      } as Run);
      greetings.add(prompt.split("\n")[0]);
      expect(prompt).toContain(defaultGoal());
      expect(prompt).toContain("multara web snapshot web:local");
      expect(prompt).toContain("multara web tap web:local X Y");
      expect(prompt).toContain('multara web fill web:local "@eN=text"');
      for (const platform of ["android", "ios"]) {
        const mobile = drivePrompt({ ...fresh(), platform }, { device: platform + ":local" } as Run);
        expect(mobile).toContain('multara device gesture "' + platform + ':local" tap X Y');
        expect(mobile).toContain('"@eN" "text" --settle');
        expect(mobile).toContain('"score": 7');
        expect(mobile).toContain("Mission: run the test written when this test was created");
        expect(mobile).toContain("A blocked step is a finding, not the end of the test.");
        expect(mobile).toContain("Never use a real e-mail");
        expect(mobile).not.toContain("passed|blocked|failed");
        expect(mobile).not.toContain("Never accept terms");
        expect(mobile).not.toContain("不代为同意协议");
        expect(prompt).toContain("SINCE THE LAST SCREENSHOT");
      }
      expect(labels()["App map"]).toBeTruthy();
    }
    expect(greetings.size).toBe(5);
  } finally {
    locale.value = before;
  }
});

it("sends the tester brief documents, including a named extra brief", () => {
  expect(qaBrief()).toContain("# Mission: run the test written when this test was created");
  expect(qaBrief()).toContain("Follow\nthat content");
  expect(qaBrief("briefs/map.md")).toContain("Brief: map every screen of the app");
  expect(qaBrief("reproduce.md")).toContain("Brief: reproduce one reported bug");
  const prompt = drivePrompt({ ...fresh(), mode: "briefs/improve.md" }, {
    device: "web",
    id: "local",
  } as Run);
  expect(prompt).toContain("Brief: improvement report from one walkthrough");
});

it("puts the create-dialog test content ahead of the exploration brief", () => {
  const before = locale.value;
  locale.value = "zh-CN";
  try {
    const goal = "打开页面\n登录 输入 100 + 8 位数字的手机号\n验证码默认是 123456\n登录即可";
    const prompt = drivePrompt({ ...fresh(), goal }, {
      device: "web",
      id: "local",
    } as Run);
    expect(prompt).toContain("按 AGENT_BRIEF.md 测试");
    expect(prompt).toContain("要测的内容以创建测试时填写的为准");
    expect(prompt).toContain("测试内容:\n" + goal);
    expect(prompt.indexOf(goal)).toBeLessThan(prompt.indexOf("# Mission:"));
    expect(prompt).toContain("Do not keep exploring after the written test is done.");
  } finally {
    locale.value = before;
  }
});
