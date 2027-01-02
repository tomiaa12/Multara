<script setup lang="ts">
import { onMounted, onBeforeUnmount, ref, computed, watch } from "vue";
import { locale } from "../../i18n";
import { invoke } from "../../services/dev-backend";
import { data, save, linkedScreens, type Finding, type Run } from "./runner";
import { mapClicks } from "./map-clicks";
import { controls } from "./trace";
import { groupScreens, type GroupPersona } from "./group";
import { labels, tt } from "./words";
const props = defineProps<{ run: Run; runs: Run[] }>();
const emit = defineEmits<{ back: []; report: []; recording: [] }>();
const frame = ref<HTMLIFrameElement>();
const error = ref("");
const ready = ref(false);
const frameUrl = new URL("testing-map/frame.html", document.baseURI).href;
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
let startupTimeout = 0;
function send(message: object) {
  frame.value?.contentWindow?.postMessage(message, "*");
}
async function receive(e: MessageEvent) {
  if (!frame.value || e.source !== frame.value.contentWindow) return;
  if (e.data?.type === "ready") {
    window.clearTimeout(startupTimeout);
    ready.value = true;
    void load();
    return;
  }
  if (e.data?.type === "rendered")
    frame.value.dataset.screens = String(e.data.screens);
  if (e.data?.type === "back") emit("back");
  if (e.data?.type === "recording") emit("recording");
  if (e.data?.type === "report") emit("report");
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
onMounted(() => {
  window.addEventListener("message", receive);
  startupTimeout = window.setTimeout(() => {
    if (!ready.value) error.value = tt("Could not load the app map.");
  }, 8000);
});
onBeforeUnmount(() => {
  disposed = true;
  window.clearTimeout(startupTimeout);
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
    if (ready.value) void load();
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
    const personas = [];
    const grouped: GroupPersona[] = [];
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
      const screens: Record<string, Record<string, unknown>> = {};
      const trees: GroupPersona["screens"] = {};
      const steps = [];
      const clicks = mapClicks(run);
      const agentShots = run.steps.some((s) => /^\d+\.png$/i.test(s.action));
      for (const [i, s] of run.steps.entries()) {
        if (agentShots && !/^\d+\.png$/i.test(s.action)) continue;
        if (disposed || ticket !== loading) return;
        const raw = (await data(s.id)) || "";
        const size = sizeOf(raw) || [s.width || 390, s.height || 844];
        const nn = agentShots
          ? s.action.replace(/\.png$/i, "").padStart(2, "0")
          : String(i + 1);
        const elements = controls(s.tree).map((c) => ({
          label: c.text,
          id: c.id,
          clickable: ["button", "a", "link", "menuitem", "tab", "option", "select", "summary", "input"].includes(c.kind),
          bounds: [c.x - 16, c.y - 16, c.x + 16, c.y + 16],
        }));
        trees[nn] = { tree: s.tree, xml: s.xml };
        screens[nn] = {
          title: tt("Screen") + " " + nn,
          elements,
          url: "data:image/png;base64," + raw,
        };
        steps.push({
          id: nn,
          action: { kind: s.action.startsWith("fill ") ? "fill" : s.action },
          evidence: {
            screen: nn,
            size,
            tapped: clicks.has(s.id),
            point: clicks.get(s.id)?.point?.map((p, j) => p * size[j]),
          },
          checkpoints: edits.checks?.[key]?.[i] || [],
        });
      }
      const issues = (findings || []).flatMap((finding) => {
        const title = String(finding.title || "").trim();
        if (!title) return [];
        const named = (
          finding.screens?.length
            ? finding.screens
            : finding.screen != null
              ? [finding.screen]
              : []
        )
          .map((name) => String(name).replace(/\.png$/i, ""))
          .filter((name) => /^\d+$/.test(name))
          .map((name) => name.padStart(2, "0"));
        const indices = linkedScreens(finding, run.steps);
        return [
          {
            title,
            severity: finding.severity || "minor",
            screens: named.length
              ? named
              : indices.map((i) => {
                  const action = run.steps[i]?.action || "";
                  return /^\d+\.png$/i.test(action)
                    ? action.replace(/\.png$/i, "").padStart(2, "0")
                    : String(i + 1);
                }),
          },
        ];
      });
      grouped.push({
        key,
        screens: trees,
        _start: Object.keys(trees).sort()[0] || null,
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
    const groups = groupScreens(grouped);
    for (const persona of personas) {
      const source = grouped.find((item) => item.key === persona.key);
      for (const [nn, screen] of Object.entries(persona.screens)) {
        const groupedScreen = source?.screens[nn];
        screen.group = groupedScreen?.group;
        if (groupedScreen?.title) screen.title = groupedScreen.title;
      }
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
  <div v-if="error" class="map-fallback" role="alert">
    <p>{{ error }}</p>
    <UiButton @click="emit('back')">{{ tt("Back") }}</UiButton>
    <UiButton @click="emit('report')">{{ tt("Test report") }}</UiButton>
  </div>
  <template v-else>
    <div v-if="!ready" class="map-fallback" role="status">
      <p>{{ tt("加载中…") }}</p>
      <UiButton @click="emit('report')">{{ tt("Test report") }}</UiButton>
    </div>
    <iframe
      v-show="ready"
      ref="frame"
      :title="tt('App map')"
      sandbox="allow-scripts"
      :src="frameUrl"
    />
  </template>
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
.map-fallback {
  padding: 16px;
}
.map-fallback > button + button {
  margin-inline-start: 8px;
}
</style>
