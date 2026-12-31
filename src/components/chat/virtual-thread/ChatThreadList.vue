<script setup lang="ts" generic="T extends { id: string }">
/**
 * VS Code 式虚拟消息列表：一轮（提问 + 回复）一行，行绝对定位，scrollTop 为虚拟值，
 * 只挂视口内的行（无 overscan）；自绘滚动条与克隆式粘性提问。
 */
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import { ThreadListLayout } from "./thread-list";
import { MouseWheelClassifier, normalizedWheelDelta, wheelTarget } from "./wheel";
import { scrollbarGeometry, scrollTopForSliderDrag, scrollTopForTrackClick, type ScrollbarGeometry } from "./scrollbar-state";
import { stickyTurnState, type StickyState } from "./sticky-turn";
import { restoreRowDetails, snapshotRowDetails } from "../row-ui-state";
import { nestedScrollHasRoom } from "../clip-scroll";

const props = withDefaults(defineProps<{
  items: T[];
  /** 视口顶那一轮的提问滚出去后，在顶部粘一个副本 */
  stickyPrompt?: boolean;
  /** 这些行滚出视口也不卸载（iframe、画布等卸了会丢状态） */
  keepAlive?: (item: T) => boolean;
  /** 列表上下额外留白（px）；常规留白由 CSS 变量 --thread-block-padding 挂在首末行上 */
  paddingTop?: number;
  paddingBottom?: number;
  ariaLabel?: string;
  stickyPromptLabel?: string;
}>(), {
  stickyPrompt: false,
  keepAlive: undefined,
  paddingTop: 0,
  paddingBottom: 0,
  ariaLabel: undefined,
});

const emit = defineEmits<{
  /** 用户滚动导致贴底状态变化，或内容变化后的底部状态 */
  "follow-change": [following: boolean];
  scroll: [scrollTop: number];
}>();

defineSlots<{
  default(props: { item: T; index: number }): unknown;
  sticky(props: { item: T; index: number }): unknown;
}>();

const HIDE_TIMEOUT_MS = 500;
const POINTER_DRAG_RESET_DISTANCE = 140;
const KEY_LINE = 40;

const host = ref<HTMLElement | null>(null);
const rowsEl = ref<HTMLElement | null>(null);
const list = new ThreadListLayout({ paddingTop: props.paddingTop, paddingBottom: props.paddingBottom });
const wheelClassifier = new MouseWheelClassifier();

/** 每次布局变动递增，驱动模板重算行位 */
const version = ref(0);
const range = shallowRef({ start: 0, end: 0 });
const scrollbarVisible = ref(false);
const sliderActive = ref(false);
const geometry = shallowRef<ScrollbarGeometry>({ needed: false, sliderSize: 0, sliderPosition: 0, ratio: 0 });
const sticky = shallowRef<StickyState | null>(null);
const following = ref(true);

const rowNodes = new Map<string, HTMLElement>();
const rowObserver = typeof ResizeObserver === "undefined"
  ? null
  : new ResizeObserver((entries) => {
    let changed = false;
    for (const entry of entries) {
      const id = (entry.target as HTMLElement).dataset.rowId;
      if (!id) continue;
      const height = Math.ceil(entry.borderBoxSize?.[0]?.blockSize ?? (entry.target as HTMLElement).offsetHeight);
      if (height > 0 && list.updateElementHeight(id, height)) changed = true;
    }
    if (changed) {
      rerender();
      void nextTick(() => afterRowsRendered());
    }
  });
let hostObserver: ResizeObserver | null = null;
let hideTimer = 0;
let pointerOver = false;
let dragging = false;

const itemById = computed(() => new Map(props.items.map((item, index) => [item.id, { item, index }])));

