// @vitest-environment node
import { expect, it } from "vitest";
import { groupScreens, type GroupPersona } from "./group";

function tree(
  nodes: [kind: string, text: string, tap: boolean][],
) {
  const body = nodes
    .map(
      ([kind, text, tap], i) =>
        `<node class="android.view.${kind}" package="app" text="${text}" content-desc="" resource-id="" clickable="${tap}" bounds="[0,${i * 100}][500,${i * 100 + 90}]"/>`,
    )
    .join("");
  return `<?xml version="1.0"?><hierarchy><node class="android.widget.FrameLayout" package="app" bounds="[0,0][1080,1920]">${body}</node></hierarchy>`;
}

const HOME_EN = tree([
  ["View", "Home", false],
  ["Button", "Send", true],
  ["Button", "Receive", true],
  ["Button", "Settings", true],
]);
const HOME_JA = tree([
  ["View", "ホーム", false],
  ["Button", "送信", true],
  ["Button", "受信", true],
  ["Button", "設定", true],
]);
const FORM_EN = tree([
  ["View", "Write to us", false],
  ["EditText", "Message", true],
  ["EditText", "Email", true],
  ["CheckBox", "Copy to me", true],
  ["Button", "Send", true],
  ["Button", "Cancel", true],
]);
const HELP_EN = tree([
  ["View", "Help", false],
  ["Button", "Contact", true],
  ["Button", "FAQ", true],
  ["Button", "Terms", true],
]);
const TABLET = tree([
  ["View", "Home", false],
  ["ScrollView", "", false],
  ["Button", "Send", true],
  ["Switch", "Receive", true],
  ["CheckBox", "Quick save", true],
  ["Button", "Settings", true],
  ["ImageView", "", false],
]);

function tester(
  key: string,
  screens: string[],
  fresh = true,
): GroupPersona {
  const mapped: GroupPersona["screens"] = {};
  screens.forEach((xml, i) => {
    mapped[String(i + 1).padStart(2, "0")] = { xml };
  });
  return { key, screens: mapped, _start: fresh ? "01" : null };
}

function groupsOf(personas: GroupPersona[]) {
  groupScreens(personas);
  return Object.fromEntries(
    personas.map((p) => [
      p.key,
      Object.fromEntries(
        Object.entries(p.screens).map(([nn, s]) => [nn, s.group]),
      ),
    ]),
  );
}

it("puts one screen in two languages with no ids on one card", () => {
  const g = groupsOf([
    tester("anna", [HOME_EN, FORM_EN]),
    tester("kenji", [HOME_JA], false),
  ]);
  expect(g.anna["01"]).toBe(g.kenji["01"]);
  expect(g.anna["01"]).not.toBe(g.anna["02"]);
});

it("keeps one tester's two screens with the same layout apart", () => {
  const g = groupsOf([tester("anna", [HOME_EN, HELP_EN])]);
  expect(g.anna["01"]).not.toBe(g.anna["02"]);
});

it("joins the first screen after a fresh start, including a tablet layout", () => {
  const g = groupsOf([tester("anna", [HOME_EN]), tester("lucia", [TABLET])]);
  expect(g.anna["01"]).toBe(g.lucia["01"]);
});

it("keeps a later tablet screen as its own card", () => {
  const g = groupsOf([
    tester("anna", [FORM_EN, HOME_EN]),
    tester("lucia", [FORM_EN, TABLET]),
  ]);
  expect(g.anna["02"]).not.toBe(g.lucia["02"]);
});

it("keeps web screenshots apart when there is no xml tree", () => {
  const login =
    'Viewport 412x839 CSS px\n- @e1 field "请输入手机号码" centre=(238,284) empty\n- @e3 button "获取验证码" centre=(206,427)';
  const persona: GroupPersona = {
    key: "amelie",
    screens: {
      "01": { tree: login },
      "02": { tree: login },
      "03": { tree: login.replace("empty", "filled") },
    },
    _start: "01",
  };
  groupScreens([persona]);
  expect(persona.screens["01"].group).toBe("g1");
  expect(persona.screens["02"].group).toBe("g2");
  expect(persona.screens["03"].group).toBe("g3");
});
