<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { data, type Run, type Step } from "./runner";
import { tt } from "./words";
import { controls, signature } from "./trace";
const props = defineProps<{ run: Run; runs: Run[]; selected: number }>();
const emit = defineEmits<{ select: [number] }>();
const mode = ref("操作"),
  scale = ref(280),
  scope = ref("当前任务"),
  query = ref("");
const images = ref<Record<string, string>>({});
const rows = computed(() =>
  scope.value === "当前任务"
    ? [props.run]
    : props.runs.filter(
        (r) =>
          r.plan.target === props.run.plan.target &&
          r.plan.project === props.run.plan.project &&
          r.plan.platform === props.run.plan.platform,
      ),
);
const nodes = computed(() => {
  const map = new Map<
    string,
    {
      s: Step;
      i: number;
      visits: number;
      points: number[][];
      labels: Set<string>;
    }
  >();
  for (const r of [props.run, ...rows.value.filter((x) => x !== props.run)])
    r.steps.forEach((s, i) => {
      if (
        r.steps.some((step) => /^\d+\.png$/i.test(step.action)) &&
        !/^\d+\.png$/i.test(s.action)
      )
        return;
      const key = s.xml ? signature(s) : s.id;
      const node = map.get(key) ?? {
        s,
        i: r === props.run ? i : -1,
        visits: 0,
        points: [],
        labels: new Set<string>(),
      };
      node.visits++;
      node.labels.add(r.persona?.id || r.device);
      if (s.point) node.points.push(s.point);
      map.set(key, node);
    });
  return [...map.values()].filter((n) =>
    n.s.tree.toLowerCase().includes(query.value.toLowerCase()),
  );
});
watch(
  () => nodes.value.map((n) => n.s.id).join(","),
  async (_, __, cleanup) => {
    let stop = false;
    cleanup(() => (stop = true));
    images.value = {};
    for (const { s } of nodes.value) {
      const raw = await data(s.id);
      if (stop) return;
      if (raw) images.value[s.id] = "data:image/png;base64," + raw;
    }
  },
  { immediate: true },
);
function estimates(s: Step) {
  if (!s.width || !s.height) return [];
  return controls(s.tree)
    .filter((c) => c.kind === "button")
    .map((c) => [c.x / s.width!, c.y / s.height!]);
}
</script>
<template>
  <div class="map">
  <div class="tools">
    <UiSelect
      v-model="scope"
      :options="
        ['当前任务', '同目标全部任务'].map((value) => ({ value, label: tt(value) }))
      "
    />
    <UiSelect
      v-model="mode"
      :options="
        ['操作', '估计', '叠加', '关闭'].map((value) => ({
          value,
          label: tt(value),
        }))
      "
    />
    <UiInput v-model="query" :placeholder="tt('搜索页面控件')" />
    <UiButton @click="scale = Math.max(80, scale - 40)">−</UiButton
    ><UiButton @click="scale = Math.min(440, scale + 40)">+</UiButton>
  </div>
  <small
    >{{ nodes.length }} {{ tt("screens") }} ·
    {{ tt("红色为点击定位，青色为估计的按钮区域。相同分组名称会合并页面。") }}</small
  >
  <div
    class="grid"
    :style="{
      gridTemplateColumns:
        'repeat(auto-fill,minmax(min(100%, ' + scale + 'px),1fr))',
    }"
  >
    <article v-for="n in nodes" :key="n.s.id">
      <button
        :disabled="n.i < 0"
        :class="{ chosen: n.i === selected }"
        @click="emit('select', n.i)"
      >
        <div class="shot">
          <img :src="images[n.s.id]" alt="" />
          <i
            v-if="mode === '操作' || mode === '叠加'"
            v-for="p in n.points"
            :style="{ left: p[0] * 100 + '%', top: p[1] * 100 + '%' }"
          />
          <i
            v-if="mode === '估计' || mode === '叠加'"
            class="guess"
            v-for="p in estimates(n.s)"
            :style="{ left: p[0] * 100 + '%', top: p[1] * 100 + '%' }"
          />
        </div>
        {{ n.visits }} {{tt("visits")}} · {{ n.points.length }} {{tt("taps")}}<br />{{
          [...n.labels].join(" · ")
        }}
      </button>
    </article>
  </div>
  </div>
</template>
<style scoped>
.map {
  height: 100%;
  min-height: 0;
  overflow: auto;
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.grid {
  display: grid;
  gap: 16px;
  align-content: start;
}
.chosen {
  outline: 2px solid var(--color-accent);
}
.tools {
  display: flex;
  gap: 6px;
  flex-wrap: wrap;
}
.tools > * {
  max-width: 180px;
}
article {
  display: grid;
  gap: 6px;
  align-content: start;
  min-width: 0;
}
button {
  background: var(--color-surface);
  color: inherit;
  border-radius: 8px;
  overflow: hidden;
  padding: 8px;
}
.shot {
  position: relative;
}
img {
  display: block;
  width: 100%;
}
i {
  position: absolute;
  transform: translate(-50%, -50%);
  border-radius: 50%;
  width: 36px;
  height: 36px;
  background: radial-gradient(var(--color-error), transparent 70%);
  opacity: 0.65;
}
i.guess {
  background: radial-gradient(var(--color-accent), transparent 70%);
}
</style>
