<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from "vue"
import { DOCS_LOCALES, LOCALE_LABEL, locale, setDocsLocale } from "./locale"
import "./lang.css"

const open = ref(false)
const root = ref<HTMLElement | null>(null)

function toggle() {
  open.value = !open.value
}

function pick(next: string) {
  setDocsLocale(next)
  open.value = false
}

function onPointerDown(event: PointerEvent) {
  const target = event.target
  if (!(target instanceof Node) || root.value?.contains(target)) return
  open.value = false
}

onMounted(() => document.addEventListener("pointerdown", onPointerDown))
onBeforeUnmount(() => document.removeEventListener("pointerdown", onPointerDown))
</script>

<template>
  <div ref="root" class="lang-switch">
    <button type="button" :aria-expanded="open" aria-haspopup="listbox" @click="toggle">
      {{ LOCALE_LABEL[locale] }}
    </button>
    <ul v-if="open" class="lang-menu" role="listbox">
      <li v-for="id in DOCS_LOCALES" :key="id">
        <button type="button" role="option" :aria-selected="id === locale" :class="{ on: id === locale }" @click="pick(id)">
          {{ LOCALE_LABEL[id] }}
        </button>
      </li>
    </ul>
  </div>
</template>