/** 要挂载的行：可视范围 + keep-alive 行 */
const mounted = computed(() => {
  void version.value;
  const { start, end } = range.value;
  const ids = new Set<string>();
  for (let index = start; index < end; index += 1) {
    const id = list.idAt(index);
    if (id) ids.add(id);
  }
  if (props.keepAlive) {
    for (const item of props.items) if (props.keepAlive(item)) ids.add(item.id);
  }
  const out: Array<{ item: T; index: number; top: number; visible: boolean }> = [];
  for (const id of ids) {
    const entry = itemById.value.get(id);
    if (!entry) continue;
    const index = list.indexOf(id);
    out.push({
      item: entry.item,
      index: entry.index,
      top: list.elementTop(index),
      visible: index >= start && index < end,
    });
  }
  return out.sort((a, b) => a.index - b.index);
});

const stickyItem = computed(() => {
  const state = sticky.value;
  if (!state) return null;
  const item = props.items[state.index];
  return item ? { item, index: state.index } : null;
});

const contentHeight = computed(() => {
  void version.value;
  return list.scrollHeight;
});

const rowsTop = computed(() => {
  void version.value;
  return -list.scrollTop;
});

function setFollowing(next: boolean) {
  list.anchorAtBottom = next;
  if (following.value === next) return;
  following.value = next;
  emit("follow-change", next);
}

function measureMounted() {
  // 行位变动后读一次实际高度：ResizeObserver 首次回调可能晚一帧，先同步拿到能减少跳动
  for (const [id, node] of rowNodes) {
    const index = list.indexOf(id);
    if (index < 0 || !list.needsMeasure(index)) continue;
    const height = node.offsetHeight;
    if (height > 0) list.updateElementHeight(id, height);
  }
}

/** 对应 ListView._rerender 的第一步：按当前 scrollTop 算范围并重排；测高在 afterRowsRendered */
function rerender() {
  const next = list.renderRange();
  const prev = range.value;
  if (next.start !== prev.start || next.end !== prev.end) range.value = next;
  version.value += 1;
  updateScrollbar();
  updateSticky();
}

/** 行挂上后测高，范围因高度修正变化就再挂一轮，直到稳定 */
function afterRowsRendered(pass = 0) {
  measureMounted();
  const next = list.renderRange();
  const prev = range.value;
  if ((next.start !== prev.start || next.end !== prev.end) && pass < 6) {
    range.value = next;
    version.value += 1;
    void nextTick(() => afterRowsRendered(pass + 1));
    return;
  }
  version.value += 1;
  updateScrollbar();
  updateSticky();
}

function bindRow(id: string, node: Element | null) {
  const previous = rowNodes.get(id);
  if (previous === node) return;
  if (previous) {
    snapshotRowDetails(id, previous);
    rowObserver?.unobserve(previous);
    rowNodes.delete(id);
  }
  if (node instanceof HTMLElement) {
    rowNodes.set(id, node);
    rowObserver?.observe(node);
    restoreDetailsSoon(id, node);
  }
}

function restoreDetailsSoon(id: string, node: HTMLElement, attempt = 0) {
  void nextTick(() => {
    if (rowNodes.get(id) !== node) return;
    const pending = restoreRowDetails(id, node);
    if (pending > 0 && attempt < 4) requestAnimationFrame(() => restoreDetailsSoon(id, node, attempt + 1));
  });
}

function updateScrollbar() {
  geometry.value = scrollbarGeometry(list.viewportHeight, list.scrollHeight, list.scrollTop);
}

function revealScrollbar() {
  scrollbarVisible.value = true;
  scheduleHide();
}

function scheduleHide() {
  window.clearTimeout(hideTimer);
  if (pointerOver || dragging) return;
  hideTimer = window.setTimeout(() => {
    if (!pointerOver && !dragging) scrollbarVisible.value = false;
  }, HIDE_TIMEOUT_MS);
}

/** 提问块在行内的位置：行里第一个 .user-turn */
function promptBox(id: string): { offset: number; height: number } | null {
  const row = rowNodes.get(id);
  const prompt = row?.querySelector<HTMLElement>(".user-turn");
  if (!row || !prompt) return null;
  const rowRect = row.getBoundingClientRect();
  const rect = prompt.getBoundingClientRect();
  return { offset: rect.top - rowRect.top, height: rect.height };
}

