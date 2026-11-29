<script setup lang="ts">
import { nextTick, onBeforeUnmount, reactive, ref, watch } from "vue";
import { X } from "@lucide/vue";
import { TAG_COLORS, type RequirementCategory } from "../../views/dashboard/requirement-categories";
import { t } from "../../i18n";
import { bindDismissableLayer } from "./dismissable-layer";

const props = defineProps<{
  tags: RequirementCategory[];
}>();

const emit = defineEmits<{
  close: [];
  create: [name: string];
  rename: [id: string, name: string];
  recolor: [id: string, color: string];
  remove: [id: string];
}>();

const POPOVER_GAP = 4;
const VIEWPORT_MARGIN = 12;

const name = reactive({ value: "" });
const drafts = reactive<Record<string, string>>({});
const colorPopId = ref<string | null>(null);
const colorAnchor = ref<HTMLElement | null>(null);
const colorPopover = ref<HTMLElement | null>(null);
const popoverStyle = ref<Record<string, string>>({});
const nativeColor = ref<HTMLInputElement | null>(null);
const nativeColorTagId = ref<string | null>(null);

let unbindDismiss: (() => void) | undefined;

function submitCreate() {
  const next = name.value.trim();
  if (!next) return;
  emit("create", next);
  name.value = "";
}

function commit(id: string, fallback: string) {
  emit("rename", id, drafts[id] ?? fallback);
}

function activeTag() {
  const id = colorPopId.value;
  if (!id) return undefined;
  return props.tags.find((tag) => tag.id === id);
}

function closeColorPop() {
  colorPopId.value = null;
  colorAnchor.value = null;
  unbindColorDismiss();
}

function updateColorPopPosition() {
  const anchor = colorAnchor.value;
  if (!anchor) return;
  const rect = anchor.getBoundingClientRect();
  const width = Math.min(280, window.innerWidth - VIEWPORT_MARGIN * 2);
  const left = Math.max(
    VIEWPORT_MARGIN,
    Math.min(rect.left, window.innerWidth - width - VIEWPORT_MARGIN),
  );
  const below = window.innerHeight - rect.bottom;
  const above = rect.top;
  const openBelow = below >= above;
  const space = (openBelow ? below : above) - POPOVER_GAP - VIEWPORT_MARGIN;
  popoverStyle.value = {
    left: `${left}px`,
    width: `${width}px`,
    maxHeight: `${Math.max(120, space)}px`,
    ...(openBelow
      ? { top: `${rect.bottom + POPOVER_GAP}px`, bottom: "auto" }
      : { bottom: `${window.innerHeight - rect.top + POPOVER_GAP}px`, top: "auto" }),
  };
}

function unbindColorDismiss() {
  unbindDismiss?.();
  unbindDismiss = undefined;
  window.removeEventListener("resize", updateColorPopPosition);
  window.removeEventListener("scroll", updateColorPopPosition, true);
}

function bindColorDismiss() {
  unbindColorDismiss();
  unbindDismiss = bindDismissableLayer({
    contains: (target) =>
      Boolean(colorAnchor.value?.contains(target) || colorPopover.value?.contains(target)),
    onDismiss: closeColorPop,
  });
  window.addEventListener("resize", updateColorPopPosition);
  window.addEventListener("scroll", updateColorPopPosition, true);
}

function toggleColorPop(tagId: string, event: MouseEvent) {
  const el = event.currentTarget;
  if (!(el instanceof HTMLElement)) return;
  if (colorPopId.value === tagId) {
    closeColorPop();
    return;
  }
  colorPopId.value = tagId;
  colorAnchor.value = el;
  nextTick(() => {
    updateColorPopPosition();
    bindColorDismiss();
    nextTick(updateColorPopPosition);
  });
}

function pickColor(color: string) {
  const id = colorPopId.value;
  if (!id) return;
  emit("recolor", id, color);
  closeColorPop();
}

function openNativePicker() {
  const id = colorPopId.value;
  const tag = activeTag();
  const input = nativeColor.value;
  if (!id || !tag || !input) return;
  nativeColorTagId.value = id;
  input.value = tag.color;
  input.click();
}

function onNativeColor(event: Event) {
  const id = nativeColorTagId.value;
  const target = event.target;
  if (!id || !(target instanceof HTMLInputElement)) return;
  emit("recolor", id, target.value);
  nativeColorTagId.value = null;
  closeColorPop();
}

watch(colorPopId, (value) => {
  if (!value) unbindColorDismiss();
});

onBeforeUnmount(unbindColorDismiss);
</script>

<template>
  <UiModal @click.self="emit('close')">
    <div class="modal">
      <header class="modal-heading">
        <h2>{{ t('dashboard.manageTags') }}</h2>
        <UiButton class="icon-button" size="icon" :tip="t('common.close')" @click="emit('close')">
          <X :size="15" />
        </UiButton>
      </header>
      <div class="modal-body vs-scroll">
        <form class="tag-manage-create" @submit.prevent="submitCreate">
          <span>{{ t('tags.createNew') }}</span>
          <UiInput v-model="name.value" :placeholder="t('tags.namePlaceholder')" />
          <UiButton type="submit" :disabled="!name.value.trim()">{{ t('tags.add') }}</UiButton>
        </form>
        <div v-if="tags.length" class="tag-pop-list">
          <div v-for="tag in tags" :key="tag.id" class="tag-manage-row">
            <button
              type="button"
              class="tag-color-swatch tag-manage-color-trigger"
              :style="{ background: tag.color }"
              :aria-label="t('tags.pickColor', { name: tag.name })"
              @click="toggleColorPop(tag.id, $event)"
            />
            <UiInput
              :model-value="drafts[tag.id] ?? tag.name"
              @update:model-value="drafts[tag.id] = String($event ?? '')"
              @blur="commit(tag.id, tag.name)"
              @keydown.enter.prevent="commit(tag.id, tag.name)"
            />
            <UiButton size="small" variant="danger" @click="emit('remove', tag.id)">{{ t('common.delete') }}</UiButton>
          </div>
        </div>
        <p v-else class="tag-empty">{{ t('tags.emptyHint') }}</p>
      </div>
      <div class="modal-actions">
        <UiButton @click="emit('close')">{{ t('common.close') }}</UiButton>
      </div>
    </div>
    <input ref="nativeColor" type="color" class="sr-only" tabindex="-1" @input="onNativeColor" />
    <Teleport to="body">
      <div
        v-if="colorPopId"
        ref="colorPopover"
        class="tag-pop tag-color-pop is-floating"
        :style="popoverStyle"
      >
        <div class="tag-color-row">
          <button
            v-for="color in TAG_COLORS"
            :key="color"
            type="button"
            class="tag-color-swatch"
            :class="{ 'is-on': activeTag()?.color === color }"
            :style="{ background: color }"
            :aria-label="color"
            @click="pickColor(color)"
          />
        </div>
        <button type="button" class="tag-pop-foot" @click="openNativePicker">
          {{ t('tags.customColor') }}
        </button>
      </div>
    </Teleport>
  </UiModal>
</template>