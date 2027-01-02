import type { Run } from "./runner";
import { controls } from "./trace";

export type ClickEvidence = { point?: number[] };

function validPoint(point?: number[]) {
  return Array.isArray(point) && point.length === 2 && point.every(n => Number.isFinite(n) && n >= 0 && n <= 1)
    ? point : undefined;
}

// The numbered PNG is captured AFTER the action. Its click belongs on the
// preceding screen, not the destination or an optional extra screenshot.
export function mapClicks(run: Run) {
  const clicks = new Map<string, ClickEvidence>();
  const numbered = new Map<number, Run["steps"][number]>();
  for (const step of run.steps) {
    if (step.point) clicks.set(step.id, { point: validPoint(step.point) });
    if (/^\d+\.png$/i.test(step.action)) numbered.set(parseInt(step.action), step);
  }
  if (!numbered.size) return clicks;
  for (const step of numbered.values()) {
    if (!step.click || !/^\d+\.png$/i.test(step.click.source)) continue;
    const source = numbered.get(parseInt(step.click.source));
    if (source) clicks.set(source.id, { point: validPoint(step.click.point) });
  }

  // Legacy web runs kept only the CLI transcript. A successful command can
  // establish a count even if the old DOM tree has no recoverable coordinates.
  if (run.device !== "web" || !run.timeline) return clicks;
  const commands = new Map<string, string>();
  for (const event of run.timeline) {
    if (!event.callId) continue;
    if (event.eventType === "tool_use") {
      const command = event.input?.command ?? event.input?.cmd;
      if (typeof command === "string") commands.set(event.callId, command.trim());
      continue;
    }
    if (event.eventType !== "tool_result" || event.status === "error") continue;
    const command = commands.get(event.callId) || "";
    const match = command.match(/^multara web (click|tap) (web:\S+) (.+)$/);
    if (!match || match[2] !== "web:" + run.id) continue;
    const output = event.output || event.content || "";
    if (/^\s*\{"failure"|"(?:exitCode|exit_code)"\s*:\s*[1-9]/.test(output)) continue;
    const capture = output.match(/Screenshot: (\d+)\.png \((\d+)x(\d+) CSS px\)/);
    if (!capture || !numbered.has(+capture[1])) continue;
    const source = numbered.get(+capture[1] - 1);
    if (!source || clicks.has(source.id)) continue;
    const target = match[3].replace(/^(['"])(.*)\1$/, "$2");
    let position: number[] | undefined;
    if (match[1] === "tap") position = target.split(/\s+/).map(Number);
    else {
      const found = controls(source.tree).filter(c => c.ref === target || c.text === target);
      if (found.length === 1) position = [found[0].x, found[0].y];
    }
    clicks.set(source.id, { point: validPoint(position?.map((n, i) => n / Number(capture[i + 2]))) });
  }
  return clicks;
}