function updateSticky() {
  if (!props.stickyPrompt || list.count === 0) {
    sticky.value = null;
    return;
  }
  const index = list.renderRange().start;
  const id = list.idAt(index);
  if (!id) {
    sticky.value = null;
    return;
  }
  const prompt = promptBox(id);
  const next = stickyTurnState({
    scrollTop: list.scrollTop,
    viewportHeight: list.viewportHeight,
    index,
    rowTop: list.elementTop(index),
    rowHeight: list.elementHeight(index),
    prompt,
  });
  const prev = sticky.value;
  if (
    prev?.index === next?.index
    && prev?.position === next?.position
    && prev?.height === next?.height
    && prev?.sourcePartiallyVisible === next?.sourcePartiallyVisible
  ) return;
  sticky.value = next;
}

const offScroll = list.scrollable.onScroll((event) => {
  if (event.scrollTopChanged) {
    revealScrollbar();
    emit("scroll", event.scrollTop);
  }
  rerender();
  void nextTick(() => afterRowsRendered());
});

// —— 输入 ——

function onWheel(event: WheelEvent) {
  if (event.defaultPrevented || event.ctrlKey || event.metaKey) return;
  const delta = normalizedWheelDelta(event);
  if (nestedScrollHasRoom(event.target, delta.y)) return;
  wheelClassifier.accept(Date.now(), delta.x, delta.y);
  const target = wheelTarget(list.scrollable.futureScrollTop, event);
  if (target === null) return;
  const clamped = Math.min(list.scrollable.maxScrollTop, Math.max(0, target));
  // 到顶 / 到底滚不动时不吞事件，交给外层（chat alwaysConsumeMouseWheel: false）
  if (clamped === list.scrollable.futureScrollTop) return;
  event.preventDefault();
  event.stopPropagation();
  userScrollTo(clamped, wheelClassifier.isPhysicalMouseWheel());
}

function userScrollTo(scrollTop: number, smooth: boolean) {
  const max = list.scrollable.maxScrollTop;
  setFollowing(scrollTop >= max - 2);
  list.setScrollTop(scrollTop, smooth);
}

function onKeydown(event: KeyboardEvent) {
  if (event.defaultPrevented || event.altKey || event.ctrlKey || event.metaKey) return;
  const target = event.target as HTMLElement | null;
  if (target?.closest("input, textarea, select, [contenteditable='true'], [contenteditable=''], .monaco-editor")) return;
  const page = Math.max(KEY_LINE, list.viewportHeight - KEY_LINE);
  const current = list.scrollable.futureScrollTop;
  let next: number | null = null;
  switch (event.key) {
    case "PageDown": next = current + page; break;
    case "PageUp": next = current - page; break;
    case "ArrowDown": next = current + KEY_LINE; break;
    case "ArrowUp": next = current - KEY_LINE; break;
    case "Home": next = 0; break;
    case "End": next = list.scrollable.maxScrollTop; break;
    case " ": next = current + (event.shiftKey ? -page : page); break;
    default: return;
  }
  event.preventDefault();
  userScrollTo(Math.min(list.scrollable.maxScrollTop, Math.max(0, next)), true);
}

/** 焦点或选区把原生 scrollTop 带偏时，把偏移折算进虚拟 scrollTop（VS Code scrollToActiveElement） */
function onNativeScroll() {
  const el = host.value;
  if (!el || el.scrollTop === 0) return;
  const delta = el.scrollTop;
  el.scrollTop = 0;
  userScrollTo(list.scrollTop + delta, false);
}

function onTrackPointerDown(event: PointerEvent) {
  if (event.button !== 0 || event.target !== event.currentTarget) return;
  const g = geometry.value;
  if (!g.needed) return;
  event.preventDefault();
  const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
  userScrollTo(scrollTopForTrackClick(event.clientY - rect.top, g), false);
  startSliderDrag(event);
}

function onSliderPointerDown(event: PointerEvent) {
  if (event.button !== 0) return;
  event.preventDefault();
  event.stopPropagation();
  startSliderDrag(event);
}

