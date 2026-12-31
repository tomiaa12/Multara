<script setup lang="ts">
import { onMounted, ref, watch } from "vue";
import { useRouter } from "vue-router";
import DOMPurify from "dompurify";
import { requestedRunProjectId, requirementHomeMode } from "../../../../views/dashboard/requirement-home-mode";

defineOptions({ inheritAttrs: false });

const props = defineProps<{
  view: string;
  data: Record<string, any>;
}>();

const diagramEl = ref<HTMLElement | null>(null);
const svgHtml = ref("");

function safeSvg(source: string) {
  const text = source.trim();
  if (!text.startsWith("<svg")) return "";
  return DOMPurify.sanitize(text, { USE_PROFILES: { svg: true, svgFilters: true } });
}

async function drawDiagram() {
  const el = diagramEl.value;
  if (!el || props.view !== "mermaid") return;
  const mermaid = (await import("mermaid")).default;
  const light = document.documentElement.dataset.theme === "light";
  mermaid.initialize({ startOnLoad: false, securityLevel: "strict", theme: light ? "default" : "dark", htmlLabels: false });
  const { svg } = await mermaid.render(`mermaid-${crypto.randomUUID()}`, String(props.data.source ?? ""));
  el.innerHTML = DOMPurify.sanitize(svg, { USE_PROFILES: { svg: true, svgFilters: true } });
}

onMounted(() => {
  if (props.view === "svg") svgHtml.value = safeSvg(String(props.data.source ?? ""));
  if (props.view === "mermaid") void drawDiagram().catch(() => undefined);
});
watch(() => props.data.source, () => {
  if (props.view === "svg") svgHtml.value = safeSvg(String(props.data.source ?? ""));
  if (props.view === "mermaid") void drawDiagram().catch(() => undefined);
});

const tab = ref(0);
function selectTab(index: number) {
  tab.value = index;
}

const router = useRouter();
async function openLink(item: { kind: string; id: string }) {
  if (item.kind === "project" && requirementHomeMode.value === "run") {
    if (router.currentRoute.value.path !== "/projects") {
      const failure = await router.push("/projects");
      if (failure || router.currentRoute.value.path !== "/projects") return;
    }
    requestedRunProjectId.value = item.id;
    return;
  }
  const path = item.kind === "task" ? `/tasks/${item.id}` : `/projects/${item.id}`;
  void router.push(path);
}

function mapLink(point: { lat: number; lng: number }) {
  return `https://www.openstreetmap.org/?mlat=${point.lat}&mlon=${point.lng}#map=14/${point.lat}/${point.lng}`;
}
</script>

<template>
  <ol v-if="view === 'steps'" class="genui-steps">
    <li v-for="(item, index) in data.items" :key="index" :class="item.state">
      <b>{{ item.title }}</b>
      <span v-if="item.detail">{{ item.detail }}</span>
    </li>
  </ol>
  <p v-else-if="view === 'callout'" class="genui-callout" :data-tone="data.tone">{{ data.body }}</p>
  <ul v-else-if="view === 'checklist'" class="genui-checks">
    <li v-for="(item, index) in data.items" :key="index" :class="{ checked: item.checked }">{{ item.label }}</li>
  </ul>
  <figure v-else-if="view === 'image'" class="genui-figure">
    <img :src="data.src" :alt="data.alt" />
    <figcaption v-if="data.caption">{{ data.caption }}</figcaption>
  </figure>
  <div v-else-if="view === 'gallery'" class="genui-gallery">
    <figure v-for="(item, index) in data.items" :key="index">
      <img :src="item.src" :alt="item.alt" />
      <figcaption v-if="item.caption">{{ item.caption }}</figcaption>
    </figure>
  </div>
  <figure v-else-if="view === 'media'" class="genui-figure">
    <video v-if="data.kind === 'video'" :src="data.src" controls />
    <audio v-else :src="data.src" controls />
    <figcaption v-if="data.caption">{{ data.caption }}</figcaption>
  </figure>
  <blockquote v-else-if="view === 'quote'" class="genui-quote">
    <p>{{ data.text }}</p>
    <cite v-if="data.source">{{ data.source }}</cite>
  </blockquote>
  <div v-else-if="view === 'progress'" class="genui-progress">
    <div class="genui-progress-label"><span>{{ data.label }}</span><span>{{ Math.round(data.value) }}%</span></div>
    <div class="genui-progress-track"><span :style="{ width: `${data.value}%` }" /></div>
  </div>
  <div v-else-if="view === 'accordion'" class="genui-accordion">
    <details v-for="(item, index) in data.items" :key="index">
      <summary>{{ item.title }}</summary>
      <p>{{ item.body }}</p>
    </details>
  </div>
  <div v-else-if="view === 'tabs'" class="genui-tabs">
    <div class="genui-tab-bar">
      <button v-for="(item, index) in data.tabs" :key="item.label" type="button" :class="{ active: tab === index }" @click="selectTab(Number(index))">{{ item.label }}</button>
    </div>
    <p>{{ data.tabs[tab]?.body }}</p>
  </div>
  <pre v-else-if="view === 'code'" class="genui-code vs-scroll"><code>{{ data.code }}</code></pre>
  <div v-else-if="view === 'diff'" class="genui-diff">
    <p v-if="data.path" class="genui-diff-path">{{ data.path }}</p>
    <pre class="vs-scroll"><code><span v-for="(line, index) in data.lines" :key="index" :class="line.kind">{{ line.text || " " }}</span></code></pre>
  </div>
  <ul v-else-if="view === 'link'" class="genui-ref">
    <li v-for="(item, index) in data.items" :key="index">
      <button type="button" class="genui-ref-link" @click="openLink(item)">{{ item.label }}</button>
    </li>
  </ul>
  <ul v-else-if="view === 'links'" class="genui-links">
    <li v-for="(item, index) in data.items" :key="index">
      <a :href="item.url" target="_blank" rel="noopener noreferrer">{{ item.title }}</a>
      <span v-if="item.description">{{ item.description }}</span>
    </li>
  </ul>
  <div v-else-if="view === 'columns'" class="genui-columns">
    <section v-for="(item, index) in data.columns" :key="index">
      <b v-if="item.title">{{ item.title }}</b>
      <p>{{ item.body }}</p>
    </section>
  </div>
  <div v-else-if="view === 'carousel'" class="genui-carousel vs-scroll">
    <article v-for="(item, index) in data.items" :key="index">
      <img v-if="item.image" :src="item.image" alt="" />
      <b>{{ item.title }}</b>
      <small v-if="item.meta">{{ item.meta }}</small>
      <p v-if="item.body">{{ item.body }}</p>
    </article>
  </div>
  <ul v-else-if="view === 'map'" class="genui-links">
    <li v-for="(point, index) in data.points" :key="index">
      <a :href="mapLink(point)" target="_blank" rel="noopener noreferrer">{{ point.name }}</a>
      <span>{{ point.lat }}, {{ point.lng }}<template v-if="point.detail"> · {{ point.detail }}</template></span>
    </li>
  </ul>
  <div v-else-if="view === 'mermaid'" ref="diagramEl" class="mermaid-preview" />
  <div v-else-if="view === 'svg'" class="genui-svg" v-html="svgHtml" />
</template>
