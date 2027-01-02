<script setup lang="ts">
import { computed, onMounted, onBeforeUnmount, ref, shallowRef, watch } from "vue";
import { FolderOpen, Maximize2, Minimize2, X } from "@lucide/vue";
import UiModal from "../../components/ui/UiModal.vue";
import { invoke } from "../../services/dev-backend";
import { copyText } from "../../utils/clipboard";
import { tt } from "./words";
import ConsoleValue from "./ConsoleValue.vue";
import { consoleParts, terminalText, networkFields, visibleCount, type Entry } from "./playback-log";
import type { Run } from "./runner";

const props = defineProps<{ run: Run; runs: Run[] }>();
const emit = defineEmits<{ close: [] }>();
const batch = computed(() => [props.run, ...props.runs.filter(r =>
  props.run.batchId && r.batchId === props.run.batchId && r.plan.target === props.run.plan.target && r.id !== props.run.id,
)]);
const id = ref(props.run.id);
const current = computed(() => batch.value.find(r => r.id === id.value) || props.run);
const replay = ref(current.value.device === "web");
const expanded = ref(false);
const video = ref<HTMLVideoElement>();
const videoStart = computed(() => current.value.started || current.value.time);
const speed = ref("1");
const url = ref("");
const error = ref("");
const loading = ref(false);
const frame = ref<HTMLIFrameElement>();
const playerUrl = new URL("testing-map/replay.html", document.baseURI).href;
const unavailable = () => { error.value = tt("Recording unavailable"); };

const channels = ["Console", "Network requests"];
const tab = ref("Console");
const logs = ref<Entry[]>([]);
const position = ref(0);
const includeTerminal = ref(false);
const terminalEntries = computed(() => {
  const terminal: Entry[] = [];
  const ids = new Set<string>();
  for (const item of current.value.timeline || []) {
    const command = item.input?.command ?? item.input?.cmd;
    let message = "";
    if (item.eventType === "tool_use" && typeof command === "string") {
      if (item.callId) ids.add(item.callId);
      message = "$ " + terminalText(command);
    } else if (item.eventType === "tool_result" && item.callId && ids.has(item.callId)) {
      message = terminalText(item.output || item.content || "");
    }
    if (message && Number.isFinite(Date.parse(item.createdAt))) terminal.push({ channel: "terminal", timestamp: Date.parse(item.createdAt), message });
  }
  return terminal;
});
const groups = computed(() => {
  return new Map([
    ["Console", (includeTerminal.value ? terminalEntries.value : []).concat(logs.value.filter(l => l.channel === "console"))
      .sort((a, b) => a.timestamp - b.timestamp)],
    ["Network requests", logs.value.filter(l => l.channel === "network").sort((a,b) => a.timestamp - b.timestamp)],
  ]);
});
const scroller = ref<HTMLElement>();
const follow = ref(true);
const query = ref("");
const errorsOnly = ref(false);
const counts = computed(() => new Map(channels.map(key =>
  [key, visibleCount(groups.value.get(key) || [], position.value)] as const)));
