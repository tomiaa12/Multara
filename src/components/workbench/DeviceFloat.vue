<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from "vue";
import { t } from "../../i18n";
import { deviceFloat, dockDeviceFloat, closeDeviceFloat } from "../../stores/device-float";
import DeviceIcon from "./DeviceIcon.vue";
import { deviceTabIcon } from "./device-tab-icon";
import DevicePanel from "./DevicePanel.vue";

const MIN_WIDTH = 220;
const MIN_HEIGHT = 320;
const x = ref(0);
const y = ref(0);
const width = ref(360);
const height = ref(640);
const compact = computed(() => width.value < 340 || height.value < 520);
let drag: { dx: number; dy: number; pointer: number } | null = null;
let resize: { edge: string; x: number; y: number; left: number; top: number; width: number; height: number; pointer: number } | null = null;

function place() {
  width.value = 360;
  height.value = Math.min(640, window.innerHeight - 48);
  x.value = Math.max(16, window.innerWidth - width.value - 24);
  y.value = Math.max(16, window.innerHeight - height.value - 24);
}

watch(() => deviceFloat.device?.id, (id) => {
  if (id) place();
});

function clamp() {
  width.value = Math.min(window.innerWidth - 16, Math.max(MIN_WIDTH, width.value));
  height.value = Math.min(window.innerHeight - 16, Math.max(MIN_HEIGHT, height.value));
  x.value = Math.min(window.innerWidth - 80, Math.max(8, x.value));
  y.value = Math.min(window.innerHeight - 48, Math.max(8, y.value));
}

function startDrag(event: PointerEvent) {
  if (event.button !== 0) return;
  const target = event.target as HTMLElement | null;
  if (target?.closest("button")) return;
  drag = { dx: event.clientX - x.value, dy: event.clientY - y.value, pointer: event.pointerId };
  (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
}

function moveDrag(event: PointerEvent) {
  if (!drag || drag.pointer !== event.pointerId) return;
  x.value = event.clientX - drag.dx;
  y.value = event.clientY - drag.dy;
  clamp();
}

function endDrag(event: PointerEvent) {
  if (drag?.pointer === event.pointerId) drag = null;
}

function startResize(event: PointerEvent, edge: string) {
  if (event.button !== 0) return;
  event.stopPropagation();
  resize = {
    edge,
    x: event.clientX,
    y: event.clientY,
    left: x.value,
    top: y.value,
    width: width.value,
    height: height.value,
    pointer: event.pointerId,
  };
  (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
}

function moveResize(event: PointerEvent) {
  if (!resize || resize.pointer !== event.pointerId) return;
  const dx = event.clientX - resize.x;
  const dy = event.clientY - resize.y;
  if (resize.edge.includes("e")) width.value = resize.width + dx;
  if (resize.edge.includes("s")) height.value = resize.height + dy;
  if (resize.edge.includes("w")) {
    width.value = resize.width - dx;
    x.value = resize.left + dx;
  }
  if (resize.edge.includes("n")) {
    height.value = resize.height - dy;
    y.value = resize.top + dy;
  }
  const nextWidth = Math.min(window.innerWidth - 16, Math.max(MIN_WIDTH, width.value));
  const nextHeight = Math.min(window.innerHeight - 16, Math.max(MIN_HEIGHT, height.value));
  if (resize.edge.includes("w")) x.value = resize.left + (resize.width - nextWidth);
  if (resize.edge.includes("n")) y.value = resize.top + (resize.height - nextHeight);
  width.value = nextWidth;
  height.value = nextHeight;
}

function endResize(event: PointerEvent) {
  if (resize?.pointer === event.pointerId) resize = null;
}

onBeforeUnmount(() => {
  drag = null;
  resize = null;
});
</script>

<template>
  <section
    v-if="deviceFloat.device"
    class="device-float"
    :class="{ 'is-compact': compact }"
    :style="{ left: `${x}px`, top: `${y}px`, width: `${width}px`, height: `${height}px` }"
    :aria-label="deviceFloat.device.name"
  >
    <header v-if="!compact" @pointerdown="startDrag" @pointermove="moveDrag" @pointerup="endDrag" @pointercancel="endDrag">
      <DeviceIcon :name="deviceTabIcon(deviceFloat.device)" :size="14" />
      <strong>{{ deviceFloat.device.name }}</strong>
      <button type="button" :aria-label="t('device.dock')" :title="t('device.dock')" @click="dockDeviceFloat">
        <DeviceIcon name="maximize" :size="14" />
      </button>
      <button type="button" :aria-label="t('common.close')" :title="t('common.close')" @click="closeDeviceFloat">
        <DeviceIcon name="close" :size="14" />
      </button>
    </header>
    <div v-else class="device-float-corner" @pointerdown="startDrag" @pointermove="moveDrag" @pointerup="endDrag" @pointercancel="endDrag">
      <button type="button" :aria-label="t('device.dock')" :title="t('device.dock')" @click="dockDeviceFloat">
        <DeviceIcon name="maximize" :size="14" />
      </button>
      <button type="button" :aria-label="t('common.close')" :title="t('common.close')" @click="closeDeviceFloat">
        <DeviceIcon name="close" :size="14" />
      </button>
    </div>
    <DevicePanel
      mode="screen"
      placed="float"
      :show-rail="!compact"
      :device-id="deviceFloat.device.id"
      active
      @close="closeDeviceFloat"
      @dock="dockDeviceFloat"
    />
    <div v-for="edge in ['n', 's', 'e', 'w', 'nw', 'ne', 'sw', 'se']" :key="edge" :class="`device-float-handle is-${edge}`" @pointerdown="startResize($event, edge)" @pointermove="moveResize" @pointerup="endResize" @pointercancel="endResize" />
  </section>
</template>
