<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { FolderOpen, X } from "@lucide/vue";
import UiModal from "../../components/ui/UiModal.vue";
import MarkdownPreview from "../../components/workbench/MarkdownPreview.vue";
import { inTauri, invoke } from "../../services/dev-backend";
import { tt } from "./words";
import type { Run } from "./runner";

const props = defineProps<{ run: Run; runs: Run[] }>();
const emit = defineEmits<{ close: [] }>();
const reports = computed(() => [props.run, ...props.runs.filter(r =>
  props.run.batchId && r.batchId === props.run.batchId && r.plan.target === props.run.plan.target && r.id !== props.run.id,
)]);
const id = ref(props.run.id);
const selected = computed(() => reports.value.find(r => r.id === id.value) || props.run);
const disk = ref("");
const loading = ref(false);
const error = ref("");
const report = computed(() => selected.value.report?.trim() || disk.value);
watch(() => [selected.value.id, selected.value.end, selected.value.report], async (_, __, onCleanup) => {
  let current = true;
  onCleanup(() => { current = false; });
  disk.value = error.value = "";
  loading.value = !selected.value.report && inTauri();
  if (!loading.value) return;
  try {
    const result = await invoke<{ report: string }>("test_report", { owner: selected.value.id });
    if (current) disk.value = result.report?.trim() || "";
  } catch (cause) {
    if (current) error.value = String(cause);
  } finally {
    if (current) loading.value = false;
  }
}, { immediate: true });
</script>

<template>
  <UiModal size="lg" @close="emit('close')">
    <div class="modal test-report">
      <header class="modal-heading">
        <h2>{{ tt("Test report") }}</h2>
        <UiButton v-if="inTauri()" variant="ghost" size="small" style="margin-left:auto"
          @click="invoke('test_reveal', { owner: selected.id }).catch(e => error = String(e))">
          <FolderOpen :size="15" />{{ tt("定位运行文件") }}
        </UiButton>
        <UiButton size="icon" variant="ghost" :tip="tt('关闭')" @click="emit('close')"><X :size="16" /></UiButton>
      </header>
      <UiSelect v-if="reports.length > 1" v-model="id" :options="reports.map((r, i) => ({
        value: r.id, label: [i + 1, r.persona?.id || r.device, tt(r.status)].join(' · '),
      }))" />
      <small>{{ selected.plan.name || selected.plan.target }} · {{ tt(selected.status) }}</small>
      <div v-if="error" role="alert">{{ error }}</div>
      <div class="modal-body">
        <MarkdownPreview v-if="report" :key="selected.id" :content="report" path="report.md" />
        <div v-else class="empty">
          {{ loading ? tt("加载中…") : selected.end ? tt("本次运行未生成测试报告") : tt("测试尚未结束，报告生成后会显示在这里") }}
          <p v-if="selected.error">{{ selected.error }}</p>
        </div>
      </div>
    </div>
  </UiModal>
</template>

<style scoped>
.test-report { width:min(860px,100%); height:min(82vh,900px); }
.test-report small { color:var(--color-text-secondary); overflow-wrap:anywhere; }
.modal-body { position:relative; border-top:1px solid var(--color-border); }
.empty { align-self:center; text-align:center; color:var(--color-text-secondary); }
[role=alert] { color:var(--color-error); }
</style>
