import type { Run, Step } from "./runner";

export function controls(tree: string) {
  return [
    ...tree.matchAll(
      /^- (@e\d+) (\w+) "(.*)" centre=\((\d+),(\d+)\)(?: id=(\S+))?/gm,
    ),
  ].map(([, ref, kind, text, x, y, id]) => ({
    ref,
    kind,
    text,
    x: Number(x),
    y: Number(y),
    id,
  }));
}
export function signature(s: Step) {
  return (
    s.group ||
    s.tree
      .replace(/^snapshot -i.*$/m, "")
      .replace(/@e\d+ |centre=\(\d+,\d+\)/g, "")
      .trim() ||
    s.id
  );
}
export function pathLines(r: Run) {
  const rows: string[] = [];
  r.steps.forEach((s, i) => {
    if (i) rows.push(s.action);
    if (s.check) rows.push(s.check);
  });
  return rows;
}
export function trace(r: Run) {
  const steps: { id: string; action: object; checkpoints: object[] }[] = [];
  for (const [i, line] of [
    "open",
    ...r.plan.steps.split("\n").filter((x) => x.trim()),
  ].entries()) {
    const [kind, ...args] = line.trim().split(/\s+/);
    const text = args.join(" ");
    const id = "s" + i;
    if (kind === "expect" || kind === "absent") {
      steps
        .at(-1)!
        .checkpoints.push({
          id,
          check: {
            kind: kind === "expect" ? "visible" : "notVisible",
            target: text.startsWith("id=") ? { id: text.slice(3) } : { text },
          },
        });
      continue;
    }
    if (kind === "snapshot") continue;
    let action: object;
    if (kind === "open")
      action = { kind: "launchApp", appId: r.plan.target, clearState: false };
    else if (kind === "back") action = { kind: "back" };
    else if (kind === "click" && !text.startsWith("@e"))
      action = {
        kind: "tapOn",
        target: text.startsWith("id=") ? { id: text.slice(3) } : { text },
      };
    else
      throw Error(
        "ECR 请使用控件名称或 id=资源名，支持 click、back、expect、absent",
      );
    steps.push({ id, action, checkpoints: [] });
  }
  const p = r.persona;
  return {
    schema: "ecr.trace/0",
    id: r.id,
    adapter: { id: "mobile-maestro" },
    persona: {
      id: p?.id || "local",
      profile: p?.profile || "Local tester",
      goal: r.plan.goal || p?.goal || "Regression",
      locale: p?.locale || "zh-CN",
      context: { platform: "android" },
    },
    params: [],
    invariants: [],
    steps,
  };
}
export function stableLines(r: Run) {
  return pathLines({
    ...r,
    steps: r.steps.map((s, i) => {
      if (!s.action.startsWith("click @")) return s;
      const element = controls(r.steps[i - 1]?.tree || "").find(
        (c) => c.ref === s.action.slice(6),
      );
      return element && (element.id || element.text)
        ? {
            ...s,
            action: "click " + (element.id ? "id=" + element.id : element.text),
          }
        : s;
    }),
  });
}
export function diff(a: Run, b: Run) {
  const changes = (old: string[], next: string[]) => {
    const left = new Set(old),
      right = new Set(next);
    return {
      added: [...right].filter((x) => !left.has(x)),
      missing: [...left].filter((x) => !right.has(x)),
      shared: [...left].filter((x) => right.has(x)),
    };
  };
  return {
    issues: changes(
      a.issues.map((x) => x.text),
      b.issues.map((x) => x.text),
    ),
    screens: changes(a.steps.map(signature), b.steps.map(signature)),
  };
}
export function explore(r: Run) {
  const seen = new Set(
    r.steps
      .slice(0, -1)
      .map((s, i) => signature(s) + "|" + r.steps[i + 1].action),
  );
  const s = r.steps.at(-1)!;
  const item = controls(s.tree).find(
    (c) =>
      c.kind === "button" &&
      c.text &&
      !/删除|注销|支付|付款|购买|发送|退出|delete|remove|reset|pay|subscribe|sign out|buy|send/i.test(
        c.text,
      ) &&
      !seen.has(signature(s) + "|click " + c.ref),
  );
  if (item) return "click " + item.ref;
  if (
    r.steps.length > 1 &&
    signature(s) !== signature(r.steps[0]) &&
    !seen.has(signature(s) + "|back")
  )
    return "back";
  return "";
}