const count = computed(() => counts.value.get(tab.value) || 0);
const rows = computed(() => (groups.value.get(tab.value) || []).map((entry, index) => {
  const net = entry.channel === "network" ? networkFields(entry.message) : null;
  const level = net?.failed || /^\[error\]/i.test(entry.message) ? "failure"
    : /^\[warn(ing)?\]/i.test(entry.message) ? "warning" : "";
  return { ...entry, key: entry.channel + ":" + entry.timestamp + ":" + index, net, level, parts: entry.args?.length ? consoleParts(entry.args) : null };
}));
const entries = computed(() => {
  const term = query.value.trim().toLowerCase();
  return rows.value.slice(0, count.value).filter(row =>
    (!errorsOnly.value || row.level === "failure") && (!term || row.message.toLowerCase().includes(term)));
});
function onScroll() {
  const el = scroller.value;
  if (el) follow.value = el.scrollHeight - el.scrollTop - el.clientHeight < 12;
}
watch([tab, id], () => { follow.value = true; query.value = ""; errorsOnly.value = false; });
watch([entries, follow], () => {
  const el = scroller.value;
  if (el && follow.value) el.scrollTop = el.scrollHeight;
}, { flush: "post" });
type LogRow = (typeof entries.value)[number];
const selected = shallowRef<LogRow>();
const copyLabel = ref("Copy");
watch(entries, list => {
  if (selected.value && !list.includes(selected.value)) selected.value = undefined;
});
function selectRow(entry: LogRow, event: Event) {
  if (!(event.target as Element).closest("summary")) (event.currentTarget as HTMLElement).focus({ preventScroll: true });
  selected.value = entry;
  follow.value = false;
  copyLabel.value = "Copy";
}
async function copyRow() {
  const row = selected.value;
  if (!row) return;
  try {
    await copyText(row.message);
    if (selected.value === row) copyLabel.value = "Copied";
  } catch {
    copyLabel.value = "Copy failed";
  }
}
function copyShortcut(event: KeyboardEvent) {
  if (!(event.metaKey || event.ctrlKey) || event.key.toLowerCase() !== "c" ||
      !selected.value || window.getSelection()?.toString()) return;
  event.preventDefault();
  void copyRow();
}
function receive(e: MessageEvent) {
  if (!frame.value || e.source !== frame.value.contentWindow) return;
  if (e.data?.type === "position") position.value = e.data.timestamp;
  if (e.data?.type === "diagnostics") {
    logs.value = e.data.logs.map((l: Entry) => l.channel === "console" ? { ...l, message: terminalText(l.message) } : l);

  }
  if (e.data?.type === "replay-error") error.value = tt("Replay initialization failed");
}
onMounted(() => window.addEventListener("message", receive));
onBeforeUnmount(() => window.removeEventListener("message", receive));
watch(id, (_, previous) => {
  logs.value = [];
  tab.value = "Console";
  if (current.value.device !== "web") replay.value = false;
  else if (batch.value.find(r => r.id === previous)?.device !== "web") replay.value = true;
});
watch(() => [id.value, replay.value, current.value.end], async (_, __, onCleanup) => {
  let cancelled = false;
  let src = "";
  onCleanup(() => { cancelled = true; if (src) URL.revokeObjectURL(src); });
  const run = current.value;
  position.value = 0;
  url.value = error.value = "";
  loading.value = false;
  if (!run.end || !run.video) return;
  const name = replay.value ? "rrweb.jsonl" : run.video.split(/[\\/]/).pop()!;
  loading.value = true;
  try {
    const chunks: ArrayBuffer[] = [];
    let offset = 0;
    for (;;) {
      const bytes = await invoke<ArrayBuffer>("test_recording", { owner: run.id, name, offset });
      if (cancelled) return;
      if (!bytes.byteLength) break;
      chunks.push(bytes);
      offset += bytes.byteLength;
      if (bytes.byteLength < 2 * 1024 * 1024) break;
    }
    if (!offset) throw Error();
    if (replay.value) {
      const lines = await new Blob(chunks).text();
      if (!cancelled) url.value = lines;
    } else {
      src = URL.createObjectURL(new Blob(chunks, { type: name.endsWith(".mp4") ? "video/mp4" : "video/webm" }));
      url.value = src;
    }
  } catch {
    if (!cancelled) unavailable();
  } finally {
    if (!cancelled) loading.value = false;
  }
}, { immediate: true });
function play() {
  const terminalEnd = terminalEntries.value.at(-1)?.timestamp;
  frame.value?.contentWindow?.postMessage({ type: "play", lines: url.value, terminalEnd }, "*");
}
</script>

<template>
  <UiModal size="lg" @close="emit('close')">
    <div class="modal recording" :class="{ expanded }">
      <header class="modal-heading">
        <h2>{{ tt("Test recording") }}</h2>
        <UiButton v-if="current.video" variant="ghost" size="small" style="margin-left:auto"
          @click="invoke('test_reveal', { owner: current.id }).catch(e => error = String(e))">
          <FolderOpen :size="15" />{{ tt("定位运行文件") }}
        </UiButton>
        <UiButton size="icon" variant="ghost" :tip="tt(expanded ? 'Restore player' : 'Fill window')" @click="expanded = !expanded">
          <Minimize2 v-if="expanded" :size="16" /><Maximize2 v-else :size="16" />
        </UiButton>
        <UiButton size="icon" variant="ghost" :tip="tt('关闭')" @click="emit('close')"><X :size="16" /></UiButton>
      </header>
      <div class="tools">
        <UiSelect v-if="batch.length > 1" v-model="id" :options="batch.map((r, i) => ({
          value: r.id, label: [i + 1, r.persona?.id || r.device, tt(r.status)].join(' · '),
        }))" />
        <template v-if="current.device === 'web'">
          <UiButton :variant="replay ? 'ghost' : 'primary'" @click="replay = false">{{ tt("Video") }}</UiButton>
          <UiButton :variant="replay ? 'primary' : 'ghost'" @click="replay = true">{{ tt("Web replay") }}</UiButton>
        </template>
        <UiSelect v-if="!replay && url" v-model="speed" :options="['0.5','1','1.5','2','4'].map(value => ({ value, label: value + '×' }))" />
      </div>
      <div class="modal-body">
        <div v-if="error || loading || !current.end || !current.video" class="empty">
          {{ error || (loading ? tt("加载中…") : !current.end ? tt("Recording pending") : tt("No recording")) }}
        </div>
        <iframe v-else-if="replay" ref="frame" :src="playerUrl" :title="tt('Web replay')" allowfullscreen @load="play" />
        <video v-else-if="url" ref="video" @timeupdate="position = videoStart + (video?.currentTime || 0) * 1000" :src="url" :playbackRate="Number(speed)" controls autoplay muted playsinline @error="unavailable" />
        <section v-if="url && !error && current.device === 'web'" class="diagnostics">
          <nav>
            <button v-for="key in channels" :key="key" :aria-pressed="tab === key" @click="tab = key">
              {{ tt(key) }} <small>{{ counts.get(key) }}</small>
            </button>
            <button v-if="selected" class="copy-row" @click="copyRow">{{ tt(copyLabel) }}</button>
          </nav>
          <div class="filters">
            <button v-if="tab === 'Console'" :aria-pressed="includeTerminal" @click="includeTerminal = !includeTerminal">{{ tt("Terminal") }}</button>
            <input v-model="query" type="search" :placeholder="tt('Filter output')" />
            <button :aria-pressed="errorsOnly" @click="errorsOnly = !errorsOnly">{{ tt('Errors only') }}</button>
            <button :aria-pressed="follow" @click="follow = !follow">{{ tt('Follow output') }}</button>
          </div>
          <div ref="scroller" class="entries" @keydown="copyShortcut" @scroll="onScroll">
            <div v-if="tab === 'Network requests'" class="request headings">
              <span v-for="k in ['Name','Request method','Run status','Resource type','Elapsed']" :key="k">{{ tt(k) }}</span>
            </div>
            <p v-if="!entries.length">{{ tt("No entries") }}</p>
            <div role="button" tabindex="0" @keydown.enter.self="selectRow(entry, $event)" v-for="entry in entries" :key="entry.key" :class="[entry.level, entry.net ? 'request' : 'line']"
              :title="entry.net?.url" :aria-pressed="selected === entry" @click="selectRow(entry, $event)">
              <template v-if="entry.net">
                <span>{{ entry.net.name }}</span><span>{{ entry.net.method }}</span>
                <span :title="entry.net.status">{{ entry.net.status }}</span><span>{{ entry.net.type }}</span><span>{{ entry.net.duration }}</span>
              </template>
              <template v-else>
                <time>{{ new Date(entry.timestamp).toLocaleTimeString() }}</time>
                <b v-if="entry.channel === 'terminal'">{{ tt('Terminal') }}</b>
                <template v-if="entry.parts"><span v-for="(part,j) in entry.parts" :key="j" :style="part.style"><ConsoleValue :value="part.value" /></span></template>
                <span v-else>{{ entry.message }}</span>
              </template>
            </div>
          </div>
        </section>
      </div>
    </div>
  </UiModal>