function startSliderDrag(event: PointerEvent) {
  const start = scrollbarGeometry(list.viewportHeight, list.scrollHeight, list.scrollTop);
  if (!start.needed) return;
  const startY = event.pageY;
  const startX = event.pageX;
  const startScrollTop = list.scrollTop;
  const target = event.currentTarget as HTMLElement;
  dragging = true;
  sliderActive.value = true;
  revealScrollbar();
  target.setPointerCapture?.(event.pointerId);
  const onMove = (move: PointerEvent) => {
    if (Math.abs(move.pageX - startX) > POINTER_DRAG_RESET_DISTANCE) {
      userScrollTo(startScrollTop, false);
      return;
    }
    userScrollTo(scrollTopForSliderDrag(start.sliderPosition, move.pageY - startY, start), false);
  };
  const onUp = () => {
    target.removeEventListener("pointermove", onMove);
    target.removeEventListener("pointerup", onUp);
    target.removeEventListener("pointercancel", onUp);
    dragging = false;
    sliderActive.value = false;
    scheduleHide();
  };
  target.addEventListener("pointermove", onMove);
  target.addEventListener("pointerup", onUp);
  target.addEventListener("pointercancel", onUp);
}

function onPointerEnter() {
  pointerOver = true;
  revealScrollbar();
}

function onPointerLeave() {
  pointerOver = false;
  scheduleHide();
}

// —— 布局 ——

function syncLayout() {
  const el = host.value;
  const rows = rowsEl.value;
  if (!el || !rows) return;
  // 宽度取行容器：滚动条叠在上面，不占宽
  const width = Math.round(rows.clientWidth);
  const height = el.clientHeight;
  if (width <= 0 || height <= 0) return;
  list.layout(height, width);
  rerender();
  void nextTick(() => afterRowsRendered());
}

watch(
  () => props.items.map((item) => item.id).join("\n"),
  () => {
    list.setItems(props.items.map((item) => item.id));
    rerender();
    void nextTick(() => afterRowsRendered());
  },
  { immediate: true },
);

watch(() => [props.paddingTop, props.paddingBottom] as const, ([top, bottom]) => {
  list.setPadding(top, bottom);
  rerender();
});

watch(() => props.stickyPrompt, () => updateSticky());

onMounted(() => {
  const el = host.value;
  if (!el) return;
  el.addEventListener("wheel", onWheel, { passive: false });
  if (typeof ResizeObserver !== "undefined") {
    hostObserver = new ResizeObserver(() => syncLayout());
    hostObserver.observe(el);
  }
  syncLayout();
});

onBeforeUnmount(() => {
  host.value?.removeEventListener("wheel", onWheel);
  hostObserver?.disconnect();
  for (const [id, node] of rowNodes) snapshotRowDetails(id, node);
  rowObserver?.disconnect();
  rowNodes.clear();
  window.clearTimeout(hideTimer);
  offScroll();
  list.scrollable.dispose();
});

// —— 对外接口 ——

function indexOfMessage(messageId: string): number {
  const direct = list.indexOf(messageId);
  if (direct >= 0) return direct;
  for (const [id, node] of rowNodes) {
    if (node.querySelector(`[data-message-id="${CSS.escape(messageId)}"]`)) return list.indexOf(id);
  }
  return -1;
}

/** 滚到底并开启跟随（revealLastItem） */
function scrollToEnd(smooth = false) {
  setFollowing(true);
  if (smooth) list.setScrollTop(list.scrollable.maxScrollTop, true);
  else list.scrollToEnd();
  // 新挂上的行测完高后，贴底锚定会自动压到真实底部
}

/**
 * 把一行滚到视口顶。上方行若还是估值，测完后锚定规则会保持它的位置。
 * findRow：按消息 id 找所在行（轮次首条消息即行 id，其余消息需要调用方给出所属行）。
 */
function revealRow(rowId: string, offset = 0): boolean {
  const index = list.indexOf(rowId);
  if (index < 0) return false;
  setFollowing(false);
  list.setScrollTop(list.reveal(index, 0, offset));
  // 首次进入的行在 DOM 里测完后再对齐一次，消掉估值误差
  void nextTick(() => {
    afterRowsRendered();
    requestAnimationFrame(() => {
      const node = rowNodes.get(rowId);
      if (!node || following.value) return;
      list.setScrollTop(list.reveal(list.indexOf(rowId), 0, offset));
    });
  });
  return true;
}

