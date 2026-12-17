import { expect, it } from "vitest";
import { locale, LOCALES } from "../../i18n";
import { drivePrompt, fresh, linkedScreens, type Run } from "./runner";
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
        expect(mobile).toContain("passed|blocked|failed");
      }
      expect(labels()["App map"]).toBeTruthy();
    }
    expect(greetings.size).toBe(5);
  } finally {
    locale.value = before;
  }
});
