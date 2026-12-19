import agentBrief from "./specs/AGENT_BRIEF.md?raw";
import ankidroid from "./specs/briefs/ankidroid.md?raw";
import improve from "./specs/briefs/improve.md?raw";
import map from "./specs/briefs/map.md?raw";
import repair from "./specs/briefs/repair.md?raw";
import reproduce from "./specs/briefs/reproduce.md?raw";

const extras: Record<string, string> = {
  "briefs/ankidroid.md": ankidroid,
  "ankidroid.md": ankidroid,
  "briefs/improve.md": improve,
  "improve.md": improve,
  "briefs/map.md": map,
  "map.md": map,
  "briefs/repair.md": repair,
  "repair.md": repair,
  "briefs/reproduce.md": reproduce,
  "reproduce.md": reproduce,
};

export function qaBrief(mode = "AGENT_BRIEF.md") {
  const extra = extras[mode];
  return extra ? `${agentBrief.trim()}\n\n${extra.trim()}` : agentBrief.trim();
}