function activateStickyPrompt() {
  const id = stickyItem.value?.item.id;
  if (!id || !revealRow(id)) return;
  // 粘住的提问来自当前已挂载的行。直接聚焦原输入框，沿用其原位编辑行为。
  const field = rowNodes.get(id)?.querySelector<HTMLElement>(
    ".user-turn .user-prompt .composer-field[contenteditable='true']",
  );
  (field ?? host.value)?.focus({ preventScroll: true });
}

/** 行内某个元素（如未读分割线）对齐到视口顶 */
function revealElementInRow(rowId: string, selector: string): boolean {
  if (!revealRow(rowId)) return false;
  void nextTick(() => {
    requestAnimationFrame(() => {
      const row = rowNodes.get(rowId);
      const target = row?.querySelector<HTMLElement>(selector);
      if (!row || !target) return;
      const offset = target.getBoundingClientRect().top - row.getBoundingClientRect().top;
      list.setScrollTop(list.elementTop(list.indexOf(rowId)) + offset);
    });
  });
  return true;
}

function setScrollTop(scrollTop: number) {
  setFollowing(scrollTop >= list.scrollable.maxScrollTop - 2);
  list.setScrollTop(scrollTop);
}

defineExpose({
  scrollToEnd,
  revealRow,
  revealElementInRow,
  setScrollTop,
  indexOfMessage,
  isAtBottom: () => list.isAtBottom(),
  scrollTop: () => list.scrollTop,
  following,
  setFollowing,
});
</script>

<template>
  <div
    ref="host"
    class="thread-host"
    tabindex="0"
    role="log"
    :aria-label="ariaLabel"
    @keydown="onKeydown"
    @scroll="onNativeScroll"
    @pointerenter="onPointerEnter"
    @pointerleave="onPointerLeave"
  >
    <div
      ref="rowsEl"
      class="thread-rows"
      :style="{ height: `${contentHeight}px`, top: `${rowsTop}px` }"
    >
      <div
        v-for="row in mounted"
        :key="row.item.id"
        :ref="(node) => bindRow(row.item.id, node as Element | null)"
        class="thread-row"
        :class="{ 'is-parked': !row.visible }"
        :data-row-id="row.item.id"
        :data-index="row.index"
        :data-first-row="row.index === 0 ? '' : undefined"
        :data-last-row="row.index === items.length - 1 ? '' : undefined"
        :aria-hidden="row.visible ? undefined : 'true'"
        :style="{ top: `${row.top}px` }"
      >
        <slot :item="row.item" :index="row.index" />
      </div>
    </div>
    <div class="thread-shadow" :class="{ 'is-top': rowsTop < 0 }" />
    <div
      v-if="stickyItem && sticky"
      :key="stickyItem.item.id"
      class="thread-sticky"
      :class="{ 'source-node-partially-visible': sticky.sourcePartiallyVisible }"
      :style="{ top: `${sticky.position}px`, maxHeight: `${sticky.height}px` }"
      role="button"
      tabindex="0"
      :aria-label="stickyPromptLabel"
      @pointerdown.stop
      @click="activateStickyPrompt"
      @keydown.enter.self.prevent="activateStickyPrompt"
      @keydown.space.self.prevent="activateStickyPrompt"
    >
      <div class="thread-sticky-body" inert aria-hidden="true">
        <slot name="sticky" :item="stickyItem.item" :index="stickyItem.index" />
      </div>
    </div>
    <div
      class="vs-overlay-scrollbar is-vertical thread-scrollbar"
      :class="{ 'is-visible': scrollbarVisible, 'is-needed': geometry.needed }"
      role="presentation"
      aria-hidden="true"
      @pointerdown="onTrackPointerDown"
    >
      <div
        class="vs-overlay-slider"
        :class="{ 'is-active': sliderActive }"
        :style="{ height: `${geometry.sliderSize}px`, top: `${geometry.sliderPosition}px` }"
        @pointerdown="onSliderPointerDown"
      />
    </div>
  </div>
</template>
