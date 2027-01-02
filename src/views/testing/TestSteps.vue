<script setup lang="ts">
import { ref } from "vue";
import { ArrowDown, ArrowUp, Copy, GripVertical, Plus, Trash2 } from "@lucide/vue";
import { tt } from "./words";

const steps = defineModel<string>({ required: true });
const textMode = ref(false);
const actions = { click: "点击", fill: "输入", scroll: "滚动", back: "返回", snapshot: "快照", expect: "包含文字", absent: "不含文字" };
const dragged = ref<number>();
function read() {
  return steps.value.split("\n").filter(line => line.trim()).map(line => {
    const [, op, value = ""] = line.trim().match(/^(\S+)(?:\s+(.*))?$/)!;
    return { op, value };
  });
}
const rows = ref(read());
function sync() {
  steps.value = rows.value.map(({ op, value }) => [op, value].filter(Boolean).join(" ")).join("\n");
}
function move(from: number | undefined, to: number) {
  if (from == null || to < 0 || to >= rows.value.length) return;
  rows.value.splice(to, 0, ...rows.value.splice(from, 1));
  sync();
}
function toggle() {
  if (textMode.value) rows.value = read();
  textMode.value = !textMode.value;
}
</script>

<template>
  <div class="steps">
    <div class="toolbar">
      <UiButton v-if="!textMode" size="small" @click="rows.push({ op: 'click', value: '' }); sync()">
        <Plus :size="14" />{{ tt("添加步骤") }}
      </UiButton>
      <UiButton size="small" variant="ghost" @click="toggle">{{ textMode ? tt("列表编辑") : tt("文本编辑") }}</UiButton>
    </div>
    <UiTextarea v-if="textMode" v-model="steps" rows="10" :placeholder="tt('每行一步')" />
    <template v-else>
      <div v-for="(row, i) in rows" :key="i" class="step" @dragover.prevent @drop.prevent="move(dragged, i)">
        <span draggable="true" @dragstart="dragged = i" @dragend="dragged = undefined"><GripVertical :size="14" />{{ i+1 }}</span>
        <UiSelect v-model="row.op" :options="Object.entries(actions).map(([value, label]) => ({value, label:tt(label)}))"
          @update:model-value="row.value = ''; sync()" />
        <UiInput v-if="!['back','snapshot'].includes(row.op)" v-model="row.value"
          :placeholder="row.op === 'fill' ? 'label=value' : row.op === 'scroll' ? 'down / up' : tt('目标文本')" @update:model-value="sync" />
        <div v-else />
        <div class="actions">
          <UiButton size="icon" variant="ghost" :tip="tt('上移')" :disabled="!i" @click="move(i,i-1)"><ArrowUp :size="13" /></UiButton>
          <UiButton size="icon" variant="ghost" :tip="tt('下移')" :disabled="i === rows.length-1" @click="move(i,i+1)"><ArrowDown :size="13" /></UiButton>
          <UiButton size="icon" variant="ghost" :tip="tt('复制')" @click="rows.splice(i+1,0,{...row}); sync()"><Copy :size="13" /></UiButton>
          <UiButton size="icon" variant="ghost" :tip="tt('删除')" @click="rows.splice(i,1); sync()"><Trash2 :size="13" /></UiButton>
        </div>
      </div>
    </template>
    <small v-if="textMode || !rows.length">click @e1 · fill label=value · back · scroll · snapshot · expect text · absent text</small>
  </div>
</template>

<style scoped>
.steps { display:grid; gap:10px; }
.toolbar,.actions,.step span { display:flex; align-items:center; }
.toolbar { justify-content:space-between; }
.step { display:grid; grid-template-columns:32px 112px minmax(0,1fr) auto; gap:6px; align-items:center; }
.step span { cursor:grab; color:var(--color-text-secondary); }
.step > * { min-width:0; }
@media(max-width:740px) {
  .step { grid-template-columns:30px 96px minmax(0,1fr); }
  .actions { grid-column:2/-1; justify-content:end; }
}
</style>