</template>

<style scoped>
.recording { width:min(1560px,calc(100vw - 2 * var(--spacing-5))); height:92vh; }
.recording.expanded { position:fixed; inset:0; width:100%; height:100%; max-height:none; border:0; border-radius:0; }
.recording .modal-heading { justify-content:flex-start; }
.recording h2 { margin-right:auto; }


.tools { display:flex; gap:8px; align-items:center; flex-wrap:wrap; }
.tools :deep(.ds-select) { width:auto; }
.modal-body { display:flex; overflow:hidden; }
.empty { margin:auto; color:var(--color-text-secondary); text-align:center; }
video, iframe { flex:1; min-width:0; width:100%; height:100%; border:0; background:#141519; border-radius:8px; }
.diagnostics { display:flex; flex-direction:column; width:clamp(355px,35%,540px); min-height:0; flex:none; overflow:hidden; font-size:12px; }
.diagnostics nav,.filters { display:flex; align-items:center; gap:6px; padding:0 6px; background:var(--color-bg-tertiary); }
.diagnostics button { background:transparent; color:inherit; border:none; cursor:pointer; padding:7px; font:inherit; }
.diagnostics button:hover { background:var(--color-surface-hover); }
.diagnostics button[aria-pressed=true] { color:var(--color-accent); }
.diagnostics nav button[aria-pressed=true] { font-weight:600; }
.diagnostics .copy-row { margin-left:auto; }
.entries [role=button][aria-pressed=true] { background:color-mix(in srgb,var(--color-accent) 16%,transparent); }
.entries [role=button] { user-select:text; -webkit-user-select:text; cursor:pointer; }
.filters input { flex:1; min-width:0; background:var(--color-surface); border:1px solid var(--color-border); border-radius:4px; padding:3px 6px; color:inherit; }
.entries { overflow:auto; flex:1; overflow-anchor:none; font:12px/1.5 monospace; }
.entries p { color:var(--color-text-secondary); text-align:center; }
.entries [role=button],.headings { width:100%; text-align:left; border-bottom:1px solid var(--color-border-light); padding:5px 8px; }
.entries [role=button]:hover { background:var(--color-surface-hover); }
.entries .line { display:block; white-space:pre-wrap; overflow-wrap:anywhere; user-select:text; }
.entries time,.entries b { color:var(--color-text-secondary); margin-right:8px; font-weight:400; }
.entries .failure { color:var(--color-error); background:color-mix(in srgb,currentColor 8%,transparent); }
.entries .warning { background:rgba(230,160,0,.13); }
.request { display:grid; grid-template-columns:minmax(80px,1fr) 52px 52px 66px 56px; gap:4px; min-width:340px; }
.request span { overflow:hidden; text-overflow:ellipsis; white-space:nowrap; }
.headings { position:sticky; top:0; background:var(--color-bg-tertiary); font-family:system-ui; }
@media (max-width: 760px) {
  .modal-body { flex-direction:column; }
  video, iframe { min-height:0; }
  .diagnostics { width:100%; height:35%; padding:0; border:0; }
}
</style>
