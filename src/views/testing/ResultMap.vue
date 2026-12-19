<script setup lang="ts">
import { onMounted, onBeforeUnmount, ref, computed, watch } from "vue";
import { locale } from "../../i18n";
import { invoke } from "../../services/dev-backend";
import { data, save, linkedScreens, type Finding, type Run } from "./runner";
import { signature, controls } from "./trace";
import { labels, tt } from "./words";
const props = defineProps<{ run: Run; runs: Run[] }>();
const emit = defineEmits<{ back: []; details: [] }>();
const frame = ref<HTMLIFrameElement>();
const error = ref("");
const batch = computed(() => [
  props.run,
  ...props.runs.filter(
    (r) =>
      props.run.batchId &&
      r.batchId === props.run.batchId &&
      r.id !== props.run.id &&
      (r.steps.length || !r.end) &&
      r.plan.target === props.run.plan.target,
  ),
]);
let disposed = false;
let loading = 0;
function send(message: object) {
  frame.value?.contentWindow?.postMessage(message, "*");
}
async function receive(e: MessageEvent) {
  if (!frame.value || e.source !== frame.value.contentWindow) return;
  if (e.data?.type === "rendered")
    frame.value.dataset.screens = String(e.data.screens);
  if (e.data?.type === "back") emit("back");
  if (e.data?.type === "details") emit("details");
  if (e.data?.type === "save" && typeof e.data.snapshot === "string") {
    try {
      for (const r of batch.value) r.mapEdits = e.data.snapshot;
      await save();
      send({ type: "saved", ok: true });
    } catch {
      send({ type: "saved", ok: false });
    }
  }
}
onMounted(() => window.addEventListener("message", receive));
onBeforeUnmount(() => {
  disposed = true;
  window.removeEventListener("message", receive);
});
watch(
  () =>
    batch.value
      .map(
        (item) =>
          `${item.id}:${item.status}:${item.steps.map((step) => step.id).join(",")}:${item.issues.length}:${item.findings?.length || 0}`,
      )
      .join("|"),
  () => {
    if (frame.value) void load();
  },
);
function sizeOf(raw: string) {
  if (!raw.startsWith("iVBOR") || raw.length < 32) return;
  const bytes = Uint8Array.from(atob(raw.slice(0, 32)), (c) => c.charCodeAt(0));
  const view = new DataView(bytes.buffer);
  return [view.getUint32(16), view.getUint32(20)];
}
async function load() {
  const ticket = ++loading;
  try {
    const groups: Record<
      string,
      { title: string; count: number; members: string[] }
    > = {};
    const ids = new Map<string, string>();
    const personas = [];
    const edits = JSON.parse(props.run.mapEdits || "{}");
    for (const run of batch.value) {
      const key = run.id;
      let findings = run.findings;
      if (
        !findings &&
        run.steps.some((s) => s.action.endsWith(".png"))
      ) {
        const file = await invoke<{ issues?: Finding[] }>("test_findings", {
          owner: key,
        }).catch(() => null);
        if (Array.isArray(file?.issues)) findings = file.issues;
      }
      const screens: Record<string, unknown> = {};
      const captures = new Map<string, string>();
      const steps = [];
      for (const [i, s] of run.steps.entries()) {
        if (disposed || ticket !== loading) return;
        const raw = (await data(s.id)) || "";
        const size = sizeOf(raw) || [s.width || 390, s.height || 844];
        const nn = String(i + 1);
        const sig = signature(s);
        const group = (!s.group && raw && captures.get(raw)) || ids.get(sig) || "g" + ids.size;
        if (!s.group && raw) captures.set(raw, group);
        ids.set(sig, group);
        const title = s.group || tt("Screen") + " " + nn;
        const g = (groups[group] ??= { title, count: 0, members: [] });
        g.count++;
        g.members.push(key + "#" + nn);
        const elements = controls(s.tree).map((c) => ({
          label: c.text,
          id: c.id,
          clickable: c.kind === "button",
          bounds: [c.x - 16, c.y - 16, c.x + 16, c.y + 16],
        }));
        screens[nn] = {
          group,
          title,
          elements,
          url: "data:image/png;base64," + raw,
        };
        steps.push({
          id: nn,
          action: { kind: s.action.startsWith("fill ") ? "fill" : s.action },
          evidence: {
            screen: nn,
            size,
            point: s.point?.map((p, j) => p * size[j]),
          },
          checkpoints: edits.checks?.[key]?.[i] || [],
        });
      }
      const issues = (findings || []).flatMap((finding) => {
        const title = String(finding.title || "").trim();
        if (!title) return [];
        const indices = linkedScreens(finding, run.steps);
        const named = (
          finding.screens?.length
            ? finding.screens
            : finding.screen != null
              ? [finding.screen]
              : []
        ).map(String);
        return [
          {
            title,
            severity: finding.severity || "minor",
            screens: indices.length
              ? indices.map((i) => String(i + 1))
              : named,
          },
        ];
      });
      personas.push({
        key,
        mapper: run.plan.mode === "机器人",
        screens,
        notes: edits.notes?.[key],
        findings: { issues },
        trace: {
          steps,
          persona: {
            id: run.persona?.id || run.plan.agentId || run.device,
            locale: run.persona?.locale,
            context: { device: run.persona?.device.name || run.device },
          },
        },
      });
    }
    const r = props.run;
    const run = {
      appName: r.plan.name || r.plan.target,
      run: [new Date(r.time).toLocaleString(locale.value), tt(r.status)]
        .filter(Boolean)
        .join(" · "),
      groups,
      personas,
    };
    if (disposed || ticket !== loading) return;
    send({ type: "run", run, locale: locale.value, labels: labels() });
  } catch (e) {
    if (ticket === loading) error.value = String(e);
  }
}
</script>
<template>
  <div v-if="error">
    {{ error }}
    <UiButton @click="emit('details')">{{ tt("Run details") }}</UiButton>
  </div>
  <iframe
    v-else
    ref="frame"
    :title="tt('App map')"
    sandbox="allow-scripts"
    src="/testing-map/index.html"
    @load="load"
  />
</template>
<style scoped>
iframe {
  width: 100%;
  height: 100%;
  min-height: 0;
  flex: 1;
  border: 0;
  display: block;
}
</style>
